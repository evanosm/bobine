//! Audio : sortie sur la carte son, horloge maître et mixage (M2) ; entrée micro pour la
//! dictée à l'agent (V2), ouverte seulement pendant l'écoute. Waveforms et loudness
//! arrivent ensuite. Voir `README.md` et knowledge/03, section Audio.

mod clock;
pub mod fx;
mod input;
pub mod mix;
mod output;

pub use clock::AudioClock;
pub use input::AudioInput;
pub use output::{AudioError, AudioOutput};
