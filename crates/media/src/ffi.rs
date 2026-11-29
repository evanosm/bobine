//! Appels bas niveau à FFmpeg que `ffmpeg-next` n'expose pas : accélération matérielle
//! et lecture de la matrice de rotation.
//!
//! C'est le SEUL module de la crate où `unsafe` est autorisé. Chaque bloc `unsafe`
//! indique l'invariant qui le rend correct.
#![allow(unsafe_code)]

use ffmpeg_next as ff;
use ffmpeg_next::ffi as sys;
use std::ptr;

/// Type de décodeur matériel tenté sur cette plateforme.
#[cfg(target_os = "windows")]
const HW_DEVICE: (sys::AVHWDeviceType, &str) =
    (sys::AVHWDeviceType::AV_HWDEVICE_TYPE_D3D11VA, "d3d11va");
#[cfg(target_os = "macos")]
const HW_DEVICE: (sys::AVHWDeviceType, &str) = (
    sys::AVHWDeviceType::AV_HWDEVICE_TYPE_VIDEOTOOLBOX,
    "videotoolbox",
);
#[cfg(target_os = "linux")]
const HW_DEVICE: (sys::AVHWDeviceType, &str) =
    (sys::AVHWDeviceType::AV_HWDEVICE_TYPE_VAAPI, "vaapi");

/// Crée un périphérique de décodage matériel et l'attache au contexte du décodeur,
/// AVANT son ouverture. Renvoie le nom de l'accélération, ou `None` si indisponible
/// (le décodeur restera alors en logiciel).
pub fn attach_hw_device(context: &mut ff::codec::context::Context) -> Option<&'static str> {
    let (device_type, name) = HW_DEVICE;
    let mut device: *mut sys::AVBufferRef = ptr::null_mut();

    // SAFETY : `device` est un pointeur de sortie valide ; FFmpeg l'initialise si ret >= 0.
    // Les paramètres optionnels (nom du périphérique, options) sont nuls, ce qu'autorise l'API.
    let ret = unsafe {
        sys::av_hwdevice_ctx_create(&mut device, device_type, ptr::null(), ptr::null_mut(), 0)
    };
    if ret < 0 || device.is_null() {
        tracing::info!(name, error = %ff::Error::from(ret), "décodage matériel indisponible");
        return None;
    }

    // SAFETY : `context.as_mut_ptr()` pointe vers un AVCodecContext vivant et pas encore
    // ouvert. `av_buffer_ref` crée une nouvelle référence que le contexte possède
    // (libérée par avcodec_free_context) ; on libère ensuite la nôtre avec `av_buffer_unref`.
    unsafe {
        (*context.as_mut_ptr()).hw_device_ctx = sys::av_buffer_ref(device);
        sys::av_buffer_unref(&mut device);
    }
    Some(name)
}

/// La frame est-elle stockée sur le GPU (surface D3D11, VideoToolbox, VA-API) ?
pub fn is_hw_frame(frame: &ff::frame::Video) -> bool {
    // SAFETY : `frame.as_ptr()` pointe vers un AVFrame vivant pour la durée de l'emprunt.
    unsafe { !(*frame.as_ptr()).hw_frames_ctx.is_null() }
}

/// Image VideoToolbox (`AV_PIX_FMT_VIDEOTOOLBOX`) : son `CVPixelBufferRef`, rangé par FFmpeg dans
/// `data[3]`. Le pointeur n'est PAS retenu : il reste valide tant que `frame` vit, l'appelant
/// le retient (`MacSurface::retain`) avant de lâcher la frame.
#[cfg(target_os = "macos")]
pub fn videotoolbox_buffer(frame: &ff::frame::Video) -> Option<ptr::NonNull<std::ffi::c_void>> {
    // SAFETY : `frame.as_ptr()` pointe vers un AVFrame vivant pour la durée de l'emprunt. Pour
    // le format VIDEOTOOLBOX, FFmpeg documente `data[3]` comme le CVPixelBufferRef de l'image.
    unsafe {
        let raw = frame.as_ptr();
        if (*raw).format != sys::AVPixelFormat::AV_PIX_FMT_VIDEOTOOLBOX as i32 {
            return None;
        }
        ptr::NonNull::new((*raw).data[3].cast::<std::ffi::c_void>())
    }
}

/// Copie une frame GPU vers la mémoire CPU (en NV12 ou P010 selon la source).
/// Coût à mesurer pour le POC (knowledge/03) ; le zero-copy viendra plus tard.
pub fn transfer_to_cpu(frame: &ff::frame::Video) -> Result<ff::frame::Video, ff::Error> {
    let mut cpu = ff::frame::Video::empty();
    // SAFETY : les deux pointeurs désignent des AVFrame vivants et distincts. `cpu` est vide :
    // FFmpeg alloue ses buffers au format logiciel préféré du périphérique.
    let ret = unsafe { sys::av_hwframe_transfer_data(cpu.as_mut_ptr(), frame.as_ptr(), 0) };
    if ret < 0 {
        return Err(ff::Error::from(ret));
    }
    // SAFETY : mêmes pointeurs ; copie uniquement les métadonnées (pts, couleur…).
    let ret = unsafe { sys::av_frame_copy_props(cpu.as_mut_ptr(), frame.as_ptr()) };
    if ret < 0 {
        return Err(ff::Error::from(ret));
    }
    Ok(cpu)
}

/// Rotation d'affichage d'un flux, en degrés dans [0, 360), lue dans la « display matrix ».
pub fn stream_rotation_degrees(stream: &ff::format::stream::Stream) -> i32 {
    // SAFETY : `stream.as_ptr()` et son `codecpar` sont valides tant que le contexte
    // d'entrée vit (garanti par l'emprunt de `stream`). `av_packet_side_data_get` renvoie
    // un pointeur dans ce tableau ou nul. La display matrix fait 9 entiers de 32 bits,
    // d'où la vérification de taille avant lecture.
    unsafe {
        let params = (*stream.as_ptr()).codecpar;
        if params.is_null() {
            return 0;
        }
        let side_data = sys::av_packet_side_data_get(
            (*params).coded_side_data,
            (*params).nb_coded_side_data,
            sys::AVPacketSideDataType::AV_PKT_DATA_DISPLAYMATRIX,
        );
        if side_data.is_null() || (*side_data).size < 9 * 4 {
            return 0;
        }
        let angle = sys::av_display_rotation_get((*side_data).data as *const i32);
        if angle.is_nan() {
            return 0;
        }
        // FFmpeg renvoie un angle anti-horaire ; on stocke la rotation horaire à appliquer.
        ((-angle).round() as i32).rem_euclid(360)
    }
}

/// Règle la conversion RGB → YUV de swscale sur la matrice BT.709, de RGB plage complète
/// vers YUV plage limitée (16-235). Par défaut, swscale utiliserait la matrice BT.601.
pub fn scaler_rgb_to_bt709(scaler: &mut ff::software::scaling::Context) {
    // SAFETY : `as_mut_ptr` renvoie le SwsContext vivant du `scaler` (emprunté en écriture).
    // `sws_getCoefficients` renvoie un tableau statique de FFmpeg. Les autres paramètres sont
    // des valeurs (plages, luminosité 0, contraste et saturation neutres = 1 << 16).
    unsafe {
        let context = scaler.as_mut_ptr();
        let coefficients = sys::sws_getCoefficients(sys::SWS_CS_ITU709);
        sys::sws_setColorspaceDetails(
            context,
            coefficients,
            1,
            coefficients,
            0,
            0,
            1 << 16,
            1 << 16,
        );
    }
}

/// Règle la conversion YUV → YUV d'un `scaler` : matrice et plage de la source vers BT.709
/// (`to_full_range` : plage complète, pour un JPEG ; sinon limitée, pour la vidéo). Sans ce
/// réglage, swscale garde les nombres tels quels et une source BT.601 ou BT.2020 change de teinte.
pub fn scaler_yuv_to(
    scaler: &mut ff::software::scaling::Context,
    source: crate::color::ColorMatrix,
    source_full_range: bool,
    target_601: bool,
    to_full_range: bool,
) {
    use crate::color::ColorMatrix;
    let space = |m: ColorMatrix| match m {
        ColorMatrix::Bt601 => sys::SWS_CS_ITU601,
        ColorMatrix::Bt709 => sys::SWS_CS_ITU709,
        ColorMatrix::Bt2020 => sys::SWS_CS_BT2020,
    };
    let target = if target_601 {
        sys::SWS_CS_ITU601
    } else {
        sys::SWS_CS_ITU709
    };
    // SAFETY : comme `scaler_rgb_to_bt709` : SwsContext vivant emprunté en écriture, tableaux
    // statiques de FFmpeg, le reste des valeurs.
    unsafe {
        sys::sws_setColorspaceDetails(
            scaler.as_mut_ptr(),
            sys::sws_getCoefficients(space(source)),
            i32::from(source_full_range),
            sys::sws_getCoefficients(target),
            i32::from(to_full_range),
            0,
            1 << 16,
            1 << 16,
        );
    }
}

/// Seek sur un flux précis (image clé précédente de CE flux). `input.seek` de ffmpeg-next
/// utilise le flux par défaut (la vidéo) : pour l'audio d'un fichier dont les images clés
/// vidéo sont espacées, le décodage repartait de bien avant l'instant visé.
pub fn seek_stream(
    input: &mut ff::format::context::Input,
    stream_index: usize,
    timestamp: i64,
) -> Result<(), ff::Error> {
    // SAFETY : `as_mut_ptr` renvoie l'AVFormatContext vivant de `input` (emprunté en écriture
    // pendant l'appel). L'index de flux vient de ce même contexte.
    let ret = unsafe {
        sys::av_seek_frame(
            input.as_mut_ptr(),
            stream_index as i32,
            timestamp,
            sys::AVSEEK_FLAG_BACKWARD,
        )
    };
    if ret < 0 {
        Err(ff::Error::from(ret))
    } else {
        Ok(())
    }
}

/// Envoie une commande à un filtre d'un graphe (E1 : `tempo` d'`atempo`, vitesse changée en
/// cours de route le long d'une courbe). `ffmpeg-next` n'expose pas `avfilter_graph_send_command`.
pub fn graph_command(
    graph: &mut ff::filter::Graph,
    target: &str,
    command: &str,
    arg: &str,
) -> Result<(), ff::Error> {
    let to_c = |s: &str| std::ffi::CString::new(s).map_err(|_| ff::Error::InvalidData);
    let (target, command, arg) = (to_c(target)?, to_c(command)?, to_c(arg)?);
    // SAFETY : `graph.as_mut_ptr()` pointe vers un AVFilterGraph vivant et configuré (emprunt
    // exclusif de `graph`) ; les trois chaînes C vivent jusqu'à la fin de l'appel. Pas de
    // tampon de réponse (pointeur nul, taille 0), ce qu'autorise l'API.
    let ret = unsafe {
        sys::avfilter_graph_send_command(
            graph.as_mut_ptr(),
            target.as_ptr(),
            command.as_ptr(),
            arg.as_ptr(),
            ptr::null_mut(),
            0,
            0,
        )
    };
    if ret < 0 {
        return Err(ff::Error::from(ret));
    }
    Ok(())
}

/// Demande au décodeur audio de SIGNALER le préroll à sauter (`AV_FRAME_DATA_SKIP_SAMPLES`)
/// au lieu de l'appliquer. Il l'appliquait à la première trame produite, même quand un seek
/// avait mené au milieu du fichier : 21 ms de son disparaissaient (bug trouvé sous macOS).
/// `AudioDecoder` ne l'applique qu'au vrai début du flux.
pub fn export_skip_samples(context: &mut ff::codec::context::Context) {
    // SAFETY : `as_mut_ptr` renvoie l'AVCodecContext vivant de `context` (emprunté en
    // écriture), pas encore ouvert : `flags2` est lu à l'ouverture du décodeur.
    unsafe {
        (*context.as_mut_ptr()).flags2 |= sys::AV_CODEC_FLAG2_SKIP_MANUAL;
    }
}

/// Le flux vidéo est-il entrelacé (caméscope 1080i, DV, TNT) ? ffmpeg-next n'expose pas
/// `field_order`.
pub fn stream_is_interlaced(stream: &ff::format::stream::Stream) -> bool {
    // SAFETY : `stream.as_ptr()` et son `codecpar` sont valides tant que le contexte d'entrée
    // vit (garanti par l'emprunt de `stream`) ; on ne lit qu'un champ entier.
    unsafe {
        let params = (*stream.as_ptr()).codecpar;
        if params.is_null() {
            return false;
        }
        !matches!(
            (*params).field_order,
            sys::AVFieldOrder::AV_FIELD_UNKNOWN | sys::AVFieldOrder::AV_FIELD_PROGRESSIVE
        )
    }
}

/// Remet à zéro l'étiquette de codec (`codec_tag`, un FourCC propre au conteneur d'origine) d'un
/// flux de sortie recopié sans réencodage : sinon un MP4 `avc1` recopié en Matroska est refusé
/// par le muxer. ffmpeg-next n'expose pas ce champ.
pub fn clear_codec_tag(stream: &mut ff::format::stream::StreamMut) {
    // SAFETY : `stream.as_mut_ptr()` est l'AVStream vivant du contexte de sortie (emprunté en
    // écriture) ; son `codecpar` est alloué par `avformat_new_stream`. On n'écrit qu'un entier.
    unsafe {
        let params = (*stream.as_mut_ptr()).codecpar;
        if !params.is_null() {
            (*params).codec_tag = 0;
        }
    }
}
