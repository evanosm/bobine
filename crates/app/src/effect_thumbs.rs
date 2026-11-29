//! Vignettes du panneau Effets (0.5) : chaque effet montré sur l'image RÉELLE du montage, rendu
//! par le vrai moteur (le chemin de l'export : `ExportFrames`, compositing hors écran, passes
//! d'effets de `editor-render`).
//!
//! L'UI envoie, pour chaque vignette, les commandes qui la posent (les mêmes qu'un clic) et les
//! instants à rendre : un seul pour une image figée, plusieurs pour une courte boucle (zoom
//! d'impact, tremblement, flash ; l'effet bouge sur l'image vidéo du premier instant, gardée
//! fixe pour ne décoder qu'une image). Les commandes s'appliquent à une COPIE du projet : rien n'entre
//! dans l'historique, le projet n'est jamais modifié. Chaque vignette revient en une bande PNG
//! (ses images côte à côte), que l'UI fait défiler en CSS.

use crate::export::ExportFrames;
use crate::timeline::Timeline;
use base64::Engine;
use editor_core::model::Project;
use editor_core::{Command, Flicks, Origin, Transaction};
use editor_render::{OffscreenRenderer, ScaleMode, output_frame_scale};
use serde::Deserialize;
use specta::Type;
use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use tauri::AppHandle;

/// Bornes d'une demande : la taille d'une image, le nombre d'images d'une boucle, de vignettes.
const MAX_SIDE: u32 = 512;
// 64 images : une bande de 64 × 240 px reste sous la limite des textures de la webview (16 384 px).
// Même plafond côté UI (`MAX_THUMB_FRAMES`, `effectThumbs.ts`) : la bande jouée a ce nombre d'images.
const MAX_FRAMES: usize = 64;
const MAX_VARIANTS: usize = 48;

/// Une planche de vignettes à rendre.
#[derive(Debug, Clone, Deserialize, Type)]
pub struct EffectThumbsRequest {
    /// Taille d'une image, en pixels ; la séquence la remplit (recadrée au centre).
    pub width: u32,
    pub height: u32,
    pub variants: Vec<ThumbVariant>,
}

/// Une vignette : les commandes qui posent son effet (sur une copie du projet) et les instants de
/// la séquence à rendre, dans l'ordre de la bande. Les images vidéo sont celles du plus petit
/// instant : dans une boucle, seuls placement, effets et keyframes avancent.
#[derive(Debug, Clone, Deserialize, Type)]
pub struct ThumbVariant {
    pub commands: Vec<Command>,
    pub times: Vec<Flicks>,
}

/// Numéro de la dernière demande : une demande plus récente abandonne celle en cours.
static LATEST: AtomicU64 = AtomicU64::new(0);
/// Rendu hors écran gardé d'une demande à l'autre (créer un GPU coûte des dizaines de ms).
static RENDERER: Mutex<Option<((u32, u32), OffscreenRenderer)>> = Mutex::new(None);

/// Rend la planche des vignettes sur la séquence active : une bande PNG (en base64) par vignette,
/// `None` pour une vignette dont les commandes sont refusées. Renvoie `None` si une demande plus
/// récente est arrivée entre-temps (rendu périmé abandonné).
#[tauri::command]
#[specta::specta]
pub async fn render_effect_thumbs(
    request: EffectThumbsRequest,
    app: AppHandle,
) -> Result<Option<Vec<Option<String>>>, String> {
    let mine = LATEST.fetch_add(1, Ordering::SeqCst) + 1;
    let project = crate::project::current_project(&app);
    // Décodage et GPU : hors du thread principal, l'UI ne se fige jamais.
    tauri::async_runtime::spawn_blocking(move || {
        let stale = || LATEST.load(Ordering::SeqCst) != mine;
        // Une seule planche à la fois ; la suivante attend ici, puis la précédente est périmée.
        let mut slot = RENDERER.lock().unwrap_or_else(|p| p.into_inner());
        if stale() {
            return Ok(None);
        }
        let size = (
            request.width.clamp(16, MAX_SIDE),
            request.height.clamp(16, MAX_SIDE),
        );
        if slot.as_ref().is_none_or(|(s, _)| *s != size) {
            let renderer = OffscreenRenderer::new(size.0, size.1, false)
                .map_err(|e| format!("no GPU: {e}"))?;
            *slot = Some((size, renderer));
        }
        let Some((_, renderer)) = slot.as_mut() else {
            return Err("no GPU".to_string());
        };
        render_thumbs(&project, &request, renderer, &stale)
    })
    .await
    .map_err(|e| e.to_string())?
    .inspect_err(|error| tracing::warn!(%error, "planche des vignettes d'effets"))
}

/// La planche, sans Tauri (testée directement). `renderer` donne la taille d'une image ;
/// `stale` dit qu'une demande plus récente attend : on s'arrête entre deux images.
pub fn render_thumbs(
    project: &Project,
    request: &EffectThumbsRequest,
    renderer: &mut OffscreenRenderer,
    stale: &dyn Fn() -> bool,
) -> Result<Option<Vec<Option<String>>>, String> {
    let (width, height) = renderer.size();
    let variants = &request.variants[..request.variants.len().min(MAX_VARIANTS)];
    // Chaque vignette sur sa copie du projet. `apply_transaction` ne touche pas `project`.
    let timelines: Vec<Option<Timeline>> = variants
        .iter()
        .map(|variant| {
            // Sans commande : l'image telle quelle (une transaction vide est refusée).
            let copy = if variant.commands.is_empty() {
                project.clone()
            } else {
                let transaction = Transaction {
                    label: String::new(),
                    origin: Origin::User,
                    commands: variant.commands.clone(),
                };
                match editor_core::apply_transaction(project, &transaction) {
                    Ok(applied) => applied.project,
                    Err(error) => {
                        // Vignette laissée vide : la raison va au journal, sinon rien ne la dit.
                        tracing::warn!(%error, "vignette d'effet non rendue");
                        return None;
                    }
                }
            };
            // Les originaux (pas de proxy), comme l'export.
            Timeline::from_project(&copy, &HashMap::new())
        })
        .collect();

    // Toutes les images à rendre : (image du média, instant, vignette, place dans la bande).
    // Une boucle garde l'image vidéo de son premier instant (seul l'effet bouge) : une seule
    // image décodée par vignette. Triées par image du média : les décodeurs avancent sans
    // revenir en arrière, et les vignettes d'une même image réutilisent l'image décodée.
    let mut jobs: Vec<(Flicks, Flicks, usize, usize)> = Vec::new();
    for (v, variant) in variants.iter().enumerate() {
        let times = &variant.times[..variant.times.len().min(MAX_FRAMES)];
        let Some(&media_at) = times.iter().min() else {
            continue;
        };
        if timelines[v].is_none() {
            continue;
        }
        for (i, &time) in times.iter().enumerate() {
            jobs.push((media_at, time, v, i));
        }
    }
    jobs.sort();

    let row = width as usize * 4;
    let mut strips: Vec<Option<Vec<u8>>> = variants
        .iter()
        .zip(&timelines)
        .map(|(variant, timeline)| {
            let frames = variant.times.len().min(MAX_FRAMES);
            (timeline.is_some() && frames > 0).then(|| vec![0; row * frames * height as usize])
        })
        .collect();
    let mut frames = ExportFrames::new(false);
    for (media_at, time, v, i) in jobs {
        if stale() {
            return Ok(None);
        }
        let (Some(timeline), Some(strip)) = (&timelines[v], strips[v].as_mut()) else {
            continue;
        };
        let sequence = (timeline.sequence.width, timeline.sequence.height);
        let scale = output_frame_scale(sequence, (width, height), ScaleMode::Fill);
        let draws = frames.draws_with_media_at(timeline, time, media_at, renderer)?;
        let rgba = renderer
            .render(sequence, scale, &draws)
            .map_err(|e| e.to_string())?;
        // Image `i` de la bande : colonne `i`, ligne par ligne.
        let count = variants[v].times.len().min(MAX_FRAMES);
        let strip_row = row * count;
        for y in 0..height as usize {
            let from = &rgba[y * row..(y + 1) * row];
            let at = y * strip_row + i * row;
            strip[at..at + row].copy_from_slice(from);
        }
    }

    let mut images = Vec::new();
    for (variant, strip) in variants.iter().zip(strips) {
        let Some(strip) = strip else {
            images.push(None);
            continue;
        };
        let count = variant.times.len().min(MAX_FRAMES) as u32;
        // Compression rapide : l'image ne quitte pas la machine (deux fois moins de temps).
        let png = crate::look::encode_png(&strip, width * count, height, png::Compression::Fast)?;
        images.push(Some(base64::engine::general_purpose::STANDARD.encode(png)));
    }
    Ok(Some(images))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)] // code de test

    use super::*;
    use editor_core::clip_effects::EffectKind;
    use editor_core::command::{AddEffect, AddTextClip, SetSequenceSettings};
    use editor_core::graphics::TextStylePatch;
    use editor_core::ids::{ClipId, EffectId, ProjectId, SequenceId, TrackId};
    use editor_core::{Editor, Rational};

    /// Un grand titre blanc de deux secondes sur fond noir, en 1280 × 720 à 25 i/s.
    fn title_project() -> Project {
        let mut editor = Editor::new(Project::new(ProjectId::new("p"), SequenceId::new("s")));
        editor
            .dispatch(&Transaction {
                label: "test".into(),
                origin: Origin::User,
                commands: vec![
                    Command::SetSequenceSettings(SetSequenceSettings {
                        width: Some(1280),
                        height: Some(720),
                        fps: Some(Rational::new_unchecked(25, 1)),
                        auto_settings: Some(false),
                        conform: None,
                        micro_fades: None,
                    }),
                    Command::AddTextClip(AddTextClip {
                        id: ClipId::new("t"),
                        track: TrackId::new("s.v1"),
                        at: Flicks::ZERO,
                        duration: Some(Flicks::from_seconds(2)),
                        text: "BOBINE".into(),
                        style: Some(TextStylePatch {
                            font_size: Some(260.0),
                            ..Default::default()
                        }),
                        position: None,
                        mode: None,
                    }),
                ],
            })
            .unwrap();
        editor.project().clone()
    }

    fn add_effect(kind: EffectKind, preset: Option<&str>) -> Command {
        Command::AddEffect(AddEffect {
            clips: vec![ClipId::new("t")],
            effect: EffectId::new("thumb"),
            kind,
            preset: preset.map(String::from),
            index: None,
        })
    }

    fn decode(base64_png: &str) -> (u32, u32, Vec<u8>) {
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(base64_png)
            .unwrap();
        let mut reader = png::Decoder::new(std::io::Cursor::new(bytes))
            .read_info()
            .unwrap();
        let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut pixels).unwrap();
        pixels.truncate(info.buffer_size());
        (info.width, info.height, pixels)
    }

    /// Luminosité moyenne (0 à 255) d'une image RVB.
    fn mean(pixels: &[u8]) -> f64 {
        pixels.iter().map(|&p| f64::from(p)).sum::<f64>() / pixels.len() as f64
    }

    fn renderer(width: u32, height: u32) -> Option<OffscreenRenderer> {
        match OffscreenRenderer::new(width, height, false) {
            Ok(r) => Some(r),
            Err(e) => {
                eprintln!("pas de GPU : test ignoré ({e})");
                None
            }
        }
    }

    #[test]
    fn the_sheet_shows_each_effect_on_the_frame_without_touching_the_project() {
        let project = title_project();
        let before = project.clone();
        let Some(mut renderer) = renderer(160, 90) else {
            return;
        };
        let at = |frame| vec![Flicks::from_frame(frame, Rational::new_unchecked(25, 1))];
        let request = EffectThumbsRequest {
            width: 160,
            height: 90,
            variants: vec![
                // Sans effet : la référence.
                ThumbVariant {
                    commands: vec![],
                    times: at(10),
                },
                ThumbVariant {
                    commands: vec![add_effect(EffectKind::Flash, Some("black"))],
                    times: at(0),
                },
                ThumbVariant {
                    commands: vec![add_effect(EffectKind::GaussianBlur, Some("strong"))],
                    times: at(10),
                },
                // Une boucle de trois images : bande de trois largeurs.
                ThumbVariant {
                    commands: vec![add_effect(EffectKind::Filter, Some("night"))],
                    times: vec![
                        Flicks::from_frame(10, Rational::new_unchecked(25, 1)),
                        Flicks::from_frame(11, Rational::new_unchecked(25, 1)),
                        Flicks::from_frame(12, Rational::new_unchecked(25, 1)),
                    ],
                },
                // Une commande refusée (clip inconnu) : pas d'image, les autres restent.
                ThumbVariant {
                    commands: vec![Command::AddEffect(AddEffect {
                        clips: vec![ClipId::new("absent")],
                        effect: EffectId::new("thumb"),
                        kind: EffectKind::Vignette,
                        preset: None,
                        index: None,
                    })],
                    times: at(10),
                },
            ],
        };
        let images = render_thumbs(&project, &request, &mut renderer, &|| false)
            .unwrap()
            .unwrap();
        assert_eq!(images.len(), 5);
        let plain = decode(images[0].as_ref().unwrap());
        let flash = decode(images[1].as_ref().unwrap());
        let blur = decode(images[2].as_ref().unwrap());
        let night = decode(images[3].as_ref().unwrap());
        assert!(images[4].is_none());

        assert_eq!((plain.0, plain.1), (160, 90));
        assert_eq!((night.0, night.1), (480, 90));
        // Le titre est là : des pixels blancs sur du noir.
        let white = |p: &[u8]| p.as_chunks::<3>().0.iter().filter(|c| c[0] > 230).count();
        assert!(white(&plain.2) > 200, "{} pixels blancs", white(&plain.2));
        // Flash noir sur la première image du clip : le titre disparaît.
        assert!(white(&flash.2) * 10 < white(&plain.2));
        // Flou fort : le blanc franc s'étale et disparaît en grande partie.
        assert!(white(&blur.2) * 2 < white(&plain.2));
        // Nuit : plus sombre que l'image sans effet.
        let first_night: Vec<u8> = night
            .2
            .chunks(480 * 3)
            .flat_map(|line| line[..160 * 3].to_vec())
            .collect();
        assert!(mean(&first_night) < mean(&plain.2));
        // Rien n'a touché le projet.
        assert_eq!(project, before);
    }

    /// Le clip `c` (3 s de vidéo caméra 1080p à 30 i/s, `fixtures` d'`editor-media`) en 1920 × 1080.
    fn camera_project() -> Option<Project> {
        use editor_core::command::{AddClip, ImportMedia, ImportedAsset, SetMediaInfo};
        use editor_core::ids::MediaId;
        let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../media/tests/fixtures/camera-1080p-h264-aac.mp4");
        if !path.exists() {
            eprintln!("vidéo de test absente : test ignoré");
            return None;
        }
        let info = editor_media::probe(&path).unwrap().to_media_info();
        let mut editor = Editor::new(Project::new(ProjectId::new("p"), SequenceId::new("s")));
        let commands = vec![
            Command::SetSequenceSettings(SetSequenceSettings {
                width: Some(1920),
                height: Some(1080),
                fps: Some(Rational::new_unchecked(30, 1)),
                auto_settings: Some(false),
                conform: None,
                micro_fades: None,
            }),
            Command::ImportMedia(ImportMedia {
                assets: vec![ImportedAsset {
                    id: MediaId::new("m"),
                    path: path.display().to_string(),
                    fingerprint: "m".into(),
                }],
            }),
            Command::SetMediaInfo(SetMediaInfo {
                media: MediaId::new("m"),
                info,
            }),
            Command::AddClip(AddClip {
                id: ClipId::new("t"),
                media: MediaId::new("m"),
                track: TrackId::new("s.v1"),
                at: Flicks::ZERO,
                source_in: None,
                duration: None,
                mode: None,
            }),
        ];
        editor
            .dispatch(&Transaction {
                label: "test".into(),
                origin: Origin::User,
                commands,
            })
            .unwrap();
        Some(editor.project().clone())
    }

    /// La planche du panneau : 11 images figées et 3 boucles de `loop_frames` images (zoom d'impact,
    /// tremblement, flash), comme `thumbVariants` côté UI, autour de l'image 30.
    fn panel_request(width: u32, height: u32, loop_frames: i64) -> EffectThumbsRequest {
        use editor_core::command::PunchIn;
        let fps = Rational::new_unchecked(30, 1);
        let still = |kind, preset: Option<&str>| ThumbVariant {
            commands: vec![add_effect(kind, preset)],
            times: vec![Flicks::from_frame(30, fps)],
        };
        let looped = |commands| ThumbVariant {
            commands,
            times: (30..30 + loop_frames)
                .map(|f| Flicks::from_frame(f, fps))
                .collect(),
        };
        let mut variants = vec![
            looped(vec![Command::PunchIn(PunchIn {
                clip: ClipId::new("t"),
                at: Flicks::from_frame(32, fps),
                amount: None,
                frames: None,
                release: None,
                effect: None,
            })]),
            looped(vec![add_effect(EffectKind::Shake, None)]),
            looped(vec![add_effect(EffectKind::Flash, None)]),
            still(EffectKind::GaussianBlur, None),
            still(EffectKind::Vignette, None),
            still(EffectKind::Color, None),
        ];
        for look in [
            "warm", "cool", "mono", "faded", "cinema", "vintage", "vivid", "night",
        ] {
            variants.push(still(EffectKind::Filter, Some(look)));
        }
        EffectThumbsRequest {
            width,
            height,
            variants,
        }
    }

    #[test]
    fn a_mono_filter_tile_shows_the_video_frame_in_grey() {
        let Some(project) = camera_project() else {
            return;
        };
        let Some(mut renderer) = renderer(160, 90) else {
            return;
        };
        let at = vec![Flicks::from_frame(30, Rational::new_unchecked(30, 1))];
        let request = EffectThumbsRequest {
            width: 160,
            height: 90,
            variants: vec![
                ThumbVariant {
                    commands: vec![],
                    times: at.clone(),
                },
                ThumbVariant {
                    commands: vec![add_effect(EffectKind::Filter, Some("mono"))],
                    times: at,
                },
            ],
        };
        let images = render_thumbs(&project, &request, &mut renderer, &|| false)
            .unwrap()
            .unwrap();
        // Écart moyen entre les canaux : la couleur de la vidéo, puis presque rien en mono.
        let colorfulness = |png: &str| {
            let (_, _, pixels) = decode(png);
            let chunks = pixels.as_chunks::<3>().0;
            chunks
                .iter()
                .map(|p| {
                    let (r, g, b) = (i32::from(p[0]), i32::from(p[1]), i32::from(p[2]));
                    f64::from((r - g).abs() + (g - b).abs())
                })
                .sum::<f64>()
                / chunks.len() as f64
        };
        let plain = colorfulness(images[0].as_ref().unwrap());
        let mono = colorfulness(images[1].as_ref().unwrap());
        assert!(plain > 8.0, "la vidéo a des couleurs : {plain}");
        assert!(mono < plain / 4.0, "mono {mono}, sans effet {plain}");
    }

    #[test]
    fn a_loop_keeps_the_video_frame_of_its_first_instant() {
        let Some(project) = camera_project() else {
            return;
        };
        let Some(mut renderer) = renderer(160, 90) else {
            return;
        };
        let fps = Rational::new_unchecked(30, 1);
        // Sans effet, trois images d'une vidéo qui bouge : les trois colonnes sont identiques.
        let still = |frame| ThumbVariant {
            commands: vec![],
            times: vec![Flicks::from_frame(frame, fps)],
        };
        let request = EffectThumbsRequest {
            width: 160,
            height: 90,
            variants: vec![
                ThumbVariant {
                    commands: vec![],
                    times: vec![
                        Flicks::from_frame(40, fps),
                        Flicks::from_frame(20, fps),
                        Flicks::from_frame(60, fps),
                    ],
                },
                still(20),
                still(60),
            ],
        };
        let images = render_thumbs(&project, &request, &mut renderer, &|| false)
            .unwrap()
            .unwrap();
        // La vidéo bouge bien entre ces deux instants.
        assert_ne!(
            decode(images[1].as_ref().unwrap()).2,
            decode(images[2].as_ref().unwrap()).2
        );
        let (width, height, pixels) = decode(images[0].as_ref().unwrap());
        assert_eq!((width, height), (480, 90));
        let column = |c: usize| -> Vec<u8> {
            pixels
                .chunks(480 * 3)
                .flat_map(|line| line[c * 160 * 3..(c + 1) * 160 * 3].to_vec())
                .collect()
        };
        assert_eq!(column(0), column(1));
        assert_eq!(column(1), column(2));
    }

    /// Coût d'une planche du panneau (bench/RESULTS.md) :
    /// `cargo test -p bobine --release --lib -- --ignored --nocapture effect_thumbs_cost`.
    #[test]
    #[ignore = "mesure, à lancer à la main en release"]
    fn effect_thumbs_cost_on_this_machine() {
        let Some(project) = camera_project() else {
            return;
        };
        for (width, height, loop_frames) in [(160, 90, 20), (240, 135, 20), (240, 135, 1)] {
            let started = std::time::Instant::now();
            let Some(mut renderer) = renderer(width, height) else {
                return;
            };
            let gpu = started.elapsed();
            let request = panel_request(width, height, loop_frames);
            for pass in 0..4 {
                let started = std::time::Instant::now();
                let images = render_thumbs(&project, &request, &mut renderer, &|| false)
                    .unwrap()
                    .unwrap();
                let bytes: usize = images.iter().flatten().map(String::len).sum();
                println!(
                    "{width} × {height}, boucles de {loop_frames}, passage {pass} : {:.1} ms ({} vignettes, {} Ko en base64 ; GPU créé en {:.1} ms)",
                    started.elapsed().as_secs_f64() * 1000.0,
                    images.len(),
                    bytes / 1024,
                    gpu.as_secs_f64() * 1000.0,
                );
            }
        }
    }

    #[test]
    fn a_newer_request_stops_the_sheet_being_rendered() {
        let project = title_project();
        let Some(mut renderer) = renderer(64, 36) else {
            return;
        };
        let request = EffectThumbsRequest {
            width: 64,
            height: 36,
            variants: vec![ThumbVariant {
                commands: vec![],
                times: vec![Flicks::ZERO],
            }],
        };
        let result = render_thumbs(&project, &request, &mut renderer, &|| true).unwrap();
        assert!(result.is_none());
    }
}
