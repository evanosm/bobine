//! Rendu d'images par un plugin (`media.encode.*`, lot P5 de `docs/plugins/plan-v1.md`) : le
//! programme natif écrit des images RGBA dans son dossier de travail, l'app les encode en
//! ProRes 422 (`.mov` sans son) puis importe le fichier, car un plugin ne peut pas envoyer
//! `ImportMedia` lui-même.
//!
//! - Permissions `media:frames` ET `project:write` ACCORDÉES, revérifiées à chaque appel.
//! - Une session à la fois par plugin. Désactiver, mettre à jour, désinstaller le plugin ou fermer
//!   l'app l'annule (`native_worker::stop` appelle `cancel`) : le fichier partiel est supprimé.
//! - Encodage dans un thread par session : un `Muxer` (contextes swscale) ne change pas de thread.
//! - Fichier dans `paths::renders_dir` (`<Vidéos>/Bobine/Rendus`), écrit sous `<nom>.mov.part`
//!   puis renommé à la fin. Aucune erreur rendue au plugin ne cite un chemin (détail au journal).

use crate::native_worker::{plugin_allowed, plugin_work_dir};
use editor_core::command::{ImportMedia, ImportedAsset, SetMediaInfo};
use editor_core::ids::{MediaId, new_id};
use editor_core::model::MediaInfo;
use editor_core::{Command, Origin, Rational, Transaction};
use editor_extensions::Permission;
use editor_extensions::manifest::is_safe_path;
use editor_extensions::native::{NativeError, codes};
use editor_media::{Container, Muxer, RateControl, VideoEncodeConfig};
use serde::{Deserialize, Serialize};
use specta::Type;
use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::mpsc;
use tauri::{AppHandle, Manager};

/// Plus grand côté, plus grande aire (8K DCI) et plus haute cadence d'un rendu.
pub const MAX_SIDE: u32 = 8192;
pub const MAX_AREA: u64 = 8192 * 4320;
pub const MAX_FPS: u64 = 240;
/// Libellé d'historique et nom de fichier bornés.
const MAX_LABEL: usize = 200;
const MAX_NAME: usize = 80;
/// Taille d'une image en ProRes 422 standard, en octets par pixel, arrondie vers le haut :
/// ~0,3 d'après Apple (147 Mb/s en 1080p30), 3/8 pour une image très détaillée.
const PRORES_BYTES_PER_PIXEL_X8: u64 = 3;
/// Dossier de travail pendant un rendu : deux lots d'images de 512 Mo, une sortie du programme
/// natif (256 Mo), et de la marge.
const WORK_BYTES: u64 = 2_000_000_000;
/// Sous ce seuil, un encodeur qui s'arrête est attribué au disque plein.
const NEARLY_FULL: u64 = 256 * 1024 * 1024;

/// `media.encode.begin` : taille et cadence du rendu, nom du fichier (sans extension).
#[derive(Debug, Clone, Deserialize, Type)]
pub struct EncodeBegin {
    pub width: u32,
    pub height: u32,
    pub fps: Rational,
    pub name: String,
    /// Nombre d'images prévu : s'il est donné, le rendu est refusé d'emblée (`disk_full`) quand
    /// le disque n'a pas la place.
    pub frames: Option<u32>,
}

/// Place à prévoir : (dossier des rendus, fichier encodé) et (dossier de travail, images).
fn space_needed(
    begin: &EncodeBegin,
    frames: u32,
    renders: PathBuf,
    work: PathBuf,
) -> [(PathBuf, u64); 2] {
    let pixels = u64::from(begin.width) * u64::from(begin.height) * u64::from(frames);
    [
        (renders, pixels * PRORES_BYTES_PER_PIXEL_X8 / 8),
        (work, WORK_BYTES),
    ]
}

#[derive(Debug, Clone, Serialize, Type)]
pub struct EncodeSession {
    pub session: String,
}

#[derive(Debug, Clone, Serialize, Type)]
pub struct EncodeAppended {
    /// Images encodées depuis le début de la session.
    pub frames: u32,
}

#[derive(Debug, Clone, Serialize, Type)]
pub struct EncodeFinished {
    /// Le média importé dans le projet.
    pub media: String,
}

/// Travail confié au thread d'encodage d'une session.
enum Job {
    /// Encode les images d'un fichier brut, puis le supprime ; répond le total encodé.
    Append {
        raw: PathBuf,
        reply: mpsc::Sender<Result<u64, NativeError>>,
    },
    /// Termine le fichier (il reste sur le disque) ; le thread s'arrête ensuite.
    Finish {
        reply: mpsc::Sender<Result<u64, NativeError>>,
    },
}

/// Un rendu en cours d'écriture. Sans `Finish`, la fermeture du canal (session lâchée) arrête le
/// thread, qui supprime le fichier partiel.
pub struct Encoder {
    jobs: mpsc::Sender<Job>,
    part: PathBuf,
    frame_bytes: u64,
}

fn failed(code: &str, error: impl std::fmt::Display, message: &str) -> NativeError {
    tracing::warn!(%error, code, "rendu d'un plugin : {message}");
    NativeError::new(code, message)
}

/// FFmpeg ne dit pas pourquoi une écriture échoue : un encodeur arrêté sur un disque presque
/// plein devient `disk_full`.
fn disk_full_or(error: NativeError, part: &Path) -> NativeError {
    if error.code != "encode_failed" {
        return error;
    }
    match crate::disk_space::free_bytes(part) {
        Some(free) if free < NEARLY_FULL => crate::disk_space::full_error(NEARLY_FULL, free),
        _ => error,
    }
}

fn invalid(message: impl Into<String>) -> NativeError {
    NativeError::new(codes::INVALID_PARAMS, message)
}

/// Encodeurs essayés dans l'ordre : le ProRes matériel d'Apple, puis `prores_ks` (FFmpeg LGPL,
/// toutes plateformes).
fn encoders() -> &'static [&'static str] {
    if cfg!(target_os = "macos") {
        &["prores_videotoolbox", "prores_ks"]
    } else {
        &["prores_ks"]
    }
}

fn config(encoder: &str, width: u32, height: u32, fps: Rational) -> VideoEncodeConfig {
    VideoEncodeConfig {
        encoder: encoder.to_owned(),
        width,
        height,
        fps,
        ten_bit: true,
        // ProRes n'a ni débit cible ni images B : seul le profil compte (« standard » = 422).
        rate_control: RateControl::Quality,
        bitrate: 0,
        max_bitrate: None,
        quality: 0,
        gop: 1,
        b_frames: 0,
        profile: Some("standard".into()),
    }
}

/// Taille et cadence permises : côtés pairs (4:2:2), ≤ 8192, aire ≤ 8192 × 4320, ≤ 240 i/s.
pub fn check_begin(begin: &EncodeBegin) -> Result<(), NativeError> {
    let (w, h) = (begin.width, begin.height);
    if w == 0 || h == 0 || w % 2 == 1 || h % 2 == 1 || w > MAX_SIDE || h > MAX_SIDE {
        return Err(invalid(format!(
            "width and height must be even, between 2 and {MAX_SIDE}"
        )));
    }
    if u64::from(w) * u64::from(h) > MAX_AREA {
        return Err(invalid("at most 8192 x 4320 pixels"));
    }
    let (num, den) = (u64::from(begin.fps.num), u64::from(begin.fps.den));
    if num == 0 || den == 0 || num > MAX_FPS * den {
        return Err(invalid(format!("fps between 1/1 and {MAX_FPS}")));
    }
    Ok(())
}

impl Encoder {
    /// Ouvre le fichier `part` et son thread d'encodage. Erreur si aucun encodeur ProRes ne s'ouvre.
    pub fn start(part: PathBuf, begin: &EncodeBegin) -> Result<Encoder, NativeError> {
        check_begin(begin)?;
        let (width, height, fps) = (begin.width, begin.height, begin.fps);
        let (jobs, inbox) = mpsc::channel::<Job>();
        let (ready_tx, ready_rx) = mpsc::channel::<Result<(), NativeError>>();
        let path = part.clone();
        let frame_bytes = u64::from(width) * u64::from(height) * 4;
        std::thread::Builder::new()
            .name("plugin-encode".into())
            .spawn(move || {
                // Le `Muxer` naît et meurt dans ce thread.
                let mut opened = None;
                let mut last_error = String::new();
                for name in encoders() {
                    match Muxer::create(
                        &path,
                        Container::Mov,
                        Some(&config(name, width, height, fps)),
                        None,
                    ) {
                        Ok(muxer) => {
                            tracing::info!(
                                encoder = name,
                                width,
                                height,
                                "rendu d'un plugin ouvert"
                            );
                            opened = Some(muxer);
                            break;
                        }
                        Err(e) => last_error = format!("{name}: {e}"),
                    }
                }
                let Some(muxer) = opened else {
                    let _ = std::fs::remove_file(&path);
                    let _ = ready_tx.send(Err(failed(
                        "encode_failed",
                        last_error,
                        "no ProRes encoder could be opened",
                    )));
                    return;
                };
                let _ = ready_tx.send(Ok(()));
                run(muxer, &path, frame_bytes, width, height, inbox);
            })
            .map_err(|e| failed("encode_failed", e, "the encoder could not start"))?;
        ready_rx
            .recv()
            .map_err(|e| failed("encode_failed", e, "the encoder stopped"))??;
        Ok(Encoder {
            jobs,
            part,
            frame_bytes,
        })
    }

    /// Encode les images du fichier `raw` (déjà vérifié) ; renvoie le total encodé.
    pub fn append(&self, raw: PathBuf) -> Result<u64, NativeError> {
        let size = std::fs::metadata(&raw)
            .map_err(|e| failed(codes::INVALID_PARAMS, e, "raw file not found"))?
            .len();
        if size == 0 || size % self.frame_bytes != 0 {
            let _ = std::fs::remove_file(&raw);
            return Err(invalid(
                "raw must hold whole RGBA frames (width x height x 4 bytes each)",
            ));
        }
        let (reply, answer) = mpsc::channel();
        self.jobs
            .send(Job::Append { raw, reply })
            .map_err(|e| failed("encode_failed", e, "the encoder stopped"))?;
        answer
            .recv()
            .map_err(|e| failed("encode_failed", e, "the encoder stopped"))?
    }

    /// Termine le fichier `part` ; renvoie le nombre d'images.
    pub fn finish(self) -> Result<(u64, PathBuf), NativeError> {
        let (reply, answer) = mpsc::channel();
        self.jobs
            .send(Job::Finish { reply })
            .map_err(|e| failed("encode_failed", e, "the encoder stopped"))?;
        let frames = answer
            .recv()
            .map_err(|e| failed("encode_failed", e, "the encoder stopped"))??;
        Ok((frames, self.part))
    }
}

/// Boucle du thread d'encodage : les travaux dans l'ordre d'arrivée.
fn run(
    muxer: Muxer,
    part: &Path,
    frame_bytes: u64,
    width: u32,
    height: u32,
    inbox: mpsc::Receiver<Job>,
) {
    let mut muxer = Some(muxer);
    let mut frames = 0u64;
    // `for job in inbox` s'arrête quand l'`Encoder` est lâché (annulation).
    for job in inbox {
        match job {
            Job::Append { raw, reply } => {
                let result = match muxer.as_mut() {
                    Some(m) => encode_file(m, &raw, frame_bytes).map(|n| {
                        frames += n;
                        frames
                    }),
                    None => Err(NativeError::new("encode_failed", "the render is closed")),
                };
                let _ = std::fs::remove_file(&raw);
                let _ = reply.send(result);
            }
            Job::Finish { reply } => {
                let result = match muxer.take() {
                    Some(m) => m
                        .finish()
                        .map(|()| frames)
                        .map_err(|e| failed("encode_failed", e, "the render could not be closed")),
                    None => Err(NativeError::new("encode_failed", "the render is closed")),
                };
                tracing::info!(
                    frames,
                    width,
                    height,
                    ok = result.is_ok(),
                    "rendu d'un plugin terminé"
                );
                let _ = reply.send(result);
                return;
            }
        }
    }
    drop(muxer);
    let _ = std::fs::remove_file(part);
    tracing::info!(frames, "rendu d'un plugin annulé");
}

/// Lit `raw` image par image (mémoire bornée à une image) et l'encode.
fn encode_file(muxer: &mut Muxer, raw: &Path, frame_bytes: u64) -> Result<u64, NativeError> {
    let file = std::fs::File::open(raw)
        .map_err(|e| failed(codes::INVALID_PARAMS, e, "raw file not found"))?;
    let mut reader = std::io::BufReader::new(file);
    let mut frame = vec![0u8; frame_bytes as usize];
    let mut count = 0u64;
    loop {
        match reader.read_exact(&mut frame) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(count),
            Err(e) => return Err(failed("encode_failed", e, "raw file could not be read")),
        }
        muxer
            .write_video(&frame, false)
            .map_err(|e| failed("encode_failed", e, "a frame could not be encoded"))?;
        count += 1;
    }
}

/// Le fichier `raw` d'un plugin : relatif à son dossier de travail, sans `..` ni lien, fichier
/// régulier qui reste DANS ce dossier une fois les liens résolus.
pub fn raw_path(work_dir: &Path, raw: &str) -> Result<PathBuf, NativeError> {
    if !is_safe_path(raw) {
        return Err(invalid("raw is a relative path inside the work folder"));
    }
    let path = work_dir.join(raw);
    let not_found = || invalid("raw file not found");
    let meta = std::fs::symlink_metadata(&path).map_err(|_| not_found())?;
    if !meta.is_file() {
        return Err(not_found());
    }
    let root = work_dir.canonicalize().map_err(|_| not_found())?;
    let real = path.canonicalize().map_err(|_| not_found())?;
    if !real.starts_with(&root) {
        return Err(not_found());
    }
    Ok(real)
}

/// Nom de fichier sûr tiré du nom donné par le plugin : lettres, chiffres, espace, `-`, `_`.
pub fn file_stem(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || matches!(c, ' ' | '-' | '_') {
                c
            } else {
                '-'
            }
        })
        .take(MAX_NAME)
        .collect();
    let trimmed = cleaned.trim_matches(|c: char| c == ' ' || c == '-');
    if trimmed.is_empty() {
        "rendu".to_owned()
    } else {
        trimmed.to_owned()
    }
}

/// `<stem>.mov` libre dans `dir` (ni le fichier final ni son `.part`), sinon `<stem> 2.mov`…
pub fn free_name(dir: &Path, stem: &str) -> PathBuf {
    let taken = |p: &Path| p.exists() || part_of(p).exists();
    let first = dir.join(format!("{stem}.mov"));
    if !taken(&first) {
        return first;
    }
    (2u32..)
        .map(|n| dir.join(format!("{stem} {n}.mov")))
        .find(|p| !taken(p))
        .unwrap_or(first)
}

/// Fichier partiel d'un rendu : `<nom>.mov.part`.
pub fn part_of(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".part");
    PathBuf::from(name)
}

/// UNE transaction qui importe le rendu (`ImportMedia` + `SetMediaInfo`), origine plugin.
pub fn import_transaction(
    path: &Path,
    fingerprint: &str,
    info: MediaInfo,
    label: &str,
) -> (MediaId, Transaction) {
    let media = MediaId::new(new_id());
    let transaction = Transaction {
        label: label.to_owned(),
        origin: Origin::Plugin,
        commands: vec![
            Command::ImportMedia(ImportMedia {
                assets: vec![ImportedAsset {
                    id: media.clone(),
                    path: path.display().to_string(),
                    fingerprint: fingerprint.to_owned(),
                }],
            }),
            Command::SetMediaInfo(SetMediaInfo {
                media: media.clone(),
                info,
            }),
        ],
    };
    (media, transaction)
}

// ---------------------------------------------------------------------------------------
// Sessions (une par plugin) et commandes de l'UI
// ---------------------------------------------------------------------------------------

struct Session {
    token: String,
    encoder: Encoder,
    /// Fichier final (`part` sans `.part`).
    path: PathBuf,
}

/// Les rendus en cours, géré par Tauri (`app.manage`).
#[derive(Default)]
pub struct PluginEncodes(Mutex<HashMap<String, Session>>);

fn sessions(app: &AppHandle) -> std::sync::MutexGuard<'_, HashMap<String, Session>> {
    app.state::<PluginEncodes>()
        .inner()
        .0
        .lock()
        .unwrap_or_else(|p| p.into_inner())
}

/// Un rendu est ouvert pour ce plugin (son worker n'est pas « inactif »).
pub fn has_session(app: &AppHandle, id: &str) -> bool {
    sessions(app).contains_key(id)
}

/// Annule le rendu ouvert d'un plugin (le thread supprime le fichier partiel).
pub fn cancel(app: &AppHandle, id: &str) {
    if sessions(app).remove(id).is_some() {
        tracing::info!(extension = %id, "rendu d'un plugin annulé");
    }
}

fn allowed(app: &AppHandle, id: &str) -> Result<(), NativeError> {
    plugin_allowed(
        app,
        id,
        &[Permission::MediaFrames, Permission::ProjectWrite],
        "media.encode needs the media:frames and project:write permissions",
    )
}

/// Sort la session de la table si `token` est le sien (sinon erreur `unknown_session`).
fn take(app: &AppHandle, id: &str, token: &str) -> Result<Session, NativeError> {
    let mut all = sessions(app);
    match all.get(id) {
        Some(s) if s.token == token => all
            .remove(id)
            .ok_or_else(|| NativeError::new("unknown_session", "no such render")),
        _ => Err(NativeError::new("unknown_session", "no such render")),
    }
}

/// Dossier des rendus, créé ; repli sur le dossier de données s'il ne peut pas l'être.
pub(crate) fn renders_dir(app: &AppHandle) -> Result<PathBuf, NativeError> {
    let wanted = crate::paths::renders_dir(app)
        .map_err(|e| failed("write_failed", e, "no folder for renders"))?;
    if std::fs::create_dir_all(&wanted).is_ok() {
        return Ok(wanted);
    }
    let fallback = crate::paths::data_dir(app)
        .map_err(|e| failed("write_failed", e, "no folder for renders"))?
        .join("Rendus");
    std::fs::create_dir_all(&fallback)
        .map_err(|e| failed("write_failed", e, "no folder for renders"))?;
    Ok(fallback)
}

fn begin(app: &AppHandle, id: &str, request: &EncodeBegin) -> Result<EncodeSession, NativeError> {
    allowed(app, id)?;
    check_begin(request)?;
    if has_session(app, id) {
        return Err(NativeError::new(
            codes::BUSY,
            "a render is already open for this plugin: finish or cancel it",
        ));
    }
    let dir = renders_dir(app)?;
    if let Some(frames) = request.frames {
        let work = crate::native_worker::work_dir(app, id)?;
        crate::disk_space::check(&space_needed(request, frames, dir.clone(), work))?;
    }
    let path = free_name(&dir, &file_stem(&request.name));
    let encoder = Encoder::start(part_of(&path), request)?;
    let token = new_id();
    let mut all = sessions(app);
    // Deux `begin` en même temps : le second perd (son encodeur lâché supprime son fichier).
    if all.contains_key(id) {
        return Err(NativeError::new(
            codes::BUSY,
            "a render is already open for this plugin",
        ));
    }
    all.insert(
        id.to_owned(),
        Session {
            token: token.clone(),
            encoder,
            path,
        },
    );
    Ok(EncodeSession { session: token })
}

fn append(
    app: &AppHandle,
    id: &str,
    token: &str,
    raw: &str,
) -> Result<EncodeAppended, NativeError> {
    allowed(app, id)?;
    let work_dir = plugin_work_dir(app, id)?;
    let raw = raw_path(&work_dir, raw)?;
    // Le canal de l'encodeur est cloné : la table n'est pas verrouillée pendant l'encodage.
    let encoder = {
        let all = sessions(app);
        match all.get(id) {
            Some(s) if s.token == token => Encoder {
                jobs: s.encoder.jobs.clone(),
                part: s.encoder.part.clone(),
                frame_bytes: s.encoder.frame_bytes,
            },
            _ => return Err(NativeError::new("unknown_session", "no such render")),
        }
    };
    let frames = encoder
        .append(raw)
        .map_err(|e| disk_full_or(e, &encoder.part))?;
    // Activité : le worker n'est pas arrêté pendant un long rendu.
    let _ = plugin_work_dir(app, id);
    Ok(EncodeAppended {
        frames: u32::try_from(frames).unwrap_or(u32::MAX),
    })
}

fn finish(
    app: &AppHandle,
    id: &str,
    token: &str,
    label: &str,
) -> Result<EncodeFinished, NativeError> {
    allowed(app, id)?;
    let label = label.trim();
    if label.is_empty() || label.chars().count() > MAX_LABEL {
        return Err(invalid("a label of 1 to 200 characters is required"));
    }
    let session = take(app, id, token)?;
    let path = session.path;
    let (frames, part) = session.encoder.finish()?;
    let discard = |e: NativeError| {
        let _ = std::fs::remove_file(&part);
        let _ = std::fs::remove_file(&path);
        e
    };
    if frames == 0 {
        return Err(discard(NativeError::new(
            "no_frames",
            "no frame was appended",
        )));
    }
    std::fs::rename(&part, &path)
        .map_err(|e| discard(failed("write_failed", e, "the render could not be saved")))?;
    let info = editor_media::probe(&path)
        .map_err(|e| {
            discard(failed(
                "import_failed",
                e,
                "the render could not be read back",
            ))
        })?
        .to_media_info();
    let fingerprint = editor_media::fingerprint(&path).map_err(|e| {
        discard(failed(
            "import_failed",
            e,
            "the render could not be read back",
        ))
    })?;
    let (media, transaction) = import_transaction(&path, &fingerprint, info, label);
    crate::project::apply(app, &transaction).map_err(|e| {
        discard(failed(
            "import_failed",
            e,
            "the render could not be imported",
        ))
    })?;
    tracing::info!(extension = %id, frames, media = %media, "rendu d'un plugin importé");
    Ok(EncodeFinished { media: media.0 })
}

/// `media.encode.begin` : ouvre un rendu ProRes pour le plugin `id`.
#[tauri::command]
#[specta::specta]
pub async fn extension_encode_begin(
    id: String,
    request: EncodeBegin,
    app: AppHandle,
) -> Result<EncodeSession, NativeError> {
    tauri::async_runtime::spawn_blocking(move || begin(&app, &id, &request))
        .await
        .map_err(|e| failed("encode_failed", e, "the encoder stopped"))?
}

/// `media.encode.append` : encode les images RGBA de `raw` (relatif au dossier de travail).
#[tauri::command]
#[specta::specta]
pub async fn extension_encode_append(
    id: String,
    session: String,
    raw: String,
    app: AppHandle,
) -> Result<EncodeAppended, NativeError> {
    tauri::async_runtime::spawn_blocking(move || append(&app, &id, &session, &raw))
        .await
        .map_err(|e| failed("encode_failed", e, "the encoder stopped"))?
}

/// `media.encode.finish` : ferme le fichier et l'importe (une transaction nommée `label`).
#[tauri::command]
#[specta::specta]
pub async fn extension_encode_finish(
    id: String,
    session: String,
    label: String,
    app: AppHandle,
) -> Result<EncodeFinished, NativeError> {
    tauri::async_runtime::spawn_blocking(move || finish(&app, &id, &session, &label))
        .await
        .map_err(|e| failed("encode_failed", e, "the encoder stopped"))?
}

/// `media.encode.cancel` : abandonne le rendu (fichier partiel supprimé).
#[tauri::command]
#[specta::specta]
pub async fn extension_encode_cancel(
    id: String,
    session: String,
    app: AppHandle,
) -> Result<(), NativeError> {
    take(&app, &id, &session)?;
    tracing::info!(extension = %id, "rendu d'un plugin annulé par le plugin");
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)] // code de test

    use super::*;
    use editor_core::command::{AddClip, ReplaceClipMedia};
    use editor_core::ids::{ClipId, ProjectId, SequenceId, TrackId};
    use editor_core::model::{ClipSource, Project};
    use editor_core::{Editor, Flicks};

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("bobine-encode-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn begin_request(width: u32, height: u32) -> EncodeBegin {
        EncodeBegin {
            width,
            height,
            fps: Rational::new_unchecked(30, 1),
            name: "essai".into(),
            frames: None,
        }
    }

    #[test]
    fn the_space_needed_counts_the_prores_file_and_the_work_folder() {
        let [(_, file), (_, work)] = space_needed(
            &begin_request(1920, 1080),
            3000,
            PathBuf::from("rendus"),
            PathBuf::from("travail"),
        );
        // 100 s de 1080p30 : ~2,3 Go de ProRes 422 (147 Mb/s × 100 s = 1,8 Go, plus la marge).
        assert_eq!(file, 1920 * 1080 * 3000 * 3 / 8);
        assert_eq!(work, WORK_BYTES);
    }

    #[test]
    fn an_encode_error_is_not_blamed_on_a_disk_with_room() {
        let error = disk_full_or(
            NativeError::new("encode_failed", "the encoder stopped"),
            &std::env::temp_dir(),
        );
        // Ce test suppose plus de 256 Mo libres sur le disque des fichiers temporaires.
        assert_eq!(error.code, "encode_failed");
    }

    /// `count` images RGBA unies (rouge vif) écrites bout à bout dans `path`.
    fn write_raw(path: &Path, width: u32, height: u32, count: usize) {
        let pixel = [230u8, 20, 20, 255];
        let frame: Vec<u8> = pixel.repeat((width * height) as usize);
        std::fs::write(path, frame.repeat(count)).unwrap();
    }

    #[test]
    fn a_render_size_and_rate_stay_within_bounds() {
        assert!(check_begin(&begin_request(1920, 1080)).is_ok());
        assert!(check_begin(&begin_request(8192, 4320)).is_ok());
        assert!(
            check_begin(&begin_request(1921, 1080)).is_err(),
            "côté impair"
        );
        assert!(
            check_begin(&begin_request(8194, 1080)).is_err(),
            "trop large"
        );
        assert!(
            check_begin(&begin_request(8192, 8192)).is_err(),
            "aire trop grande"
        );
        assert!(check_begin(&begin_request(0, 1080)).is_err());
        let mut fast = begin_request(64, 64);
        fast.fps = Rational::new_unchecked(241, 1);
        assert!(check_begin(&fast).is_err());
        fast.fps = Rational::new_unchecked(240000, 1001);
        assert!(check_begin(&fast).is_ok());
    }

    #[test]
    fn a_raw_file_must_stay_inside_the_work_folder() {
        let dir = temp_dir("raw");
        std::fs::write(dir.join("frames.raw"), b"x").unwrap();
        assert!(raw_path(&dir, "frames.raw").is_ok());
        assert!(raw_path(&dir, "../frames.raw").is_err());
        assert!(raw_path(&dir, "/etc/hosts").is_err());
        assert!(raw_path(&dir, "absent.raw").is_err());
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        assert!(
            raw_path(&dir, "sub").is_err(),
            "un dossier n'est pas un fichier brut"
        );
        #[cfg(unix)]
        {
            let outside = temp_dir("raw-outside");
            std::fs::write(outside.join("secret.raw"), b"x").unwrap();
            std::os::unix::fs::symlink(outside.join("secret.raw"), dir.join("link.raw")).unwrap();
            assert!(raw_path(&dir, "link.raw").is_err(), "un lien est refusé");
            let _ = std::fs::remove_dir_all(&outside);
        }
        // Le message ne cite jamais le chemin.
        let error = raw_path(&dir, "absent.raw").unwrap_err();
        assert!(!error.message.contains(&dir.display().to_string()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_render_name_is_a_safe_and_free_file_name() {
        assert_eq!(file_stem("Interview x4"), "Interview x4");
        assert_eq!(file_stem("../../etc/passwd"), "etc-passwd");
        assert_eq!(file_stem("  "), "rendu");
        assert_eq!(file_stem("Été 2026"), "Été 2026");
        assert_eq!(file_stem(&"a".repeat(300)).chars().count(), MAX_NAME);
        let dir = temp_dir("names");
        assert_eq!(free_name(&dir, "clip"), dir.join("clip.mov"));
        std::fs::write(dir.join("clip.mov"), b"x").unwrap();
        std::fs::write(dir.join("clip 2.mov.part"), b"x").unwrap();
        assert_eq!(free_name(&dir, "clip"), dir.join("clip 3.mov"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_cancelled_render_leaves_no_file() {
        let dir = temp_dir("cancel");
        let part = part_of(&dir.join("essai.mov"));
        let encoder = Encoder::start(part.clone(), &begin_request(64, 36)).unwrap();
        write_raw(&dir.join("a.raw"), 64, 36, 3);
        assert_eq!(encoder.append(dir.join("a.raw")).unwrap(), 3);
        assert!(
            !dir.join("a.raw").exists(),
            "le fichier brut est supprimé après encodage"
        );
        drop(encoder);
        // Le thread supprime le fichier partiel en s'arrêtant.
        for _ in 0..100 {
            if !part.exists() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(!part.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_raw_file_that_is_not_whole_frames_is_refused() {
        let dir = temp_dir("partial");
        let encoder =
            Encoder::start(part_of(&dir.join("essai.mov")), &begin_request(64, 36)).unwrap();
        std::fs::write(dir.join("a.raw"), vec![0u8; 64 * 36 * 4 + 1]).unwrap();
        let error = encoder.append(dir.join("a.raw")).unwrap_err();
        assert_eq!(error.code, codes::INVALID_PARAMS);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Preuve de bout en bout : des images RGBA → ProRes 422 → importé par UNE transaction
    /// d'origine plugin → le clip lit le rendu (`ReplaceClipMedia`).
    #[test]
    fn rgba_frames_become_a_prores_media_that_a_clip_can_show() {
        let dir = temp_dir("e2e");
        let (width, height, count) = (64u32, 36u32, 12usize);
        let path = dir.join("essai.mov");
        let encoder = Encoder::start(part_of(&path), &begin_request(width, height)).unwrap();
        write_raw(&dir.join("a.raw"), width, height, 5);
        write_raw(&dir.join("b.raw"), width, height, count - 5);
        assert_eq!(encoder.append(dir.join("a.raw")).unwrap(), 5);
        assert_eq!(encoder.append(dir.join("b.raw")).unwrap(), count as u64);
        let (frames, part) = encoder.finish().unwrap();
        assert_eq!(frames, count as u64);
        std::fs::rename(&part, &path).unwrap();

        let probed = editor_media::probe(&path).unwrap();
        assert_eq!(
            probed.video.as_ref().map(|v| v.codec.as_str()),
            Some("prores")
        );
        let info = probed.to_media_info();
        assert_eq!(
            (info.width, info.height, info.audio_streams),
            (width, height, 0)
        );
        assert_eq!(info.duration, Flicks::from_frame(count as i64, info.fps));

        // La couleur survit à l'aller-retour RGBA → YUV 4:2:2 → RGBA.
        let mut decoder = editor_media::VideoDecoder::open(
            &path,
            editor_media::DecoderOptions {
                hardware: false,
                keep_10bit: false,
            },
        )
        .unwrap();
        let first = decoder.next_frame().unwrap().unwrap().into_cpu().unwrap();
        let rgba = editor_media::frame_to_rgba(&first, width, height);
        let [r, g, b, _] = rgba.data[..4] else {
            panic!("image vide")
        };
        assert!(r > 200 && g < 50 && b < 50, "rouge attendu, lu {r} {g} {b}");

        // Un clip de 10 images de la caméra, puis le rendu importé et posé à sa place.
        let camera = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../media/tests/fixtures/camera-1080p-h264-aac.mp4");
        let mut editor = Editor::new(Project::new(ProjectId::new("p"), SequenceId::new("s")));
        let camera_tx = crate::import::import_and_append(
            editor.project(),
            &camera.display().to_string(),
            &editor_media::fingerprint(&camera).unwrap(),
            editor_media::probe(&camera).unwrap().to_media_info(),
        );
        editor.dispatch(&camera_tx).unwrap();
        let sequence = editor.project().active().unwrap().clone();
        let clip = sequence.tracks[0].clips[0].clone();
        let track: TrackId = sequence.tracks[0].id.clone();
        let short = ClipId::new("court");
        editor
            .dispatch(&Transaction {
                label: "clip court".into(),
                origin: Origin::User,
                commands: vec![Command::AddClip(AddClip {
                    id: short.clone(),
                    media: clip.media().unwrap().clone(),
                    track,
                    at: clip.end(),
                    source_in: None,
                    duration: Some(Flicks::from_frame(10, info.fps)),
                    mode: None,
                })],
            })
            .unwrap();

        let fingerprint = editor_media::fingerprint(&path).unwrap();
        let (media, import) = import_transaction(&path, &fingerprint, info, "Scaline : rendu");
        assert_eq!(import.origin, Origin::Plugin);
        assert_eq!(import.commands.len(), 2);
        editor.dispatch(&import).unwrap();
        editor
            .dispatch(&Transaction {
                label: "Scaline : remplacer".into(),
                origin: Origin::Plugin,
                commands: vec![Command::ReplaceClipMedia(ReplaceClipMedia {
                    clip: short.clone(),
                    media: media.clone(),
                    source_in: Flicks::ZERO,
                })],
            })
            .unwrap();
        let replaced = editor
            .project()
            .active()
            .unwrap()
            .tracks
            .iter()
            .flat_map(|t| t.clips.iter())
            .find(|c| c.id == short)
            .unwrap()
            .clone();
        assert_eq!(replaced.source, ClipSource::Media { id: media });
        let _ = std::fs::remove_dir_all(&dir);
    }
}
