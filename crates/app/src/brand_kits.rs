//! Kits de marque (2026-11-30, docs/compte/kit-de-marque.md) : gardés HORS du projet, dans
//! `<données>/brand-kits.json` (logos copiés dans `<données>/brand/`), synchronisés avec le compte
//! quand l'API répond. Sans compte ou sans serveur, le kit marche en local, de la même forme.
//!
//! Sécurité : un logo est un fichier HOSTILE (choisi par l'utilisateur ou reçu du serveur) : lu par
//! `persist::read_limited` (fichier ordinaire, 1 Mo au plus), type jugé sur ses premiers octets
//! (PNG, JPEG, WebP, SVG), copié dans nos données, sondé par FFmpeg (`open_input`, fichier
//! local) ; un SVG est assaini (`svg_problem`) puis lu par `probe_svg` seulement, jamais par FFmpeg ;
//! 4096 px au plus. Le kit ne pointe JAMAIS vers un fichier hors de `<données>/brand/`.

use crate::account;
use editor_account::brand as api;
use editor_core::Command;
use editor_core::brand::{BrandKit, BrandKits, BrandLogo, FORMAT_VERSION};
use editor_core::ids::new_id;
use editor_core::model::MediaKind;
use serde::Serialize;
use serde_json::{Value, json};
use specta::Type;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::AppHandle;

const KITS_FILE: &str = "brand-kits.json";
const LOGO_DIR: &str = "brand";
/// Taille maximale de `brand-kits.json` relu (le fichier est à nous, mais un disque plein ou une
/// copie ratée ne doit pas faire lire n'importe quoi).
const MAX_KITS_BYTES: u64 = 4 * 1024 * 1024;

/// Une écriture à la fois (UI, synchronisation en arrière-plan).
static LOCK: Mutex<()> = Mutex::new(());

/// Ce que voit l'écran Réglages > Marque.
#[derive(Debug, Clone, Serialize, Type)]
pub struct BrandKitsView {
    pub kits: Vec<BrandKit>,
    pub active: Option<String>,
    /// Kits permis par l'offre (au moins 1).
    pub limit: u32,
    /// Dernière synchronisation réussie avec le compte pendant cet appel.
    pub synced: bool,
}

/// Pourquoi une action sur les kits a échoué. Code stable, traduit par l'UI (`brand.errors.*`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum BrandErrorCode {
    /// Kit refusé (champ hors bornes) : ne devrait pas arriver depuis l'UI.
    Invalid,
    /// Nombre de kits de l'offre atteint.
    Limit,
    /// Image refusée (type, taille, illisible).
    Logo,
    /// Rien à appliquer, séquence vide, piste verrouillée…
    Apply,
    /// Lecture ou écriture du disque.
    Storage,
}

#[derive(Debug, Clone, Serialize, Type)]
pub struct BrandError {
    pub code: BrandErrorCode,
    pub detail: String,
}

fn fail(code: BrandErrorCode, detail: impl Into<String>) -> BrandError {
    BrandError {
        code,
        detail: detail.into(),
    }
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn data_dir(app: &AppHandle) -> Result<PathBuf, BrandError> {
    crate::paths::data_dir(app).map_err(|e| fail(BrandErrorCode::Storage, e))
}

fn logo_dir(app: &AppHandle) -> Result<PathBuf, BrandError> {
    Ok(data_dir(app)?.join(LOGO_DIR))
}

/// Les kits gardés sur la machine. Un fichier absent ou illisible = aucun kit ; un kit invalide
/// ou dont le logo sort de `<données>/brand/` est écarté (fichier modifié à la main).
fn load(app: &AppHandle) -> BrandKits {
    let (Ok(dir), Ok(logos)) = (data_dir(app), logo_dir(app)) else {
        return BrandKits::default();
    };
    let Ok(bytes) = editor_core::persist::read_limited(&dir.join(KITS_FILE), MAX_KITS_BYTES, &[])
    else {
        return BrandKits::default();
    };
    let mut kits: BrandKits = serde_json::from_slice(&bytes).unwrap_or_default();
    kits.kits
        .retain(|k| k.problem().is_none() && logo_is_ours(k, &logos));
    kits
}

fn logo_is_ours(kit: &BrandKit, logos: &Path) -> bool {
    kit.logo
        .as_ref()
        .is_none_or(|l| Path::new(&l.path).parent() == Some(logos))
}

fn store(app: &AppHandle, kits: &BrandKits) -> Result<(), BrandError> {
    let mut kits = kits.clone();
    kits.version = FORMAT_VERSION;
    let text = serde_json::to_string_pretty(&kits)
        .map_err(|e| fail(BrandErrorCode::Storage, e.to_string()))?;
    account::write_private(&data_dir(app)?.join(KITS_FILE), &text)
        .map_err(|e| fail(BrandErrorCode::Storage, e.to_string()))
}

fn view(kits: BrandKits, synced: bool) -> BrandKitsView {
    BrandKitsView {
        active: kits.active_kit().map(|k| k.id.clone()),
        kits: kits.kits,
        limit: account::brand_kit_limit(),
        synced,
    }
}

/// Le kit actif, pour Bob, le MCP et le geste « Appliquer le kit ».
pub fn active_kit(app: &AppHandle) -> Option<BrandKit> {
    load(app).active_kit().cloned()
}

// --- Logo ----------------------------------------------------------------------------------

/// Copie `bytes` (déjà jugés par leurs premiers octets) dans `<données>/brand/` et les sonde.
fn store_logo(app: &AppHandle, kit_id: &str, bytes: &[u8]) -> Result<BrandLogo, BrandError> {
    let bad = |detail: String| fail(BrandErrorCode::Logo, detail);
    let kind = api::logo_type(bytes).ok_or_else(|| bad("not a PNG, JPEG, WebP or SVG".into()))?;
    // Un SVG de logo : mêmes refus que le serveur (script, lien externe, entité), puis lecture
    // par `probe_svg` (chemin sûr du média vectoriel), jamais par FFmpeg.
    if kind == "image/svg+xml"
        && let Some(problem) = api::svg_problem(bytes)
    {
        return Err(bad(problem.into()));
    }
    let ext = api::logo_extension(kind).unwrap_or("png");
    if !api::is_kit_id(kit_id) {
        return Err(fail(BrandErrorCode::Invalid, "bad kit id"));
    }
    let dir = logo_dir(app)?;
    std::fs::create_dir_all(&dir).map_err(|e| fail(BrandErrorCode::Storage, e.to_string()))?;
    let path = dir.join(format!("{kit_id}-{}.{ext}", new_id()));
    std::fs::write(&path, bytes).map_err(|e| fail(BrandErrorCode::Storage, e.to_string()))?;
    let checked = (|| {
        let (info, vector) = if kind == "image/svg+xml" {
            let (probe, vector) = editor_media::probe_svg(&path)
                .map_err(|e| bad(format!("unreadable SVG: {e:?}")))?;
            (probe.to_media_info(), Some(vector))
        } else {
            let probe =
                editor_media::probe(&path).map_err(|e| bad(format!("unreadable image: {e:?}")))?;
            (probe.to_media_info(), None)
        };
        if info.kind != MediaKind::Image
            || info.width == 0
            || info.height == 0
            || info.width.max(info.height) > api::LOGO_MAX_SIDE
        {
            return Err(bad(format!(
                "a logo is an image of {} px at most",
                api::LOGO_MAX_SIDE
            )));
        }
        let fingerprint = editor_media::fingerprint(&path)
            .map_err(|e| fail(BrandErrorCode::Storage, e.to_string()))?;
        Ok(BrandLogo {
            path: path.to_string_lossy().into_owned(),
            fingerprint,
            info,
            vector,
        })
    })();
    if checked.is_err() {
        let _ = std::fs::remove_file(&path);
    }
    checked
}

/// Retire le fichier d'un logo qui n'est plus celui d'aucun kit.
fn forget_logo(kits: &BrandKits, old: Option<&BrandLogo>) {
    if let Some(old) = old
        && !kits
            .kits
            .iter()
            .any(|k| k.logo.as_ref().is_some_and(|l| l.path == old.path))
    {
        let _ = std::fs::remove_file(&old.path);
    }
}

/// Choisit l'image du logo d'un kit (fichier de l'utilisateur). Le kit n'est pas enregistré :
/// l'UI garde le logo rendu dans le kit qu'elle enregistre ensuite.
#[tauri::command]
#[specta::specta]
pub async fn import_brand_logo(
    kit_id: String,
    path: String,
    app: AppHandle,
) -> Result<BrandLogo, BrandError> {
    tauri::async_runtime::spawn_blocking(move || {
        let bytes = editor_core::persist::read_limited(
            Path::new(&path),
            api::LOGO_MAX_BYTES as u64,
            &["png", "jpg", "jpeg", "webp"],
        )
        .map_err(|e| fail(BrandErrorCode::Logo, e.to_string()))?;
        store_logo(&app, &kit_id, &bytes)
    })
    .await
    .map_err(|e| fail(BrandErrorCode::Storage, e.to_string()))?
}

// --- Kits ----------------------------------------------------------------------------------

/// Les kits gardés sur la machine (sans réseau : l'écran s'ouvre tout de suite ; `sync_brand_kits`
/// suit).
#[tauri::command]
#[specta::specta]
pub fn get_brand_kits(app: AppHandle) -> BrandKitsView {
    view(load(&app), false)
}

/// Un kit valide d'après l'app : bornes du core, look connu, logo rangé chez nous.
fn check(app: &AppHandle, kit: &BrandKit) -> Result<(), BrandError> {
    if let Some(problem) = kit.problem() {
        return Err(fail(BrandErrorCode::Invalid, problem));
    }
    if let Some(look) = &kit.captions_look
        && !editor_ai::caption_looks::names().contains(&look.as_str())
    {
        return Err(fail(
            BrandErrorCode::Invalid,
            format!("unknown look {look}"),
        ));
    }
    if !logo_is_ours(kit, &logo_dir(app)?) {
        return Err(fail(
            BrandErrorCode::Logo,
            "the logo must come from import_brand_logo",
        ));
    }
    Ok(())
}

/// Enregistre un kit (nouveau ou modifié). Un nouveau kit au-delà du nombre de l'offre est
/// refusé ; les kits déjà là restent modifiables après un changement d'offre.
#[tauri::command]
#[specta::specta]
pub fn save_brand_kit(mut kit: BrandKit, app: AppHandle) -> Result<BrandKitsView, BrandError> {
    check(&app, &kit)?;
    kit.name = kit.name.trim().to_string();
    kit.updated_at = now_ms();
    let _guard = LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let mut kits = load(&app);
    let old = match kits.kits.iter_mut().find(|k| k.id == kit.id) {
        Some(existing) => Some(std::mem::replace(existing, kit.clone())),
        None => {
            if kits.kits.len() as u32 >= account::brand_kit_limit() {
                return Err(fail(BrandErrorCode::Limit, "brand kit limit reached"));
            }
            kits.kits.push(kit.clone());
            None
        }
    };
    if kits.active.is_none() {
        kits.active = Some(kit.id.clone());
    }
    store(&app, &kits)?;
    forget_logo(&kits, old.as_ref().and_then(|o| o.logo.as_ref()));
    let logo_changed = old.and_then(|o| o.logo).map(|l| l.fingerprint)
        != kit.logo.as_ref().map(|l| l.fingerprint.clone());
    push_later(kit, logo_changed);
    Ok(view(kits, false))
}

#[tauri::command]
#[specta::specta]
pub fn delete_brand_kit(id: String, app: AppHandle) -> Result<BrandKitsView, BrandError> {
    let _guard = LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let mut kits = load(&app);
    let Some(index) = kits.kits.iter().position(|k| k.id == id) else {
        return Ok(view(kits, false));
    };
    let removed = kits.kits.remove(index);
    if kits.active.as_deref() == Some(id.as_str()) {
        kits.active = kits.kits.first().map(|k| k.id.clone());
    }
    store(&app, &kits)?;
    forget_logo(&kits, removed.logo.as_ref());
    in_background(move |config, session| {
        account::send_raw(&api::delete_kit(&config, &session.access_token, &id)).map(|_| ())
    });
    Ok(view(kits, false))
}

#[tauri::command]
#[specta::specta]
pub fn set_active_brand_kit(id: String, app: AppHandle) -> Result<BrandKitsView, BrandError> {
    let _guard = LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let mut kits = load(&app);
    if kits.kits.iter().any(|k| k.id == id) {
        kits.active = Some(id.clone());
        store(&app, &kits)?;
        in_background(move |config, session| {
            account::send_raw(&api::set_active(&config, &session.access_token, &id)).map(|_| ())
        });
    }
    Ok(view(kits, false))
}

// --- Synchronisation -------------------------------------------------------------------------

/// Le kit tel qu'il part au serveur : sans le chemin local du logo ni son sondage complet.
fn to_remote(kit: &BrandKit) -> Value {
    let mut value = serde_json::to_value(kit).unwrap_or(Value::Null);
    value["logo"] = match &kit.logo {
        Some(logo) => json!({
            "fingerprint": logo.fingerprint,
            "width": logo.info.width,
            "height": logo.info.height,
            "content_type": Path::new(&logo.path).extension().and_then(|e| e.to_str())
                .and_then(api::logo_content_type),
        }),
        None => Value::Null,
    };
    value
}

/// Lance `work` dans un fil à part si le compte est connecté. Un échec (serveur absent, réseau)
/// est seulement journalisé : le kit local reste la référence.
fn in_background(
    work: impl FnOnce(
        editor_account::AuthConfig,
        editor_account::Session,
    ) -> Result<(), account::AccountFailure>
    + Send
    + 'static,
) {
    std::thread::spawn(move || {
        let Some((config, session)) = account::signed_in_config() else {
            return;
        };
        if let Err(e) = work(config, session) {
            tracing::debug!(detail = %e.detail, "kit de marque non synchronisé");
        }
    });
}

fn push_later(kit: BrandKit, logo_changed: bool) {
    in_background(move |config, session| push(&config, &session, &kit, logo_changed));
}

fn push(
    config: &editor_account::AuthConfig,
    session: &editor_account::Session,
    kit: &BrandKit,
    with_logo: bool,
) -> Result<(), account::AccountFailure> {
    account::send(&api::put_kit(
        config,
        &session.access_token,
        &kit.id,
        &to_remote(kit),
    ))?;
    if with_logo && let Some(logo) = &kit.logo {
        let bytes = editor_core::persist::read_limited(
            Path::new(&logo.path),
            api::LOGO_MAX_BYTES as u64,
            &[],
        )
        .map_err(|e| account::failure(account::AccountErrorCode::Server, e.to_string()))?;
        let request = api::put_logo(config, &session.access_token, &kit.id, &bytes)
            .map_err(|e| account::failure(account::AccountErrorCode::Server, e.to_string()))?;
        account::send(&request)?;
    }
    Ok(())
}

/// Un kit reçu du serveur, avec son logo : celui de la machine s'il a la même empreinte, sinon
/// téléchargé et vérifié comme un logo choisi par l'utilisateur.
fn from_remote(
    app: &AppHandle,
    config: &editor_account::AuthConfig,
    session: &editor_account::Session,
    remote: &Value,
    local: Option<&BrandKit>,
) -> Option<BrandKit> {
    let mut value = remote.clone();
    let remote_logo = value.get("logo").cloned().filter(|l| !l.is_null());
    value["logo"] = Value::Null;
    let mut kit: BrandKit = serde_json::from_value(value).ok()?;
    if let Some(remote_logo) = remote_logo {
        let print = remote_logo.get("fingerprint").and_then(Value::as_str);
        kit.logo = match local.and_then(|l| l.logo.clone()) {
            Some(mine) if Some(mine.fingerprint.as_str()) == print => Some(mine),
            _ => {
                let body =
                    account::send(&api::get_logo(config, &session.access_token, &kit.id)).ok()?;
                let (_, bytes) = api::parse_logo(&body).ok()?;
                Some(store_logo(app, &kit.id, &bytes).ok()?)
            }
        };
    }
    check(app, &kit).ok()?;
    Some(kit)
}

/// Relit les kits du compte et les fusionne avec ceux de la machine (le plus récent gagne, un kit
/// seulement local part au serveur). Sans compte ou sans réponse du serveur : les kits locaux,
/// `synced: false`.
#[tauri::command]
#[specta::specta]
pub async fn sync_brand_kits(app: AppHandle) -> BrandKitsView {
    let fallback = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let Some((config, session)) = account::signed_in_config() else {
            return view(load(&app), false);
        };
        let remote = match account::send(&api::list(&config, &session.access_token)).and_then(|b| {
            api::parse_list(&b)
                .map_err(|e| account::failure(account::AccountErrorCode::Server, e.to_string()))
        }) {
            Ok(remote) => remote,
            Err(e) => {
                tracing::debug!(detail = %e.detail, "kits de marque du compte indisponibles");
                return view(load(&app), false);
            }
        };
        let _guard = LOCK.lock().unwrap_or_else(|p| p.into_inner());
        let mut kits = load(&app);
        let mut remote_ids = Vec::new();
        for value in &remote.kits {
            let id = value
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let updated = value.get("updated_at").and_then(Value::as_i64).unwrap_or(0);
            remote_ids.push(id.clone());
            let local = kits.kits.iter().position(|k| k.id == id);
            if local.is_some_and(|i| kits.kits[i].updated_at >= updated) {
                continue;
            }
            let Some(kit) =
                from_remote(&app, &config, &session, value, local.map(|i| &kits.kits[i]))
            else {
                continue;
            };
            match local {
                Some(i) => {
                    let old = std::mem::replace(&mut kits.kits[i], kit);
                    forget_logo(&kits, old.logo.as_ref());
                }
                None => kits.kits.push(kit),
            }
        }
        // Kits faits sur la machine (hors ligne, avant la connexion) ou plus récents : envoyés.
        for kit in &kits.kits {
            let newer = remote.kits.iter().any(|r| {
                r.get("id").and_then(Value::as_str) == Some(kit.id.as_str())
                    && r.get("updated_at").and_then(Value::as_i64).unwrap_or(0) < kit.updated_at
            });
            if (!remote_ids.contains(&kit.id) || newer)
                && let Err(e) = push(&config, &session, kit, true)
            {
                tracing::debug!(detail = %e.detail, "kit de marque non envoyé");
            }
        }
        if let Some(active) = remote
            .active
            .filter(|id| kits.kits.iter().any(|k| &k.id == id))
        {
            kits.active = Some(active);
        }
        if let Err(e) = store(&app, &kits) {
            tracing::warn!(detail = %e.detail, "kits de marque non enregistrés");
        }
        view(kits, true)
    })
    .await
    .unwrap_or_else(|_| view(load(&fallback), false))
}

// --- Appliquer --------------------------------------------------------------------------------

/// Les commandes du kit actif sur la séquence active (geste « Appliquer le kit »), le même calcul
/// que `apply_preset` `brand.*` de Bob. L'UI les envoie en UNE transaction (annulable).
#[tauri::command]
#[specta::specta]
pub fn plan_brand_kit(
    part: String,
    id_prefix: String,
    app: AppHandle,
) -> Result<Vec<Command>, BrandError> {
    let kit = active_kit(&app).ok_or_else(|| fail(BrandErrorCode::Apply, "no brand kit"))?;
    let project = crate::project::current_project(&app);
    let plan = editor_ai::brand::build(&project, &kit, &part, &id_prefix)
        .map_err(|e| fail(BrandErrorCode::Apply, e))?;
    plan.all()
        .into_iter()
        .map(serde_json::from_value::<Command>)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| fail(BrandErrorCode::Apply, e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_kit_leaves_for_the_server_without_its_local_path() {
        let mut kit = BrandKit::new("k1".into(), "Média".into());
        kit.logo = Some(BrandLogo {
            path: "/Users/moi/données/brand/k1-x.jpg".into(),
            fingerprint: "f1".into(),
            info: editor_core::model::MediaInfo {
                kind: MediaKind::Image,
                duration: editor_core::Flicks::ZERO,
                width: 300,
                height: 100,
                fps: editor_core::Rational { num: 25, den: 1 },
                audio_streams: 0,
            },
            vector: None,
        });
        let remote = to_remote(&kit);
        assert_eq!(
            remote["logo"],
            json!({"fingerprint": "f1", "width": 300, "height": 100, "content_type": "image/jpeg"})
        );
        assert!(!remote.to_string().contains("/Users/moi"));
    }
}
