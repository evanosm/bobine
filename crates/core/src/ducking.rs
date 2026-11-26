//! Ducking (2026-11-25) : une piste baisse toute seule pendant que les pistes de rôle Voix ont du
//! son. Ce n'est qu'un RÉGLAGE de piste (`Track.ducking`) : le mixeur (`editor_audio::fx`) le
//! calcule en direct, à la lecture comme à l'export. Ici, seulement la validation du réglage.
//!
//! Avant, `ApplyDucking` écrivait des keyframes de volume sur les clips de musique : déplacer
//! un clip de voix ne les déplaçait pas. Celles d'un ancien projet restent telles quelles.

use crate::command::DuckingChange;
use crate::error::CommandError;
use crate::model::TrackDucking;
use crate::time::{FLICKS_PER_SECOND, Flicks};

/// Plus longue attaque permise (1 s).
pub const MAX_ATTACK: Flicks = Flicks(FLICKS_PER_SECOND);
/// Plus long relâchement permis (2 s) : il fixe aussi le préroulé du mixeur après un seek.
pub const MAX_RELEASE: Flicks = Flicks(2 * FLICKS_PER_SECOND);

/// Le réglage `current` modifié par `change`, ou une erreur si une valeur sort des bornes.
pub(crate) fn changed(
    current: TrackDucking,
    change: &DuckingChange,
) -> Result<TrackDucking, CommandError> {
    let mut next = current;
    if let Some(enabled) = change.enabled {
        next.enabled = enabled;
    }
    if let Some(amount) = change.amount_db {
        if !(-40.0..=0.0).contains(&amount) {
            return Err(CommandError::out_of_range(
                "ducking.amount_db",
                "must be between -40 and 0 dB",
            ));
        }
        next.amount_db = amount;
    }
    if let Some(attack) = change.attack {
        if attack < Flicks::ZERO || attack > MAX_ATTACK {
            return Err(CommandError::out_of_range(
                "ducking.attack",
                "must be between 0 and 1 s",
            ));
        }
        next.attack = attack;
    }
    if let Some(release) = change.release {
        if release < Flicks::ZERO || release > MAX_RELEASE {
            return Err(CommandError::out_of_range(
                "ducking.release",
                "must be between 0 and 2 s",
            ));
        }
        next.release = release;
    }
    Ok(next)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn omitted_ducking_fields_are_left_unchanged() {
        let current = TrackDucking {
            enabled: true,
            amount_db: -20.0,
            ..TrackDucking::default()
        };
        let change = DuckingChange {
            release: Some(Flicks::from_seconds(1)),
            ..DuckingChange::default()
        };
        let next = changed(current, &change).unwrap();
        assert!(next.enabled);
        assert_eq!(next.amount_db, -20.0);
        assert_eq!(next.release, Flicks::from_seconds(1));
    }

    #[test]
    fn out_of_range_ducking_values_are_refused() {
        let refused = |change: DuckingChange| changed(TrackDucking::default(), &change).is_err();
        assert!(refused(DuckingChange {
            amount_db: Some(6.0),
            ..DuckingChange::default()
        }));
        assert!(refused(DuckingChange {
            attack: Some(Flicks::from_seconds(2)),
            ..DuckingChange::default()
        }));
        assert!(refused(DuckingChange {
            release: Some(Flicks(-1)),
            ..DuckingChange::default()
        }));
    }
}
