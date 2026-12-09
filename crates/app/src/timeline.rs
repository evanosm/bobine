//! Ce que les threads de lecture ont besoin de savoir du projet : la séquence active et,
//! pour chaque média, son chemin et ses infos. Copié à chaque modification du projet et
//! partagé en lecture seule (`Arc`) entre le rendu, le pool de décodeurs et le mixeur.

use crate::media_tasks::ProxySource;
use editor_core::ids::{ClipId, LinkId, MediaId, SequenceId, TrackId};
use editor_core::model::{
    Clip, ClipProps, ClipSource, MediaInfo, MediaKind, Project, Sequence, Track, TrackKind,
};
use editor_core::{Flicks, Rational};
use imbl::Vector;
use std::collections::HashMap;
use std::path::PathBuf;

#[derive(Debug, Clone)]
pub struct MediaSource {
    pub path: PathBuf,
    pub info: MediaInfo,
    /// Proxy prêt pour ce média (lu à la place de l'original si les proxys sont activés).
    pub proxy: Option<ProxySource>,
    /// Image vectorielle (SVG, 0.6-D) : dessinée par `graphics_layers`, jamais décodée.
    pub vector: bool,
    /// Composition HyperFrames (0.9) : rendue par HyperFrames (lot 2c), jamais décodée par FFmpeg.
    pub composition: bool,
}

#[derive(Debug, Clone)]
pub struct Timeline {
    pub sequence: Sequence,
    /// Seulement les médias analysés (probe terminé) : les autres ne sont pas lisibles.
    pub media: HashMap<MediaId, MediaSource>,
    /// Polices importées dans le projet (V3), pour les clips texte.
    pub fonts: Vec<PathBuf>,
}

impl Timeline {
    pub fn from_project(
        project: &Project,
        proxies: &HashMap<MediaId, ProxySource>,
    ) -> Option<Timeline> {
        let sequence = project.active()?.clone();
        let media = project
            .media
            .iter()
            .filter_map(|asset| {
                let info = asset.info.clone()?;
                let path = PathBuf::from(&asset.path);
                Some((
                    asset.id.clone(),
                    MediaSource {
                        path,
                        info,
                        proxy: proxies.get(&asset.id).cloned(),
                        vector: asset.vector.is_some(),
                        composition: asset.composition.is_some(),
                    },
                ))
            })
            .collect();
        let fonts = project.fonts.iter().map(PathBuf::from).collect();
        Some(Timeline {
            sequence,
            media,
            fonts,
        })
    }

    /// Moniteur source (V1, layout Dérush) : une séquence TEMPORAIRE qui montre un seul média
    /// en entier, à sa taille et à sa cadence. Elle n'entre jamais dans le projet : le viewer
    /// (surface wgpu unique) la lit à la place de la séquence active.
    pub fn for_source(
        project: &Project,
        media: &MediaId,
        proxies: &HashMap<MediaId, ProxySource>,
    ) -> Option<Timeline> {
        let asset = project.asset(media)?;
        let info = asset.info.clone()?;
        let duration = match info.kind {
            MediaKind::Image => project.settings.still_image_duration,
            _ => info.duration,
        };
        if duration <= Flicks::ZERO {
            return None;
        }
        let id = SequenceId::new(format!("source:{media}"));
        let fps = match info.kind {
            MediaKind::Video if info.fps.num > 0 && info.fps.den > 0 => info.fps,
            _ => project.settings.fps,
        };
        let link = Some(LinkId::new(format!("{id}.link")));
        let clip = |suffix: &str, stream: u32| Clip {
            id: ClipId::new(format!("{id}.{suffix}")),
            source: ClipSource::Media { id: media.clone() },
            link: link.clone(),
            timeline_start: Flicks::ZERO,
            source_in: Flicks::ZERO,
            duration,
            enabled: true,
            audio_stream: stream,
            props: ClipProps::default(),
        };
        let track = |suffix: &str, kind, clips: Vec<Clip>| Track {
            id: TrackId::new(format!("{id}.{suffix}")),
            kind,
            name: suffix.to_uppercase(),
            muted: false,
            solo: false,
            locked: true,
            volume_db: 0.0,
            pan: 0.0,
            role: Default::default(),
            ducking: Default::default(),
            clips: Vector::from(clips),
            transitions: Vec::new(),
            effects: Vec::new(),
        };
        let mut tracks = Vec::new();
        if info.has_video() {
            tracks.push(track("v1", TrackKind::Video, vec![clip("v", 0)]));
        }
        let streams = if info.kind == MediaKind::Image {
            0
        } else {
            info.audio_streams
        };
        for n in 0..streams {
            let name = format!("a{}", n + 1);
            tracks.push(track(&name, TrackKind::Audio, vec![clip(&name, n)]));
        }
        let (width, height) = if info.has_video() {
            (info.width.max(1), info.height.max(1))
        } else {
            (project.settings.width, project.settings.height)
        };
        let sequence = Sequence {
            id,
            name: asset.path.clone(),
            width,
            height,
            fps: Rational::new(fps.num, fps.den).unwrap_or(project.settings.fps),
            sample_rate: project.settings.sample_rate,
            auto_settings: false,
            tracks: Vector::from(tracks),
            markers: Vec::new(),
            micro_fades: true,
        };
        let mut timeline = Timeline::from_project(project, proxies)?;
        timeline.sequence = sequence;
        Some(timeline)
    }

    pub fn source(&self, media: &MediaId) -> Option<&MediaSource> {
        self.media.get(media)
    }

    pub fn is_still(&self, media: &MediaId) -> bool {
        self.source(media)
            .is_some_and(|s| s.info.kind == MediaKind::Image)
    }
}
