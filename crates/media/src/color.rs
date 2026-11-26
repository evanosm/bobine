//! Métadonnées de couleur d'une vidéo : comment transformer ses valeurs YUV en RGB affichable.
//! Le rendu (`editor-render`) en a besoin pour choisir la matrice, la plage et, en HDR,
//! le tone mapping vers le SDR Rec.709 du POC (knowledge/03, « Cas difficiles »).

use ffmpeg_next as ff;
use serde::Serialize;
use specta::Type;

/// Matrice YUV → RGB.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ColorMatrix {
    /// Vidéos SD.
    Bt601,
    /// HD et la plupart des vidéos (défaut quand le fichier ne précise rien).
    #[default]
    Bt709,
    /// UHD HDR (iPhone HDR, HEVC 10 bits).
    Bt2020,
}

/// Courbe de transfert (lumière ↔ signal).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum Transfer {
    /// SDR classique (gamma).
    #[default]
    Sdr,
    /// HDR10 / Dolby Vision (SMPTE ST 2084).
    Pq,
    /// HDR HLG (iPhone, télévision).
    Hlg,
}

impl Transfer {
    pub fn is_hdr(self) -> bool {
        self != Transfer::Sdr
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Type)]
pub struct ColorInfo {
    pub matrix: ColorMatrix,
    pub transfer: Transfer,
    /// `true` = plage complète 0-255 des plans de l'image (vidéo marquée « pc »), sinon limitée
    /// 16-235. Un MJPEG (yuvj420p) est ramené en plage limitée par la conversion en NV12.
    pub full_range: bool,
}

impl ColorInfo {
    /// Lit les métadonnées d'une frame (ou d'un décodeur) FFmpeg. `height` sert de repli
    /// quand la matrice n'est pas indiquée : SD = 601, au-delà = 709.
    pub(crate) fn from_ffmpeg(
        space: ff::color::Space,
        transfer: ff::color::TransferCharacteristic,
        range: ff::color::Range,
        height: u32,
    ) -> ColorInfo {
        let matrix = match space {
            ff::color::Space::BT2020NCL | ff::color::Space::BT2020CL => ColorMatrix::Bt2020,
            ff::color::Space::BT470BG | ff::color::Space::SMPTE170M => ColorMatrix::Bt601,
            ff::color::Space::BT709 => ColorMatrix::Bt709,
            _ if height > 0 && height < 720 => ColorMatrix::Bt601,
            _ => ColorMatrix::Bt709,
        };
        let transfer = match transfer {
            ff::color::TransferCharacteristic::SMPTE2084 => Transfer::Pq,
            ff::color::TransferCharacteristic::ARIB_STD_B67 => Transfer::Hlg,
            _ => Transfer::Sdr,
        };
        ColorInfo {
            matrix,
            transfer,
            full_range: range == ff::color::Range::JPEG,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unlabelled_hd_video_is_bt709_limited_range() {
        let color = ColorInfo::from_ffmpeg(
            ff::color::Space::Unspecified,
            ff::color::TransferCharacteristic::Unspecified,
            ff::color::Range::Unspecified,
            1080,
        );
        assert_eq!(color, ColorInfo::default());
    }

    #[test]
    fn an_unlabelled_sd_video_is_bt601() {
        let color = ColorInfo::from_ffmpeg(
            ff::color::Space::Unspecified,
            ff::color::TransferCharacteristic::Unspecified,
            ff::color::Range::MPEG,
            480,
        );
        assert_eq!(color.matrix, ColorMatrix::Bt601);
    }

    #[test]
    fn an_iphone_hdr_video_is_bt2020_hlg() {
        let color = ColorInfo::from_ffmpeg(
            ff::color::Space::BT2020NCL,
            ff::color::TransferCharacteristic::ARIB_STD_B67,
            ff::color::Range::MPEG,
            2160,
        );
        assert_eq!(color.matrix, ColorMatrix::Bt2020);
        assert_eq!(color.transfer, Transfer::Hlg);
        assert!(color.transfer.is_hdr());
    }
}
