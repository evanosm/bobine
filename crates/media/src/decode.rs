//! Décodage vidéo vers des frames NV12 (8 bits) ou P010 (10 bits) en mémoire CPU, avec
//! seek exact. Chaque frame porte ses métadonnées de couleur et la rotation d'affichage :
//! le rendu s'en sert pour la matrice, le tone mapping HDR et les vidéos verticales.

use crate::color::ColorInfo;
use crate::probe::to_rational;
use crate::{MediaError, ffi};
use editor_core::{Flicks, Rational};
use ffmpeg_next as ff;
use std::path::Path;

#[derive(Debug, Clone, Copy)]
pub struct DecoderOptions {
    /// Tenter le décodage matériel (défaut). Repli logiciel automatique s'il échoue.
    pub hardware: bool,
    /// Garder les sources 10 bits en P010 (si le GPU sait afficher des textures 16 bits).
    /// Sinon, conversion en NV12 8 bits.
    pub keep_10bit: bool,
}

impl Default for DecoderOptions {
    fn default() -> Self {
        DecoderOptions {
            hardware: true,
            keep_10bit: false,
        }
    }
}

/// Organisation des plans d'une frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PixelLayout {
    /// 8 bits : 1 octet par échantillon.
    Nv12,
    /// 10 bits dans des mots de 16 bits (petit-boutiste) : 2 octets par échantillon.
    P010,
}

impl PixelLayout {
    pub fn bytes_per_sample(self) -> u32 {
        match self {
            PixelLayout::Nv12 => 1,
            PixelLayout::P010 => 2,
        }
    }
}

/// Image restée sur le GPU (zéro-copie, 0.3). Une seule variante aujourd'hui (macOS) ; une
/// texture D3D11 de Windows viendra s'y ajouter. Sur les autres systèmes, l'enum est vide :
/// `VideoFrame.surface` vaut toujours `None`.
#[derive(Debug, Clone)]
pub enum GpuSurface {
    /// `CVPixelBuffer` de VideoToolbox, 4:2:0 biplanaire (même organisation que NV12 / P010).
    #[cfg(target_os = "macos")]
    VideoToolbox(std::sync::Arc<crate::macos_surface::MacSurface>),
}

/// Images GPU vivantes dans tout le processus (test de non-fuite, statistiques du lecteur).
pub fn live_gpu_frames() -> usize {
    #[cfg(target_os = "macos")]
    return crate::macos_surface::live_surfaces();
    #[cfg(not(target_os = "macos"))]
    0
}

/// Une image décodée : un plan Y (luminance) puis un plan UV entrelacé (chrominance, un
/// couple U,V pour chaque bloc de 2×2 pixels). Les lignes sont compactes (pas de padding) :
/// `y.len() == width * height * octets par échantillon`.
///
/// Exception (zéro-copie, 0.3) : si `surface` est présent, l'image est restée sur le GPU et
/// `y`, `uv` sont VIDES. Seul un décodeur réglé par `set_gpu_frames(true)` en produit ; un
/// traitement CPU passe par `into_cpu`.
#[derive(Debug, Clone)]
pub struct VideoFrame {
    pub pts: Flicks,
    pub width: u32,
    pub height: u32,
    pub layout: PixelLayout,
    pub y: Vec<u8>,
    pub uv: Vec<u8>,
    pub color: ColorInfo,
    /// Rotation horaire à appliquer à l'affichage (0, 90, 180, 270) : vidéos de téléphone.
    pub rotation_degrees: i32,
    /// Image restée sur le GPU (voir plus haut), sinon `None`.
    pub surface: Option<GpuSurface>,
}

impl VideoFrame {
    /// Largeur en octets d'une ligne du plan UV (= largeur arrondie au pair).
    pub fn uv_row_bytes(&self) -> u32 {
        self.width.div_ceil(2) * 2
    }
    pub fn uv_rows(&self) -> u32 {
        self.height.div_ceil(2)
    }

    /// Mémoire occupée par l'image, qu'elle soit sur le CPU ou sur le GPU (cache de frames).
    pub fn byte_size(&self) -> usize {
        // Image GPU : taille réelle des plans (un tampon 4:2:2 a deux fois la chrominance).
        #[cfg(target_os = "macos")]
        if let Some(GpuSurface::VideoToolbox(mac)) = &self.surface {
            return mac.byte_size(self.layout);
        }
        if self.surface.is_none() {
            return self.y.len() + self.uv.len();
        }
        let bytes = self.layout.bytes_per_sample() as usize;
        let luma = self.width as usize * self.height as usize;
        let chroma = self.uv_row_bytes() as usize * self.uv_rows() as usize;
        (luma + chroma) * bytes
    }

    /// La même image en mémoire CPU (plans compacts) : sans effet pour une image déjà sur le
    /// CPU, copie des plans pour une image GPU (repli du rendu, traitements CPU).
    pub fn into_cpu(self) -> Result<VideoFrame, MediaError> {
        #[cfg(target_os = "macos")]
        if let Some(GpuSurface::VideoToolbox(mac)) = &self.surface {
            let (y, uv) = mac
                .copy_planes(self.layout, self.width, self.height)
                .ok_or_else(|| MediaError::decode("CVPixelBuffer illisible"))?;
            return Ok(VideoFrame {
                y,
                uv,
                surface: None,
                ..self
            });
        }
        Ok(self)
    }
}

pub struct VideoDecoder {
    input: ff::format::context::Input,
    /// Le fichier, pour rouvrir en logiciel si le décodeur matériel échoue en route.
    path: std::path::PathBuf,
    /// Point de départ du dernier seek (le repli logiciel y retourne avant toute image).
    seeked_to: Option<Flicks>,
    /// Après un repli : les images jusqu'à cet instant ont déjà été rendues, on les saute.
    skip_until: Option<Flicks>,
    stream_index: usize,
    time_base: Rational,
    frame_duration: Flicks,
    decoder: ff::decoder::Video,
    hw_accel: Option<&'static str>,
    keep_10bit: bool,
    rotation_degrees: i32,
    /// Convertisseur vers NV12/P010, créé à la demande quand la source n'y est pas déjà.
    scaler: Option<ff::software::scaling::Context>,
    last_pts: Option<Flicks>,
    eof_sent: bool,
    /// Image décodée APRÈS celle rendue par un seek : la prochaine `next_frame` la rend (sans
    /// elle, la lecture qui suit un seek sautait une image).
    pending: Option<ff::frame::Video>,
    /// La dernière image décodée sortait du GPU (le codec a vraiment un décodeur matériel :
    /// `hw_accel` dit seulement qu'un périphérique est attaché, même pour un MJPEG).
    on_gpu: bool,
    /// Zéro du média (`audio::media_origin`) : un .MTS commence à l'heure du caméscope.
    origin: Flicks,
    /// Zéro-copie (0.3) : rendre les images VideoToolbox sans les copier sur le CPU.
    gpu_frames: bool,
}

impl VideoDecoder {
    pub fn open(path: &Path, options: DecoderOptions) -> Result<VideoDecoder, MediaError> {
        crate::init()?;
        if options.hardware {
            match Self::open_with(path, true, options.keep_10bit) {
                Ok(decoder) => return Ok(decoder),
                Err(e) => tracing::warn!(error = %e, "échec du décodeur matériel, repli logiciel"),
            }
        }
        Self::open_with(path, false, options.keep_10bit)
    }

    fn open_with(
        path: &Path,
        hardware: bool,
        keep_10bit: bool,
    ) -> Result<VideoDecoder, MediaError> {
        let input = crate::input::open_input(path)?;
        let stream = input
            .streams()
            .best(ff::media::Type::Video)
            .ok_or_else(|| MediaError::NoVideoStream {
                path: path.to_owned(),
            })?;
        let stream_index = stream.index();
        let time_base =
            to_rational(stream.time_base()).unwrap_or(Rational::new_unchecked(1, 90_000));
        let fps = to_rational(stream.avg_frame_rate()).unwrap_or(Rational::new_unchecked(30, 1));
        let rotation_degrees = ffi::stream_rotation_degrees(&stream);
        // VideoToolbox refuse le H.264 entrelacé (AVCHD) et FFmpeg repasse alors en logiciel
        // sur UN seul thread : on choisit d'emblée le logiciel multi-thread.
        if hardware && cfg!(target_os = "macos") && ffi::stream_is_interlaced(&stream) {
            return Err(MediaError::decode("interlaced source, software decoding"));
        }
        let origin = crate::audio::media_origin(&input);

        let mut context = ff::codec::context::Context::from_parameters(stream.parameters())
            .map_err(MediaError::decode)?;
        let hw_accel = if hardware {
            let name = ffi::attach_hw_device(&mut context);
            if name.is_none() {
                return Err(MediaError::decode("no hardware device"));
            }
            name
        } else {
            // Décodage logiciel : un thread par cœur, par frames.
            context.set_threading(ff::threading::Config {
                kind: ff::threading::Type::Frame,
                count: 0,
            });
            None
        };
        let codec = context.id();
        let decoder = context
            .decoder()
            .video()
            .map_err(|_| MediaError::UnsupportedCodec {
                path: path.to_owned(),
                codec: format!("{codec:?}"),
            })?;

        Ok(VideoDecoder {
            input,
            path: path.to_owned(),
            seeked_to: None,
            skip_until: None,
            stream_index,
            time_base,
            frame_duration: Flicks::from_frame(1, fps),
            decoder,
            hw_accel,
            keep_10bit,
            rotation_degrees,
            scaler: None,
            last_pts: None,
            eof_sent: false,
            pending: None,
            on_gpu: false,
            origin,
            gpu_frames: false,
        })
    }

    /// Zéro-copie (0.3, macOS) : les images décodées par VideoToolbox restent sur le GPU
    /// (`VideoFrame.surface`, plans CPU vides) quand le rendu sait les lire telles quelles
    /// (4:2:0 8 ou 10 bits, sans désentrelacement). Les autres passent par le chemin CPU. Sans
    /// effet en décodage logiciel et hors macOS. Seul le lecteur l'active : le suivi, les
    /// vignettes, les proxys et l'export lisent les plans CPU.
    pub fn set_gpu_frames(&mut self, enabled: bool) {
        self.gpu_frames = enabled;
    }

    /// La dernière image est-elle sortie du décodeur matériel ?
    pub fn decoded_on_gpu(&self) -> bool {
        self.on_gpu
    }

    /// Nom de l'accélération matérielle utilisée, `None` en décodage logiciel.
    pub fn hw_accel(&self) -> Option<&'static str> {
        self.hw_accel
    }

    pub fn width(&self) -> u32 {
        self.decoder.width()
    }

    pub fn height(&self) -> u32 {
        self.decoder.height()
    }

    /// Frame suivante dans l'ordre d'affichage, ou `None` à la fin du fichier.
    pub fn next_frame(&mut self) -> Result<Option<VideoFrame>, MediaError> {
        let _span = tracing::trace_span!("decode.frame", hw = self.hw_accel.is_some()).entered();
        match self.next_decoded()? {
            Some(decoded) => self.convert(&decoded).map(Some),
            None => Ok(None),
        }
    }

    /// Première frame suivante dont l'instant est à `from` ou après, ou `None` à la fin du
    /// fichier. Les frames d'avant sont décodées (il le faut) mais jamais copiées du GPU ni
    /// converties : une analyse à quelques images par seconde ne paie que ce qu'elle lit.
    pub fn next_frame_from(&mut self, from: Flicks) -> Result<Option<VideoFrame>, MediaError> {
        while let Some(decoded) = self.next_decoded()? {
            // Sans instant, seule `convert` sait l'extrapoler : la frame est rendue.
            let timed = decoded.timestamp().or(decoded.pts()).is_some();
            if !timed || self.pts_of(&decoded) >= from {
                return self.convert(&decoded).map(Some);
            }
        }
        Ok(None)
    }

    /// Va à la frame affichée à l'instant `time` (temps du média) et la renvoie.
    /// FFmpeg saute à la keyframe précédente ; on décode ensuite SANS convertir jusqu'à la
    /// frame visée : seule celle-ci passe par la copie GPU → CPU et la conversion NV12.
    pub fn seek(&mut self, time: Flicks) -> Result<Option<VideoFrame>, MediaError> {
        self.seek_unless(time, || false)
    }

    /// Comme `seek`, mais abandonne (renvoie `None`) dès que `cancelled()` devient vrai :
    /// pendant un scrubbing, un seek déjà dépassé par un plus récent ne doit pas finir de
    /// décoder jusqu'à sa cible (jusqu'à ~1 s en 4K quand les keyframes sont espacées).
    pub fn seek_unless(
        &mut self,
        time: Flicks,
        cancelled: impl Fn() -> bool,
    ) -> Result<Option<VideoFrame>, MediaError> {
        // Un MPEG-TS n'a pas d'index : FFmpeg cherche par dichotomie dans les octets et peut
        // tomber APRÈS `time`. On recule alors le point de départ, de plus en plus.
        for back_seconds in [0, 1, 3, 10] {
            let start = (time - Flicks::from_seconds(back_seconds)).max(Flicks::ZERO);
            crate::audio::seek_input(&mut self.input, start + self.origin)?;
            self.seeked_to = Some(start);
            self.skip_until = None;
            self.decoder.flush();
            self.eof_sent = false;
            self.pending = None;
            self.last_pts = None;
            let mut previous: Option<ff::frame::Video> = None;
            loop {
                if cancelled() {
                    return Ok(None);
                }
                let Some(decoded) = self.next_decoded()? else {
                    // Fin du fichier avant `time` : on montre la dernière frame décodée.
                    return match previous {
                        Some(last) => self.convert(&last).map(Some),
                        None => Ok(None),
                    };
                };
                if self.pts_of(&decoded) > time {
                    if previous.is_none() && start > Flicks::ZERO && back_seconds < 10 {
                        break; // tombé trop loin : on recule davantage
                    }
                    // La frame visée est celle d'avant (affichée jusqu'à celle-ci).
                    let chosen = match previous {
                        Some(previous) => {
                            // Celle-ci sera la suivante : la lecture continue sans trou.
                            self.pending = Some(decoded);
                            previous
                        }
                        None => decoded,
                    };
                    return self.convert(&chosen).map(Some);
                }
                previous = Some(decoded);
            }
        }
        Ok(None)
    }

    /// Comme `seek_unless`, mais quand `time` tombe un peu APRÈS la dernière frame décodée (au
    /// plus `max_ahead`), on décode vers l'avant sans seek. Suivre une tête de lecture qui avance
    /// par petits sauts (scrubbing vers l'avant) ne repart plus à chaque fois
    /// de la keyframe : avant, chaque saut redécodait jusqu'à une seconde de 4K et se faisait
    /// dépasser par le suivant, l'aperçu restait figé.
    pub fn seek_forward_unless(
        &mut self,
        time: Flicks,
        max_ahead: Flicks,
        cancelled: impl Fn() -> bool,
    ) -> Result<Option<VideoFrame>, MediaError> {
        let near = matches!(self.last_pts, Some(last) if time > last && time - last <= max_ahead);
        if !near {
            return self.seek_unless(time, cancelled);
        }
        let mut previous: Option<ff::frame::Video> = None;
        loop {
            if cancelled() {
                return Ok(None);
            }
            let Some(decoded) = self.next_decoded()? else {
                return match previous {
                    Some(last) => self.convert(&last).map(Some),
                    None => self.seek_unless(time, cancelled),
                };
            };
            let pts = self.pts_of(&decoded);
            if pts > time {
                let Some(previous) = previous else {
                    // La cible est encore dans la frame déjà rendue, qu'on n'a plus : vrai seek.
                    return self.seek_unless(time, cancelled);
                };
                self.pending = Some(decoded);
                return self.convert(&previous).map(Some);
            }
            // Même une frame sautée fait avancer la position : un appel suivant repart d'ici.
            self.last_pts = Some(pts);
            previous = Some(decoded);
        }
    }

    /// Frame suivante telle que sortie du décodeur (éventuellement sur le GPU), sans conversion.
    /// Le décodeur matériel qui échoue EN ROUTE (VideoToolbox sur du H.264 1080p50 de caméra
    /// Sony, 2026-12-01 : « Unknown error », alors qu'il s'ouvrait) est remplacé par le
    /// logiciel, repris au même endroit.
    fn next_decoded(&mut self) -> Result<Option<ff::frame::Video>, MediaError> {
        match self.next_decoded_once() {
            Err(e) if self.hw_accel.is_some() => {
                tracing::warn!(error = %e, "décodeur matériel en échec en route, repli logiciel");
                self.fall_back_to_software()?;
                self.next_decoded_once()
            }
            other => other,
        }
    }

    /// Rouvre le fichier en décodage logiciel et se replace : après la dernière image rendue,
    /// sinon au point du dernier seek, sinon au début.
    fn fall_back_to_software(&mut self) -> Result<(), MediaError> {
        let mut soft = Self::open_with(&self.path, false, self.keep_10bit)?;
        let resume = self.last_pts.or(self.seeked_to);
        if let Some(at) = resume {
            crate::audio::seek_input(&mut soft.input, at + soft.origin)?;
        }
        soft.seeked_to = self.seeked_to;
        soft.last_pts = self.last_pts;
        soft.skip_until = self.last_pts;
        *self = soft;
        Ok(())
    }

    fn next_decoded_once(&mut self) -> Result<Option<ff::frame::Video>, MediaError> {
        if let Some(pending) = self.pending.take() {
            return Ok(Some(pending));
        }
        let mut decoded = ff::frame::Video::empty();
        loop {
            match self.decoder.receive_frame(&mut decoded) {
                Ok(()) => {
                    // Après un repli : images déjà rendues par le décodeur matériel.
                    if let Some(limit) = self.skip_until {
                        if self.pts_of(&decoded) <= limit {
                            continue;
                        }
                        self.skip_until = None;
                    }
                    return Ok(Some(decoded));
                }
                Err(ff::Error::Eof) => return Ok(None),
                // EAGAIN : le décodeur attend un paquet de plus.
                Err(ff::Error::Other { errno }) if errno == ff::util::error::EAGAIN => {}
                Err(e) => return Err(MediaError::decode(e)),
            }
            if self.eof_sent {
                return Ok(None);
            }
            self.feed_packet()?;
        }
    }

    fn pts_of(&self, decoded: &ff::frame::Video) -> Flicks {
        decoded
            .timestamp()
            .or(decoded.pts())
            .map_or(Flicks::ZERO, |ticks| {
                Flicks::from_time_base(ticks, self.time_base) - self.origin
            })
    }

    /// Lit le prochain paquet du flux vidéo et l'envoie au décodeur.
    fn feed_packet(&mut self) -> Result<(), MediaError> {
        loop {
            // Un paquet NEUF à chaque lecture : `read` (av_read_frame) ne libère pas l'ancien
            // contenu, qui fuirait pour chaque paquet d'un autre flux ignoré (audio…).
            let mut packet = ff::Packet::empty();
            match packet.read(&mut self.input) {
                Ok(()) if packet.stream() == self.stream_index => {
                    return self
                        .decoder
                        .send_packet(&packet)
                        .map_err(MediaError::decode);
                }
                Ok(()) => continue, // paquet d'un autre flux (audio…)
                Err(ff::Error::Eof) => {
                    self.eof_sent = true;
                    return self.decoder.send_eof().map_err(MediaError::decode);
                }
                Err(e) => return Err(MediaError::decode(e)),
            }
        }
    }

    /// Désentrelace une image par `estdif`, qui la reconstruit à partir de ses seules lignes.
    /// Le filtre attend l'image suivante avant de rendre la courante : on ferme le flux juste
    /// après l'image (graphe à usage unique), ce qui la rend tout de suite, même après un seek.
    fn deinterlace(&mut self, source: &ff::frame::Video) -> Result<ff::frame::Video, MediaError> {
        let mut graph = deinterlace_graph(source.format(), source.width(), source.height())?;
        let missing = || MediaError::decode("deinterlace graph");
        let mut input = graph.get("in").ok_or_else(missing)?;
        input.source().add(source).map_err(MediaError::decode)?;
        input.source().flush().map_err(MediaError::decode)?;
        let mut out = ff::frame::Video::empty();
        graph
            .get("out")
            .ok_or_else(missing)?
            .sink()
            .frame(&mut out)
            .map_err(MediaError::decode)?;
        out.set_pts(source.pts());
        Ok(out)
    }

    /// Convertit une frame décodée en frame CPU NV12 ou P010, avec ses métadonnées.
    fn convert(&mut self, decoded: &ff::frame::Video) -> Result<VideoFrame, MediaError> {
        // Copie GPU → CPU, désentrelacement, conversion NV12/P010 et copie compacte.
        let _span = tracing::trace_span!("decode.convert").entered();
        let pts = match decoded.timestamp().or(decoded.pts()) {
            Some(ticks) => Flicks::from_time_base(ticks, self.time_base) - self.origin,
            // Pas de timestamp : on extrapole depuis la frame précédente.
            None => self
                .last_pts
                .map_or(Flicks::ZERO, |p| p + self.frame_duration),
        };
        self.last_pts = Some(pts);
        let mut color = ColorInfo::from_ffmpeg(
            decoded.color_space(),
            decoded.color_transfer_characteristic(),
            decoded.color_range(),
            decoded.height(),
        );

        if self.gpu_frames
            && let Some(frame) = self.gpu_frame(decoded)
        {
            return Ok(VideoFrame {
                pts,
                color,
                ..frame
            });
        }

        // Frame sur le GPU : copie vers le CPU (coût mesuré dans bench/RESULTS.md).
        let cpu_frame;
        self.on_gpu = ffi::is_hw_frame(decoded);
        let source = if self.on_gpu {
            cpu_frame = ffi::transfer_to_cpu(decoded).map_err(MediaError::decode)?;
            &cpu_frame
        } else {
            decoded
        };
        // Vidéo entrelacée (caméscope 1080i, DV, TNT) : sans ça, des peignes à chaque mouvement.
        let deinterlaced;
        let source = if source.is_interlaced() {
            match self.deinterlace(source) {
                Ok(frame) => {
                    deinterlaced = frame;
                    &deinterlaced
                }
                Err(e) => {
                    tracing::warn!(error = %e, "désentrelacement impossible, image brute");
                    source
                }
            }
        } else {
            source
        };

        let (width, height) = (source.width(), source.height());
        // Un format YUVJ (MJPEG : proxys sous Windows et Linux, webcams) est en plage complète,
        // et swscale le RAMÈNE en plage limitée en écrivant NV12 / P010 : l'image convertie est
        // donc limitée. Sans ça, le rendu l'étirait une seconde fois (image délavée, écart
        // moyen de 7/255 du proxy MJPEG au reference_render).
        if is_full_range_format(source.format()) {
            color.full_range = false;
        }
        let (wanted, layout) = if self.keep_10bit && is_high_bit_depth(source.format()) {
            (ff::format::Pixel::P010LE, PixelLayout::P010)
        } else {
            (ff::format::Pixel::NV12, PixelLayout::Nv12)
        };
        let frame = if source.format() == wanted {
            pack(source, layout)
        } else {
            // Autre format (yuv420p, yuv420p10le, 4:2:2…) : conversion par swscale.
            let needs_new_scaler = match &self.scaler {
                Some(s) => {
                    s.input().format != source.format()
                        || s.input().width != width
                        || s.input().height != height
                        || s.output().format != wanted
                }
                None => true,
            };
            if needs_new_scaler {
                self.scaler = Some(
                    ff::software::scaling::Context::get(
                        source.format(),
                        width,
                        height,
                        wanted,
                        width,
                        height,
                        ff::software::scaling::Flags::BILINEAR,
                    )
                    .map_err(MediaError::decode)?,
                );
            }
            let mut converted = ff::frame::Video::empty();
            if let Some(scaler) = self.scaler.as_mut() {
                scaler
                    .run(source, &mut converted)
                    .map_err(MediaError::decode)?;
            }
            pack(&converted, layout)
        };
        // `..frame` : les champs non cités sont repris de `frame`.
        Ok(VideoFrame {
            pts,
            color,
            rotation_degrees: self.rotation_degrees,
            ..frame
        })
    }

    /// Image VideoToolbox gardée sur le GPU, si le rendu sait la lire telle quelle (pts et
    /// couleur remplis par l'appelant). `None` : chemin CPU.
    #[cfg(target_os = "macos")]
    fn gpu_frame(&self, decoded: &ff::frame::Video) -> Option<VideoFrame> {
        let buffer = ffi::videotoolbox_buffer(decoded)?;
        if decoded.is_interlaced() {
            return None; // le désentrelacement se fait sur le CPU
        }
        let surface = crate::macos_surface::MacSurface::retain(buffer);
        let layout = surface.layout()?;
        // 10 bits sans textures 16 bits côté rendu : la conversion en 8 bits se fait sur le CPU.
        if layout == PixelLayout::P010 && !self.keep_10bit {
            return None;
        }
        // Tampon plus grand que l'image (lignes de remplissage) : le shader l'étirerait.
        let (width, height) = (decoded.width(), decoded.height());
        if surface.size() != (width, height) {
            return None;
        }
        Some(VideoFrame {
            pts: Flicks::ZERO,
            width,
            height,
            layout,
            y: Vec::new(),
            uv: Vec::new(),
            color: ColorInfo::default(),
            rotation_degrees: self.rotation_degrees,
            surface: Some(GpuSurface::VideoToolbox(std::sync::Arc::new(surface))),
        })
    }

    #[cfg(not(target_os = "macos"))]
    fn gpu_frame(&self, _decoded: &ff::frame::Video) -> Option<VideoFrame> {
        None
    }
}

/// Source en 10 bits ou plus (HEVC 10 bits, ProRes…) ?
/// Formats « J » de FFmpeg : plage complète implicite, jamais rendus tels quels (pas NV12 / P010).
fn is_full_range_format(format: ff::format::Pixel) -> bool {
    use ff::format::Pixel;
    matches!(
        format,
        Pixel::YUVJ420P | Pixel::YUVJ422P | Pixel::YUVJ444P | Pixel::YUVJ440P | Pixel::YUVJ411P
    )
}

fn is_high_bit_depth(format: ff::format::Pixel) -> bool {
    let name = format!("{format:?}");
    ["P10", "P12", "P16", "P010", "P016", "P210", "P410"]
        .iter()
        .any(|marker| name.contains(marker))
}

/// Copie les plans d'une frame NV12 ou P010 FFmpeg (lignes avec padding) dans des buffers
/// compacts. Le timestamp, la couleur et la rotation sont remplis par l'appelant.
fn pack(frame: &ff::frame::Video, layout: PixelLayout) -> VideoFrame {
    let (width, height) = (frame.width(), frame.height());
    let bytes = layout.bytes_per_sample() as usize;
    let uv_row_bytes = width.div_ceil(2) as usize * 2 * bytes;
    let uv_rows = height.div_ceil(2) as usize;
    VideoFrame {
        pts: Flicks::ZERO,
        width,
        height,
        layout,
        y: copy_plane(
            frame.data(0),
            frame.stride(0),
            width as usize * bytes,
            height as usize,
        ),
        uv: copy_plane(frame.data(1), frame.stride(1), uv_row_bytes, uv_rows),
        color: ColorInfo::default(),
        rotation_degrees: 0,
        surface: None,
    }
}

fn copy_plane(data: &[u8], stride: usize, row_bytes: usize, rows: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(row_bytes * rows);
    // `chunks(stride)` découpe le buffer en lignes ; on ne garde que les pixels utiles.
    for line in data.chunks(stride).take(rows) {
        out.extend_from_slice(&line[..row_bytes]);
    }
    out
}

/// Graphe `buffer → estdif → buffersink` pour des images de ce format et de cette taille.
fn deinterlace_graph(
    format: ff::format::Pixel,
    width: u32,
    height: u32,
) -> Result<ff::filter::Graph, MediaError> {
    let missing = |name: &str| MediaError::decode(format!("filtre {name} absent"));
    let buffer = ff::filter::find("buffer").ok_or_else(|| missing("buffer"))?;
    let sink = ff::filter::find("buffersink").ok_or_else(|| missing("buffersink"))?;
    // L'entier attendu par `pix_fmt` est la valeur de l'enum C AVPixelFormat.
    let pix_fmt = ff::ffi::AVPixelFormat::from(format) as i32;
    let args =
        format!("video_size={width}x{height}:pix_fmt={pix_fmt}:time_base=1/90000:pixel_aspect=1/1");
    let mut graph = ff::filter::Graph::new();
    graph
        .add(&buffer, "in", &args)
        .map_err(MediaError::decode)?;
    graph.add(&sink, "out", "").map_err(MediaError::decode)?;
    graph
        .output("in", 0)
        .and_then(|p| p.input("out", 0))
        // `deint=interlaced` : une image marquée progressive traverse sans changement.
        .and_then(|p| p.parse("estdif=mode=frame:parity=auto:deint=interlaced"))
        .map_err(MediaError::decode)?;
    graph.validate().map_err(MediaError::decode)?;
    Ok(graph)
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ten_bit_pixel_formats_are_recognized() {
        assert!(is_high_bit_depth(ff::format::Pixel::YUV420P10LE));
        assert!(is_high_bit_depth(ff::format::Pixel::P010LE));
        assert!(!is_high_bit_depth(ff::format::Pixel::YUV420P));
        assert!(!is_high_bit_depth(ff::format::Pixel::NV12));
    }

    #[test]
    fn copy_plane_drops_row_padding() {
        // 2 lignes de 3 octets utiles, stride de 4.
        let data = [1, 2, 3, 0, 4, 5, 6, 0];
        assert_eq!(copy_plane(&data, 4, 3, 2), vec![1, 2, 3, 4, 5, 6]);
    }

    #[test]
    fn uv_plane_of_odd_sized_frame_rounds_up() {
        let frame = VideoFrame {
            pts: Flicks::ZERO,
            width: 5,
            height: 3,
            layout: PixelLayout::Nv12,
            y: vec![],
            uv: vec![],
            color: ColorInfo::default(),
            rotation_degrees: 0,
            surface: None,
        };
        assert_eq!(frame.uv_row_bytes(), 6);
        assert_eq!(frame.uv_rows(), 2);
    }
}
