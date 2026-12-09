//! Sauvegarde du projet (JSON lisible) et journal des transactions (`history.jsonl`).
//! Voir knowledge/02, section « Sauvegarde ».
//!
//! C'est le seul module de `core` qui touche au disque, et il n'est jamais appelé par `apply`.
//!
//! Le journal contient une ligne JSON par action (appliquer, annuler, refaire, revenir à un
//! état). Le rejouer depuis l'état initial redonne exactement le même projet : il sert à la
//! récupération après crash, puis au versioning et à la collaboration (knowledge/09).

use crate::command::Transaction;
use crate::editor::{Editor, SnapshotId};
use crate::error::CommandError;
use crate::model::{FORMAT_VERSION, MAX_SEQUENCE_SIDE, Project};
use serde::{Deserialize, Serialize};
use specta::Type;
use std::fs;
use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};

#[derive(Debug, thiserror::Error)]
pub enum PersistError {
    #[error("i/o error on {path:?}: {source}")]
    Io { path: PathBuf, source: io::Error },
    #[error("invalid project file {path:?}: {source}")]
    Json {
        path: PathBuf,
        source: serde_json::Error,
    },
    #[error("project format {found} is newer than this version of the app ({supported})")]
    TooNew { found: u32, supported: u32 },
    #[error("journal replay failed at line {line}: {source}")]
    Replay { line: usize, source: CommandError },
    #[error("invalid project file {path:?}: {reason}")]
    Invalid { path: PathBuf, reason: String },
}

/// Taille maximale d'un fichier projet (un vrai projet pèse quelques Mo).
const MAX_PROJECT_BYTES: u64 = 256 * 1024 * 1024;

/// Plus grand temps accepté dans un projet : une semaine, en flicks. Bien au-delà de tout
/// montage réel, et assez loin d'`i64::MAX` pour qu'aucune somme ou mise à l'échelle ne déborde.
pub const MAX_PROJECT_FLICKS: i64 = 7 * 24 * 3600 * crate::time::FLICKS_PER_SECOND;

/// Vrai si le chemin ressemble à une URL ou à un chemin réseau, sans jamais accéder au disque.
/// Un projet partagé peut contenir n'importe quel chemin : FFmpeg sait ouvrir des URL
/// (`http://`, `concat:`…) et, sous Windows, toucher à `\\serveur\partage` envoie l'empreinte
/// du mot de passe de l'utilisateur au serveur (NTLM).
pub fn is_remote_path(path: &Path) -> bool {
    // `to_string_lossy` : un chemin non UTF-8 est vérifié lui aussi.
    let text = path.to_string_lossy();
    if text.contains("://") {
        return true;
    }
    // `concat:`, `tcp:`, `subfile:`… : un « schéma » d'au moins deux lettres avant `:`
    // (une lettre seule est un lecteur Windows, `C:`).
    if let Some((scheme, _)) = text.split_once(':') {
        let is_scheme = scheme.len() >= 2
            && scheme
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'));
        if is_scheme {
            return true;
        }
    }
    // Chemins réseau : `\\serveur\partage`, `//serveur/partage`, `\\?\UNC\…`. Seul
    // `\\?\C:\…` (chemin local long de Windows) est accepté parmi les chemins qui commencent
    // par deux barres.
    let normalized = text.replace('/', "\\");
    if let Some(rest) = normalized.strip_prefix(r"\\?\") {
        let bytes = rest.as_bytes();
        let is_drive = bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':';
        return !is_drive;
    }
    normalized.starts_with(r"\\")
}

/// Lit un fichier désigné par un projet (police, LUT, SVG…) sans faire confiance au chemin :
/// seulement un fichier ordinaire (ni dossier, ni `/dev/zero`, ni tube), d'au plus `max_bytes`,
/// et, si `extensions` n'est pas vide, avec l'une de ces extensions (en minuscules).
pub fn read_limited(path: &Path, max_bytes: u64, extensions: &[&str]) -> io::Result<Vec<u8>> {
    let invalid = |message: &str| io::Error::new(io::ErrorKind::InvalidInput, message.to_owned());
    if is_remote_path(path) {
        return Err(invalid("only local files can be read"));
    }
    if !extensions.is_empty() {
        let extension = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        if !extensions.contains(&extension.as_str()) {
            return Err(invalid("unexpected file extension"));
        }
    }
    // Vérifié AVANT d'ouvrir : ouvrir un tube nommé bloquerait jusqu'à ce qu'on y écrive.
    let metadata = fs::metadata(path)?;
    if !metadata.is_file() {
        return Err(invalid("not a regular file"));
    }
    if metadata.len() > max_bytes {
        return Err(invalid("file too large"));
    }
    let file = fs::File::open(path)?;
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    // `take` : même si le fichier grossit entre-temps, on ne lit jamais plus que la limite.
    io::Read::read_to_end(&mut io::Read::take(file, max_bytes + 1), &mut bytes)?;
    if bytes.len() as u64 > max_bytes {
        return Err(invalid("file too large"));
    }
    Ok(bytes)
}

fn io_error(path: &Path) -> impl FnOnce(io::Error) -> PersistError + '_ {
    move |source| PersistError::Io {
        path: path.to_owned(),
        source,
    }
}

/// Écrit le projet de façon atomique : d'abord un fichier temporaire, puis un renommage.
/// Un crash pendant l'écriture laisse donc l'ancienne version intacte.
pub fn save_project(path: &Path, project: &Project) -> Result<(), PersistError> {
    let json = serde_json::to_string_pretty(project).map_err(|source| PersistError::Json {
        path: path.to_owned(),
        source,
    })?;
    write_atomic(path, json.as_bytes(), || Ok(()))
}

/// Fichier temporaire, `sync_all`, puis renommage. `midway` est appelé une fois la moitié des octets écrite :
/// seul un test y met une erreur (écriture coupée au milieu). En cas d'échec le temporaire est effacé
/// et le fichier existant n'a jamais été touché.
fn write_atomic(
    path: &Path,
    bytes: &[u8],
    midway: impl FnOnce() -> io::Result<()>,
) -> Result<(), PersistError> {
    let tmp = path.with_extension("tmp");
    let written = (|| -> io::Result<()> {
        let mut file = fs::File::create(&tmp)?;
        let (first, second) = bytes.split_at(bytes.len() / 2);
        file.write_all(first)?;
        midway()?;
        file.write_all(second)?;
        // `sync_all` force l'écriture sur le disque avant le renommage.
        file.sync_all()
    })();
    if let Err(source) = written {
        let _ = fs::remove_file(&tmp);
        return Err(io_error(&tmp)(source));
    }
    fs::rename(&tmp, path).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        io_error(path)(e)
    })
}

/// Un domaine dont des éléments ont été retirés d'un ancien projet : `domain` est la clé de
/// traduction (`removed.<domain>` côté UI), `count` le nombre d'éléments retirés.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct Removed {
    pub domain: String,
    pub count: u32,
}

/// Ce que les passes de retrait ont enlevé, domaine par domaine.
#[derive(Default)]
struct Report(Vec<Removed>);

impl Report {
    fn add(&mut self, domain: &str, count: usize) {
        if count == 0 {
            return;
        }
        let count = count as u32;
        match self.0.iter_mut().find(|r| r.domain == domain) {
            Some(known) => known.count += count,
            None => self.0.push(Removed {
                domain: domain.to_owned(),
                count,
            }),
        }
    }
}

/// Appelle `f` sur chaque clip du projet (JSON brut : sequences > tracks > clips).
fn for_each_clip(root: &mut serde_json::Value, f: &mut dyn FnMut(&mut serde_json::Value)) {
    let sequences = root.get_mut("sequences").and_then(|v| v.as_array_mut());
    for seq in sequences.into_iter().flatten() {
        let tracks = seq.get_mut("tracks").and_then(|v| v.as_array_mut());
        for track in tracks.into_iter().flatten() {
            let clips = track.get_mut("clips").and_then(|v| v.as_array_mut());
            clips.into_iter().flatten().for_each(&mut *f);
        }
    }
}

/// Retire d'un projet de format 4 ce que les domaines supprimés en 0.3 ne savent plus lire.
/// Travaille sur le JSON brut, AVANT la lecture typée (une variante d'enum disparue la ferait
/// échouer). Un lot de suppression ajoute ici UNE fonction `strip_<domaine>` et son appel dans
/// `strip_removed_domains` ; chaque fonction compte ce qu'elle retire avec `report.add`.
fn strip_removed_domains(root: &mut serde_json::Value) -> Vec<Removed> {
    let mut report = Report::default();
    strip_captions(root, &mut report);
    strip_shapes(root, &mut report);
    strip_nesting(root, &mut report);
    for_each_clip(root, &mut |clip| {
        strip_tracking(clip, &mut report);
        strip_effects(clip, &mut report);
    });
    strip_motion(root, &mut report);
    strip_speed(root, &mut report);
    report.0
}

/// Sous-titres : les pistes de sous-titres (une page = un clip) et les styles du projet.
fn strip_captions(root: &mut serde_json::Value, report: &mut Report) {
    if let Some(root) = root.as_object_mut() {
        root.remove("caption_styles");
    }
    let sequences = root.get_mut("sequences").and_then(|v| v.as_array_mut());
    for seq in sequences.into_iter().flatten() {
        let Some(tracks) = seq.get_mut("tracks").and_then(|v| v.as_array_mut()) else {
            continue;
        };
        for track in tracks.iter() {
            if track.get("kind").and_then(|k| k.as_str()) == Some("caption") {
                let pages = track
                    .get("clips")
                    .and_then(|c| c.as_array())
                    .map_or(0, Vec::len);
                // Une piste vide compte quand même pour un : le message doit la nommer.
                report.add("captions", pages.max(1));
            }
        }
        tracks.retain(|t| t.get("kind").and_then(|k| k.as_str()) != Some("caption"));
    }
}

/// Formes, images vectorielles et GIF animés : les clips forme, les clips des médias SVG et GIF
/// (et ces médias), et les stickers emoji (un clip texte en police `emoji`). Un clip retiré
/// emporte ses transitions, et sa piste s'il était le dernier.
fn strip_shapes(root: &mut serde_json::Value, report: &mut Report) {
    let is_vector_or_gif = |path: &str| {
        let path = path.to_ascii_lowercase();
        [".svg", ".svgz", ".gif"]
            .iter()
            .any(|ext| path.ends_with(ext))
    };
    let mut removed_media: Vec<String> = Vec::new();
    if let Some(media) = root.get_mut("media").and_then(|v| v.as_array_mut()) {
        media.retain(|m| {
            let path = m.get("path").and_then(|p| p.as_str()).unwrap_or("");
            if !is_vector_or_gif(path) {
                return true;
            }
            if let Some(id) = m.get("id").and_then(|i| i.as_str()) {
                removed_media.push(id.to_owned());
            }
            false
        });
    }
    report.add("shapes", removed_media.len());

    let removed = remove_clips(root, &|clip| {
        let source = clip.get("source");
        let kind = source.and_then(|s| s.get("type")).and_then(|t| t.as_str());
        let sticker = kind == Some("text")
            && source
                .and_then(|s| s.pointer("/style/font_family"))
                .and_then(|f| f.as_str())
                == Some("emoji");
        let vector_media = kind == Some("media")
            && source
                .and_then(|s| s.get("id"))
                .and_then(|i| i.as_str())
                .is_some_and(|id| removed_media.iter().any(|m| m == id));
        kind == Some("shape") || sticker || vector_media
    });
    report.add("shapes", removed);
}

/// Retire les clips que `is_removed` désigne, avec leurs transitions, et ôte le parent des clips
/// qui les avaient pour parent. Une piste qui perd ainsi tous ses clips disparaît aussi (elle
/// n'existait que pour eux : « Adj », « Cam »). Rend le nombre de clips retirés.
fn remove_clips(
    root: &mut serde_json::Value,
    is_removed: &dyn Fn(&serde_json::Value) -> bool,
) -> usize {
    let mut removed_clips: Vec<String> = Vec::new();
    let sequences = root.get_mut("sequences").and_then(|v| v.as_array_mut());
    for seq in sequences.into_iter().flatten() {
        let mut emptied: Vec<String> = Vec::new();
        let tracks = seq.get_mut("tracks").and_then(|v| v.as_array_mut());
        for track in tracks.into_iter().flatten() {
            let Some(clips) = track.get_mut("clips").and_then(|v| v.as_array_mut()) else {
                continue;
            };
            let had_clips = !clips.is_empty();
            clips.retain(|clip| {
                if !is_removed(clip) {
                    return true;
                }
                if let Some(id) = clip.get("id").and_then(|i| i.as_str()) {
                    removed_clips.push(id.to_owned());
                }
                false
            });
            if had_clips
                && clips.is_empty()
                && let Some(id) = track.get("id").and_then(|i| i.as_str())
            {
                emptied.push(id.to_owned());
            }
            if let Some(transitions) = track.get_mut("transitions").and_then(|v| v.as_array_mut()) {
                transitions.retain(|t| {
                    let gone = |key: &str| {
                        t.get(key)
                            .and_then(|f| f.as_str())
                            .is_some_and(|id| removed_clips.iter().any(|c| c == id))
                    };
                    !gone("from") && !gone("to")
                });
            }
        }
        if let Some(tracks) = seq.get_mut("tracks").and_then(|v| v.as_array_mut()) {
            tracks.retain(|t| {
                !t.get("id")
                    .and_then(|i| i.as_str())
                    .is_some_and(|id| emptied.iter().any(|e| e == id))
            });
        }
    }
    for_each_clip(root, &mut |clip| {
        let Some(props) = clip.get_mut("props").and_then(|v| v.as_object_mut()) else {
            return;
        };
        let orphan = props
            .get("parent")
            .and_then(|p| p.as_str())
            .is_some_and(|id| removed_clips.iter().any(|c| c == id));
        if orphan {
            props.insert("parent".to_owned(), serde_json::Value::Null);
        }
    });
    removed_clips.len()
}

/// Compositions imbriquées et calques de réglage : les clips qui jouent une autre séquence ou
/// qui règlent les pistes de dessous. Les séquences elles-mêmes restent des compositions du projet.
fn strip_nesting(root: &mut serde_json::Value, report: &mut Report) {
    let count = remove_clips(root, &|clip| {
        let kind = clip
            .get("source")
            .and_then(|s| s.get("type"))
            .and_then(|t| t.as_str());
        matches!(kind, Some("sequence" | "adjustment"))
    });
    report.add("nesting", count);
}

/// Effets, couleur et masques : la pile d'effets d'un clip (image, comportements, égaliseur),
/// ses masques, la bordure et l'ombre de l'incrustation. La réduction de bruit de la voix est
/// gardée : elle devient le réglage `clean_voice` du clip (son intensité, 0 si l'effet était
/// coupé).
fn strip_effects(clip: &mut serde_json::Value, report: &mut Report) {
    let Some(props) = clip.get_mut("props").and_then(|v| v.as_object_mut()) else {
        return;
    };
    if let Some(serde_json::Value::Array(effects)) = props.remove("effects") {
        let mut clean_voice: Option<f64> = None;
        let mut removed = 0;
        for effect in &effects {
            if effect.get("kind").and_then(|k| k.as_str()) != Some("noise_reduction") {
                removed += 1;
                continue;
            }
            let enabled = effect.get("enabled").and_then(|e| e.as_bool()) != Some(false);
            // Intensité : la valeur statique du paramètre `amount` (la première keyframe sinon).
            let amount = effect.pointer("/params/amount");
            let value = amount
                .and_then(|a| a.get("value"))
                .filter(|v| v.is_number())
                .or_else(|| amount.and_then(|a| a.pointer("/value/0/value")))
                .and_then(|v| v.as_f64())
                .unwrap_or(0.8);
            clean_voice = Some(if enabled { value.clamp(0.0, 1.0) } else { 0.0 });
        }
        if let Some(amount) = clean_voice {
            props.insert("clean_voice".to_owned(), serde_json::json!(amount));
        }
        report.add("effects", removed);
    }
    if let Some(serde_json::Value::Array(masks)) = props.remove("masks") {
        report.add("effects", masks.len());
    }
    if let Some(pip) = props.remove("pip") {
        let on = |part: &str| pip.pointer(&format!("/{part}/enabled")) == Some(&true.into());
        if on("border") || on("shadow") {
            report.add("effects", 1);
        }
    }
}

/// Mouvement 2D avancé : les clips caméra et pivot (null) et le parent d'un clip. La position,
/// l'échelle, la rotation, le point d'ancrage et leurs keyframes sont gardés ; un préréglage de
/// caméra posé sur un clip n'était que des keyframes, il reste donc tel quel.
fn strip_motion(root: &mut serde_json::Value, report: &mut Report) {
    let mut links = 0;
    for_each_clip(root, &mut |clip| {
        let Some(props) = clip.get_mut("props").and_then(|v| v.as_object_mut()) else {
            return;
        };
        if props.remove("parent").is_some_and(|p| p.is_string()) {
            links += 1;
        }
    });
    let clips = remove_clips(root, &|clip| {
        let kind = clip
            .get("source")
            .and_then(|s| s.get("type"))
            .and_then(|t| t.as_str());
        matches!(kind, Some("camera" | "null"))
    });
    report.add("motion", links + clips);
}

/// Vitesse avancée : les arrêts sur image sont retirés (avec leurs transitions), une rampe de
/// vitesse devient la vitesse constante qui lit la même matière sur la même durée, la lecture
/// inverse est coupée (le clip se lit dans le sens normal). La vitesse constante est gardée.
fn strip_speed(root: &mut serde_json::Value, report: &mut Report) {
    let freezes = remove_clips(root, &|clip| {
        clip.pointer("/props/speed/type").and_then(|t| t.as_str()) == Some("freeze")
    });
    let mut changed = 0;
    for_each_clip(root, &mut |clip| {
        let duration = clip.get("duration").and_then(|d| d.as_f64()).unwrap_or(0.0);
        let Some(props) = clip.get_mut("props").and_then(|v| v.as_object_mut()) else {
            return;
        };
        if props.remove("reversed") == Some(true.into()) {
            changed += 1;
        }
        let is_ramp = props
            .get("speed")
            .and_then(|s| s.get("type"))
            .and_then(|t| t.as_str())
            == Some("ramp");
        if is_ramp {
            let rate = props
                .get("speed")
                .map_or(1.0, |speed| ramp_mean_rate(speed, duration));
            props.insert(
                "speed".to_owned(),
                serde_json::json!({ "type": "constant", "rate": rate }),
            );
            changed += 1;
        }
    });
    report.add("speed", freezes + changed);
}

/// Vitesse moyenne d'une rampe sur `duration` flicks : linéaire entre deux points, constante
/// avant le premier et après le dernier. Bornée à 0,1 .. 10 comme toute vitesse.
fn ramp_mean_rate(speed: &serde_json::Value, duration: f64) -> f64 {
    let points: Vec<(f64, f64)> = speed
        .get("points")
        .and_then(|p| p.as_array())
        .map(|list| {
            list.iter()
                .filter_map(|p| Some((p.get("time")?.as_f64()?, p.get("rate")?.as_f64()?)))
                .collect()
        })
        .unwrap_or_default();
    let (Some(first), Some(last)) = (points.first(), points.last()) else {
        return 1.0;
    };
    let rate_at = |t: f64| {
        if t <= first.0 {
            return first.1;
        }
        for pair in points.windows(2) {
            let ((ta, ra), (tb, rb)) = (pair[0], pair[1]);
            if t <= tb {
                return ra + (rb - ra) * (t - ta) / (tb - ta).max(1.0);
            }
        }
        last.1
    };
    // La vitesse est linéaire entre deux de ces instants : des trapèzes donnent l'intégrale exacte.
    let mut cuts: Vec<f64> = vec![0.0, duration];
    cuts.extend(
        points
            .iter()
            .map(|p| p.0)
            .filter(|t| *t > 0.0 && *t < duration),
    );
    cuts.sort_by(|a, b| a.total_cmp(b));
    let area: f64 = cuts
        .windows(2)
        .map(|w| (w[1] - w[0]) * (rate_at(w[0]) + rate_at(w[1])) / 2.0)
        .sum();
    if duration <= 0.0 {
        return 1.0;
    }
    (area / duration).clamp(0.1, 10.0)
}

/// Trackine : les quatre coins d'un clip et l'effet Stabiliser.
fn strip_tracking(clip: &mut serde_json::Value, report: &mut Report) {
    let Some(props) = clip.get_mut("props").and_then(|v| v.as_object_mut()) else {
        return;
    };
    if props.remove("corners").is_some_and(|v| !v.is_null()) {
        report.add("tracking", 1);
    }
    if let Some(effects) = props.get_mut("effects").and_then(|v| v.as_array_mut()) {
        let before = effects.len();
        effects.retain(|e| e.get("kind").and_then(|k| k.as_str()) != Some("stabilize"));
        report.add("tracking", before - effects.len());
    }
}

/// Charge un projet. Un projet d'un ancien format est migré ; ce qui a été retiré est perdu pour de bon.
pub fn load_project(path: &Path) -> Result<Project, PersistError> {
    load_project_reporting(path).map(|(project, _)| project)
}

/// Comme `load_project`, avec la liste de ce que la migration a retiré (vide pour un projet à jour).
pub fn load_project_reporting(path: &Path) -> Result<(Project, Vec<Removed>), PersistError> {
    let bytes = read_limited(path, MAX_PROJECT_BYTES, &[]).map_err(io_error(path))?;
    let text = String::from_utf8(bytes).map_err(|_| PersistError::Invalid {
        path: path.to_owned(),
        reason: "not UTF-8 text".into(),
    })?;
    // On lit d'abord seulement la version, pour refuser proprement un format plus récent.
    #[derive(Deserialize)]
    struct VersionOnly {
        format_version: u32,
    }
    let version: VersionOnly =
        serde_json::from_str(&text).map_err(|source| PersistError::Json {
            path: path.to_owned(),
            source,
        })?;
    if version.format_version > FORMAT_VERSION {
        return Err(PersistError::TooNew {
            found: version.format_version,
            supported: FORMAT_VERSION,
        });
    }
    let json_error = |source| PersistError::Json {
        path: path.to_owned(),
        source,
    };
    // Lu d'abord en JSON brut pour borner tous les nombres entiers (les temps), puis en projet.
    let mut value: serde_json::Value = serde_json::from_str(&text).map_err(json_error)?;
    let invalid = |reason: String| PersistError::Invalid {
        path: path.to_owned(),
        reason,
    };
    integers_in_range(&value).map_err(invalid)?;
    // Un projet plus ancien perd d'abord ce que le code actuel ne sait plus lire (voir `strip_removed_domains`).
    // Seulement avant 6 : tous les domaines ont été retirés avant le format 6, et la passe
    // retirerait les nuls et les parents revenus en 7 (0.5).
    let removed = if version.format_version < 6 {
        strip_removed_domains(&mut value)
    } else {
        Vec::new()
    };
    let mut project: Project = serde_json::from_value(value).map_err(json_error)?;
    migrate(&mut project, version.format_version);
    validate_loaded(&project).map_err(invalid)?;
    Ok((project, removed))
}

/// Un projet vient peut-être d'ailleurs (partagé, téléchargé) : ce qui ferait paniquer ou
/// déborder l'app plus loin est refusé ici, comme un fichier illisible.
fn validate_loaded(project: &Project) -> Result<(), String> {
    let mut rates = vec![project.settings.fps];
    rates.extend(project.sequences.iter().map(|s| s.fps));
    rates.extend(
        project
            .media
            .iter()
            .filter_map(|m| m.info.as_ref())
            .map(|i| i.fps),
    );
    if rates.iter().any(|r| r.num == 0 || r.den == 0) {
        return Err("a frame rate is zero".into());
    }
    let settings = &project.settings;
    let mut formats = vec![(settings.width, settings.height, settings.sample_rate)];
    formats.extend(
        project
            .sequences
            .iter()
            .map(|s| (s.width, s.height, s.sample_rate)),
    );
    let side_ok = |side: u32| (1..=MAX_SEQUENCE_SIDE).contains(&side);
    if formats
        .iter()
        .any(|&(w, h, rate)| !side_ok(w) || !side_ok(h) || rate == 0)
    {
        return Err("a sequence size or sample rate is out of range".into());
    }
    // Les mêmes invariants qu'après chaque transaction (empreintes sûres comprises ;
    // `before` = le projet lui-même : aucune piste verrouillée n'a « changé »).
    crate::invariants::check(project, project).map_err(|e| e.to_string())
}

/// Dans un projet, les seuls entiers 64 bits sont des temps (`Flicks`) ; les autres (tailles,
/// graines) tiennent sur 32 bits. Borner tous les entiers évite qu'un temps énorme fasse
/// déborder un calcul plus loin.
fn integers_in_range(value: &serde_json::Value) -> Result<(), String> {
    match value {
        serde_json::Value::Number(n) => {
            let fits = match (n.as_i64(), n.as_u64()) {
                (Some(i), _) => i.unsigned_abs() <= MAX_PROJECT_FLICKS as u64,
                (None, Some(u)) => u <= MAX_PROJECT_FLICKS as u64,
                // Un flottant (volume, position…) n'est pas un temps.
                (None, None) => true,
            };
            if fits {
                Ok(())
            } else {
                Err(format!("number {n} is out of range"))
            }
        }
        serde_json::Value::Array(items) => items.iter().try_for_each(integers_in_range),
        serde_json::Value::Object(fields) => fields.values().try_for_each(integers_in_range),
        _ => Ok(()),
    }
}

/// Met un projet d'un ancien format au format courant.
fn migrate(project: &mut Project, from: u32) {
    // 1 → 2 (V5) : seul l'easing `Spring` est apparu, aucune donnée existante ne change.
    if from < 2 {
        project.format_version = 2;
    }
    // 2 → 3 (V6) : effets des clips et mixage des pistes, absents d'un ancien projet (valeurs
    // par défaut de serde) ; une app V5 refuse un projet v3 au lieu de perdre ses effets.
    if from < 3 {
        project.format_version = 3;
    }
    // 3 → 4 (0.3) : clips `Sequence` (compositions imbriquées) et `Adjustment` (calques de
    // réglage) ; aucune donnée existante ne change, une app 0.2 refuse un projet v4.
    if from < 4 {
        project.format_version = 4;
    }
    // 4 → 5 (0.3, refresh) : les domaines supprimés sont retirés du JSON avant la lecture typée
    // (`strip_removed_domains`) ; une app 0.2 refuse un projet v5.
    if from < 5 {
        project.format_version = 5;
    }
    // 5 → 6 (0.3) : ducking des pistes (`Track.ducking`, coupé par défaut). Les keyframes de
    // volume qu'écrivait l'ancien `ApplyDucking` restent telles quelles (rien ne les distingue
    // des keyframes posées à la main) ; une app 0.3.2 refuse un projet v6 au lieu de perdre le réglage.
    if from < 6 {
        project.format_version = 6;
    }
    // 6 → 7 (0.5) : objets nuls et parenté, absents d'un projet 6 (rien à transformer) ; une
    // app 0.4 refuse un projet 7 au lieu de perdre ses nuls. Seul passage de la 0.5 : masques et
    // effets ajoutent leurs champs en `serde(default)` dans ce format 7 (docs/milestones/0.5.md).
    if from < 7 {
        project.format_version = 7;
    }
    // 7 → 8 (0.6) : formes, caméra, calques d'effets, comportements, lien à la caméra, effets de
    // piste, médias vectoriels : tous absents d'un projet 7 (champs en `serde(default)`, rien à
    // transformer) ; une app 0.5 refuse un projet 8 au lieu de perdre ses formes. Seul passage
    // de la 0.6 (docs/milestones/0.6.md). Un projet du tag `avant-refresh` (format 4) passe
    // toujours par `strip_removed_domains` : ses formes, caméras et calques de réglage (anciens
    // champs) sont retirés et signalés, jamais relus comme ceux de la 0.6.
    if from < 8 {
        project.format_version = 8;
    }
    // 8 → 9 (refonte des effets, docs/effets/refonte-v1.md) : nouveaux types d'effets, rien à
    // transformer. Les zooms d'impact déjà posés restent des keyframes d'échelle (aucune
    // migration) ; une app 0.6.7 refuse un projet 9 au lieu d'échouer sur un effet inconnu.
    if from < 9 {
        project.format_version = 9;
    }
    // 9 → 10 (manques TikTok, 0.8) : mots grisés, modes de fusion, fonds par ligne et par mot ;
    // nouveaux choix seulement, rien à transformer.
    if from < 10 {
        project.format_version = 10;
    }
    // 10 → 11 (dérush par l'IA) : plages « à voir », groupes de variantes, origine IA ; absents
    // d'un projet 10 (plages faites à la main), rien à transformer.
    if from < 11 {
        project.format_version = 11;
    }
    // 11 → 12 (0.9) : compositions HyperFrames (média et réglages par clip), absentes d'un projet 11 ;
    // une app 0.8 refuse un projet 12 au lieu de perdre ses compositions.
    if from < 12 {
        project.format_version = 12;
    }
}

/// Une action de l'utilisateur ou de l'IA, telle qu'enregistrée dans le journal.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum JournalAction {
    Apply { transaction: Transaction },
    Undo,
    Redo,
    GoTo { snapshot: SnapshotId },
}

/// Une ligne de `history.jsonl`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JournalEntry {
    /// Horodatage en millisecondes depuis 1970, fourni par l'appelant (jamais lu dans `core`).
    pub timestamp_ms: u64,
    /// Snapshot courant AVANT l'action.
    pub parent_snapshot: SnapshotId,
    #[serde(flatten)]
    pub action: JournalAction,
}

/// Exécute une action sur l'éditeur. Chemin unique pour l'usage normal et pour le rejeu :
/// c'est ce qui garantit qu'un rejeu donne le même résultat.
pub fn perform(editor: &mut Editor, action: &JournalAction) -> Result<(), CommandError> {
    match action {
        JournalAction::Apply { transaction } => editor.dispatch(transaction).map(|_| ()),
        JournalAction::Undo => editor.undo(),
        JournalAction::Redo => editor.redo(),
        JournalAction::GoTo { snapshot } => editor.go_to(*snapshot),
    }
}

/// Ajoute une ligne au journal (le fichier est créé au besoin).
pub fn append_journal(path: &Path, entry: &JournalEntry) -> Result<(), PersistError> {
    let mut line = serde_json::to_string(entry).map_err(|source| PersistError::Json {
        path: path.to_owned(),
        source,
    })?;
    line.push('\n');
    let mut file = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .map_err(io_error(path))?;
    file.write_all(line.as_bytes()).map_err(io_error(path))?;
    file.sync_data().map_err(io_error(path))
}

/// Lit le journal. Une dernière ligne incomplète (crash en pleine écriture) est ignorée.
pub fn read_journal(path: &Path) -> Result<Vec<JournalEntry>, PersistError> {
    let file = fs::File::open(path).map_err(io_error(path))?;
    let lines: Vec<String> = io::BufReader::new(file)
        .lines()
        .collect::<Result<_, _>>()
        .map_err(io_error(path))?;
    let mut entries = Vec::with_capacity(lines.len());
    for (index, line) in lines.iter().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        match serde_json::from_str(line) {
            Ok(entry) => entries.push(entry),
            Err(_) if index + 1 == lines.len() => break, // dernière ligne tronquée
            Err(source) => {
                return Err(PersistError::Json {
                    path: path.to_owned(),
                    source,
                });
            }
        }
    }
    Ok(entries)
}

/// Rejoue un journal depuis l'état initial du projet.
pub fn replay(initial: Project, entries: &[JournalEntry]) -> Result<Editor, PersistError> {
    let mut editor = Editor::new(initial);
    for (index, entry) in entries.iter().enumerate() {
        perform(&mut editor, &entry.action).map_err(|source| PersistError::Replay {
            line: index + 1,
            source,
        })?;
    }
    Ok(editor)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)] // code de test

    use super::*;
    use crate::ids::{ProjectId, SequenceId};

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("bobine-atomic-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn une_ecriture_coupee_au_milieu_laisse_le_dernier_fichier_valide() {
        let dir = temp("midway");
        let path = dir.join("p.bobine");
        let mut project = Project::new(ProjectId::new("P"), SequenceId::new("S"));
        project.sequences[0].name = "avant".into();
        save_project(&path, &project).unwrap();

        project.sequences[0].name = "après".into();
        let json = serde_json::to_string_pretty(&project).unwrap();
        let cut = write_atomic(&path, json.as_bytes(), || {
            Err(io::Error::other("disque plein"))
        });

        assert!(cut.is_err());
        assert_eq!(load_project(&path).unwrap().sequences[0].name, "avant");
        // Pas de temporaire à moitié écrit laissé derrière.
        assert!(!dir.join("p.tmp").exists());
        let _ = fs::remove_dir_all(&dir);
    }
}
