//! Qualité de lecture du viewer (0.3) : Auto, Pleine, 1/2, 1/4.
//!
//! En lecture, le compositing du viewer rend une fraction du cadre affiché (1/2 = moitié de la
//! largeur et de la hauteur), agrandie ensuite à l'écran. En Auto, la fraction baisse quand les
//! images dépassent leur budget et remonte avec hystérésis. À l'arrêt, l'image est TOUJOURS
//! composée en pleine résolution. L'export ne lit jamais ce réglage (test plus bas).
//!
//! Le son reste l'horloge maître : une image en retard est sautée par le pool de décodeurs,
//! la lecture ne ralentit jamais. Ce module ne décide que de la taille du compositing.

use editor_core::{Flicks, Rational};
use serde::{Deserialize, Serialize};
use specta::Type;
use std::time::Duration;

/// Réglage « Qualité de lecture » du viewer, gardé dans les réglages de l'utilisateur.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum PlaybackQuality {
    /// Proxys dès qu'ils sont prêts ; compositing réduit tout seul si les images sont en retard.
    #[default]
    Auto,
    /// Fichiers d'origine, compositing à la taille affichée.
    Full,
    /// Proxys, compositing à la moitié du cadre affiché (par côté) pendant la lecture.
    Half,
    /// Proxys, compositing au quart du cadre affiché (par côté) pendant la lecture.
    Quarter,
}

impl PlaybackQuality {
    /// Seule la qualité pleine lit les originaux.
    pub fn uses_proxies(self) -> bool {
        self != PlaybackQuality::Full
    }
}

/// Paliers d'Auto : pleine, 1/2, 1/4 (fraction du cadre affiché, par côté).
const LEVELS: [f32; 3] = [1.0, 0.5, 0.25];

/// Fréquence d'écran supposée quand on ne sait pas la lire (60 Hz).
pub const DEFAULT_DISPLAY_HZ: f64 = 60.0;

/// Période d'affichage : celle de l'écran (`display::max_refresh_hz`), 60 Hz par défaut. Une
/// séquence à 120 i/s sur un écran à 60 Hz n'est donc pas « en retard » à chaque image, et sur
/// un écran ProMotion (120 Hz) le budget d'une image à 120 i/s est bien de 8,3 ms.
pub fn display_period(display_hz: Option<f64>) -> Duration {
    Duration::from_secs_f64(1.0 / display_hz.unwrap_or(DEFAULT_DISPLAY_HZ).max(1.0))
}

/// Viewer dans la webview (0.5-G), en lecture : sans VSync pour caler les images, le lecteur
/// regarde deux fois par période d'écran (60 Hz si inconnue) si l'image a changé. Une cadence
/// égale à celle de la séquence mais calée au hasard tombe près des changements d'image et en
/// saute ou en double (mesuré : 14 % des images d'une vidéo 4K à 30 i/s jamais montrées).
pub fn webview_poll_period(display_hz: Option<f64>) -> Duration {
    display_period(display_hz) / 2
}

/// Viewer dans la webview : écart minimal entre deux images publiées (une par période d'écran,
/// comme la VSync de la surface ; un peu moins pour ne pas manquer la période visée).
pub fn webview_min_interval(display_hz: Option<f64>) -> Duration {
    display_period(display_hz).mul_f64(0.85)
}

/// Cadence de dessin du viewer en lecture, ou `None` pour ne pas la limiter (fréquence d'écran
/// inconnue : la VSync cadence seule). Jamais plus vite que l'écran, ni que la séquence : une
/// séquence à 24 ou 30 i/s est dessinée à 60 Hz au plus (images composées ET animations
/// fluides), pas à 120 Hz pour rien. Une séquence à 120 i/s sur un écran ProMotion garde 120.
pub fn render_period(fps: Rational, display_hz: Option<f64>) -> Option<Duration> {
    let display_hz = display_hz?;
    let sequence_hz = 1.0 / Flicks::from_frame(1, fps).as_seconds_f64();
    let hz = display_hz.min(sequence_hz.max(DEFAULT_DISPLAY_HZ));
    Some(Duration::from_secs_f64(1.0 / hz))
}

/// Une image est « trop lente » quand l'écart entre deux présentations dépasse le budget de
/// 50 % (une VSync manquée à 60 Hz).
const SLOW_FACTOR: f64 = 1.5;

/// Il faut au moins 4 images trop lentes parmi les 8 dernières pour baisser d'un palier.
const SLOW_TO_DROP: u32 = 4;

/// Temps sans image lente avant d'essayer le palier du dessus, puis plafond de ce temps.
const BASE_WAIT: Duration = Duration::from_secs(3);
const MAX_WAIT: Duration = Duration::from_secs(24);

/// Après une remontée, une rechute dans ce délai double l'attente suivante (hystérésis : on
/// ne fait pas le yo-yo entre deux paliers).
const PROBATION: Duration = Duration::from_secs(1);

/// Budget d'une image : la durée d'une image de la séquence, au moins une période d'écran.
pub fn frame_budget(fps: Rational, display_hz: Option<f64>) -> Duration {
    let frame = Flicks::from_frame(1, fps).as_seconds_f64();
    Duration::from_secs_f64(frame).max(display_period(display_hz))
}

/// L'image est-elle « trop lente » pour ce budget ?
pub fn is_slow(interval: Duration, budget: Duration) -> bool {
    interval.as_secs_f64() > budget.as_secs_f64() * SLOW_FACTOR
}

/// Fraction du cadre affiché à composer pour la prochaine image.
pub fn render_scale(quality: PlaybackQuality, playing: bool, adaptive: &AdaptiveScale) -> f32 {
    if !playing {
        return 1.0; // à l'arrêt : toujours la pleine résolution
    }
    match quality {
        PlaybackQuality::Auto => adaptive.scale(),
        PlaybackQuality::Full => 1.0,
        PlaybackQuality::Half => 0.5,
        PlaybackQuality::Quarter => 0.25,
    }
}

/// Régulateur d'Auto : observe l'écart entre deux images présentées pendant la lecture.
#[derive(Debug, Clone)]
pub struct AdaptiveScale {
    level: usize,
    /// Les 8 dernières images, un bit par image (1 = trop lente), la plus récente en bas.
    history: u8,
    /// Temps écoulé depuis la dernière image lente.
    calm: Duration,
    /// Temps sans image lente demandé avant de remonter.
    wait: Duration,
    /// Temps restant de la période d'essai après une remontée.
    probation: Duration,
}

impl Default for AdaptiveScale {
    fn default() -> Self {
        AdaptiveScale {
            level: 0,
            history: 0,
            calm: Duration::ZERO,
            wait: BASE_WAIT,
            probation: Duration::ZERO,
        }
    }
}

impl AdaptiveScale {
    pub fn scale(&self) -> f32 {
        LEVELS[self.level]
    }

    /// Une image vient d'être présentée `interval` après la précédente. Renvoie `true` si le
    /// palier a changé.
    pub fn observe(&mut self, interval: Duration, budget: Duration) -> bool {
        let slow = is_slow(interval, budget);
        self.history = (self.history << 1) | u8::from(slow);
        if slow {
            self.calm = Duration::ZERO;
            if self.history.count_ones() >= SLOW_TO_DROP && self.level + 1 < LEVELS.len() {
                if !self.probation.is_zero() {
                    // Remonté trop tôt : on attendra deux fois plus avant de réessayer.
                    self.wait = (self.wait * 2).min(MAX_WAIT);
                }
                self.level += 1;
                self.history = 0;
                self.probation = Duration::ZERO;
                return true;
            }
            return false;
        }
        self.calm += interval;
        if !self.probation.is_zero() {
            self.probation = self.probation.saturating_sub(interval);
            if self.probation.is_zero() {
                self.wait = BASE_WAIT; // le palier tient : attente normale la prochaine fois
            }
        }
        if self.level > 0 && self.calm >= self.wait {
            self.level -= 1;
            self.calm = Duration::ZERO;
            self.history = 0;
            self.probation = PROBATION;
            return true;
        }
        false
    }

    /// Pause ou seek : l'écart avec l'image suivante ne dit rien de la charge.
    pub fn interrupt(&mut self) {
        self.history = 0;
        self.calm = Duration::ZERO;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BUDGET: Duration = Duration::from_micros(16_667);
    const SMOOTH: Duration = Duration::from_micros(16_667);
    const SLOW: Duration = Duration::from_micros(33_333);

    fn run(scale: &mut AdaptiveScale, interval: Duration, frames: u32) {
        for _ in 0..frames {
            scale.observe(interval, BUDGET);
        }
    }

    #[test]
    fn auto_starts_at_full_resolution() {
        assert_eq!(AdaptiveScale::default().scale(), 1.0);
    }

    #[test]
    fn several_slow_frames_in_a_row_halve_the_resolution() {
        let mut scale = AdaptiveScale::default();
        run(&mut scale, SLOW, 3);
        assert_eq!(scale.scale(), 1.0, "3 images lentes ne suffisent pas");
        run(&mut scale, SLOW, 1);
        assert_eq!(scale.scale(), 0.5);
        run(&mut scale, SLOW, 4);
        assert_eq!(scale.scale(), 0.25);
        run(&mut scale, SLOW, 20);
        assert_eq!(scale.scale(), 0.25, "jamais en dessous du quart");
    }

    #[test]
    fn an_isolated_slow_frame_changes_nothing() {
        let mut scale = AdaptiveScale::default();
        for _ in 0..100 {
            run(&mut scale, SLOW, 1);
            run(&mut scale, SMOOTH, 7);
        }
        assert_eq!(scale.scale(), 1.0);
    }

    #[test]
    fn the_resolution_comes_back_after_three_smooth_seconds() {
        let mut scale = AdaptiveScale::default();
        run(&mut scale, SLOW, 4);
        assert_eq!(scale.scale(), 0.5);
        run(&mut scale, SMOOTH, 170); // ~2,8 s
        assert_eq!(scale.scale(), 0.5);
        run(&mut scale, SMOOTH, 10);
        assert_eq!(scale.scale(), 1.0);
    }

    #[test]
    fn falling_back_right_after_coming_back_doubles_the_wait() {
        let mut scale = AdaptiveScale::default();
        run(&mut scale, SLOW, 4);
        run(&mut scale, SMOOTH, 180);
        assert_eq!(scale.scale(), 1.0);
        // Rechute pendant la période d'essai : 6 s d'attente au lieu de 3.
        run(&mut scale, SLOW, 4);
        assert_eq!(scale.scale(), 0.5);
        run(&mut scale, SMOOTH, 240); // 4 s
        assert_eq!(scale.scale(), 0.5);
        run(&mut scale, SMOOTH, 130);
        assert_eq!(scale.scale(), 1.0);
    }

    #[test]
    fn a_paused_viewer_is_always_rendered_at_full_resolution() {
        let mut low = AdaptiveScale::default();
        run(&mut low, SLOW, 8);
        for quality in [
            PlaybackQuality::Auto,
            PlaybackQuality::Full,
            PlaybackQuality::Half,
            PlaybackQuality::Quarter,
        ] {
            assert_eq!(render_scale(quality, false, &low), 1.0);
        }
        assert_eq!(render_scale(PlaybackQuality::Auto, true, &low), 0.25);
        assert_eq!(render_scale(PlaybackQuality::Half, true, &low), 0.5);
        assert_eq!(render_scale(PlaybackQuality::Full, true, &low), 1.0);
    }

    #[test]
    fn a_120_fps_sequence_on_a_60_hz_screen_is_not_slow() {
        let budget = frame_budget(Rational::new_unchecked(120, 1), None);
        assert!(!is_slow(Duration::from_micros(16_667), budget));
        assert!(is_slow(Duration::from_micros(33_333), budget));
        let budget = frame_budget(Rational::new_unchecked(24, 1), None);
        assert!(!is_slow(Duration::from_micros(41_667), budget));
    }

    #[test]
    fn a_120_fps_sequence_on_a_promotion_screen_has_an_8_ms_budget() {
        let budget = frame_budget(Rational::new_unchecked(120, 1), Some(120.0));
        assert!(budget < Duration::from_micros(8_400));
        // Une image toutes les 16,7 ms serait ici une image sur deux perdue.
        assert!(is_slow(Duration::from_micros(16_667), budget));
        assert!(!is_slow(Duration::from_micros(8_333), budget));
        // Une séquence 60 i/s garde son budget de 60 i/s, même sur un écran 120 Hz.
        let budget = frame_budget(Rational::new_unchecked(60, 1), Some(120.0));
        assert!(budget > Duration::from_micros(16_600));
    }

    #[test]
    fn the_webview_viewer_looks_twice_per_screen_frame_and_publishes_once() {
        let ms = |d: Duration| (d.as_secs_f64() * 1000.0 * 10.0).round() / 10.0;
        assert_eq!(ms(webview_poll_period(None)), 8.3, "écran inconnu : 60 Hz");
        assert_eq!(ms(webview_poll_period(Some(120.0))), 4.2);
        // Une image publiée par période d'écran au plus, avec une marge pour ne pas la manquer.
        let interval = webview_min_interval(None);
        assert!(interval > webview_poll_period(None) && interval < display_period(None));
    }

    #[test]
    fn the_viewer_never_draws_faster_than_the_screen_or_the_sequence_needs() {
        let rate = |fps: u32, hz: Option<f64>| {
            render_period(Rational::new_unchecked(fps, 1), hz)
                .map(|period| (1.0 / period.as_secs_f64()).round())
        };
        assert_eq!(rate(120, Some(120.0)), Some(120.0));
        assert_eq!(rate(60, Some(120.0)), Some(60.0));
        assert_eq!(rate(24, Some(120.0)), Some(60.0));
        assert_eq!(rate(120, Some(60.0)), Some(60.0));
        assert_eq!(rate(30, Some(60.0)), Some(60.0));
        // Fréquence inconnue : pas de limite, comme avant.
        assert_eq!(rate(120, None), None);
    }

    #[test]
    fn only_the_full_quality_reads_the_original_files() {
        assert!(!PlaybackQuality::Full.uses_proxies());
        assert!(PlaybackQuality::Auto.uses_proxies());
        assert!(PlaybackQuality::Quarter.uses_proxies());
    }

    #[test]
    fn the_export_never_reads_the_playback_quality() {
        // L'export compose à la taille de sortie (`OffscreenRenderer`) ; seul le viewer a une
        // qualité de lecture. Garde-fou : ni l'export ni le rendu hors écran n'y touchent.
        let export = include_str!("export.rs");
        let offscreen = include_str!("../../render/src/offscreen.rs");
        for source in [export, offscreen] {
            for name in ["PlaybackQuality", "render_scale", "AdaptiveScale"] {
                assert!(!source.contains(name), "l'export lit `{name}`");
            }
        }
    }
}
