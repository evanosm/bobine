//! `Editor` : l'état courant, l'historique d'annulation et la prévisualisation.
//!
//! L'historique est une liste de snapshots complets du projet. Grâce aux collections
//! persistantes, chaque snapshot ne coûte que ce qui a changé. Annuler ou refaire, c'est
//! simplement changer de snapshot courant (knowledge/02, « Transactions et undo »).

use crate::apply::apply_transaction;
use crate::command::{Command, Origin, SideEffect, Transaction};
use crate::error::CommandError;
use crate::ids::{ClipId, TrackId};
use crate::model::{Clip, Project};
use crate::time::Flicks;
use serde::{Deserialize, Serialize};
use specta::Type;
use std::collections::BTreeMap;

/// Nombre d'étapes d'annulation par défaut (réglable).
pub const DEFAULT_HISTORY_LIMIT: usize = 200;

/// Identifiant d'un snapshot : un compteur, donc identique quand on rejoue le journal.
pub type SnapshotId = u64;

#[derive(Debug, Clone)]
struct Snapshot {
    id: SnapshotId,
    project: Project,
    /// `None` pour l'état initial.
    label: Option<(String, Origin)>,
}

/// Une ligne du panneau Historique.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct HistoryEntry {
    pub snapshot: SnapshotId,
    /// `None` pour l'état initial (« Ouverture du projet » dans l'UI).
    pub label: Option<String>,
    pub origin: Option<Origin>,
    pub current: bool,
}

/// Résultat d'un dry-run : ce que la transaction changerait sur la séquence active.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct PreviewDiff {
    pub added: Vec<ClipId>,
    pub removed: Vec<ClipId>,
    pub modified: Vec<ClipId>,
    pub duration_before: Flicks,
    pub duration_after: Flicks,
    /// Plages de médias (favoris, rejets, points I/O) ajoutées, retirées ou modifiées (V1).
    pub ranges_changed: u32,
    /// Réglages de la séquence active changés (taille, cadence) ou autre séquence active (V1).
    pub settings_changed: bool,
}

#[derive(Debug, Clone)]
pub struct Editor {
    snapshots: Vec<Snapshot>,
    /// Index du snapshot courant dans `snapshots`.
    cursor: usize,
    limit: usize,
    next_id: SnapshotId,
}

impl Editor {
    pub fn new(project: Project) -> Editor {
        Editor::with_limit(project, DEFAULT_HISTORY_LIMIT)
    }

    pub fn with_limit(project: Project, limit: usize) -> Editor {
        Editor {
            snapshots: vec![Snapshot {
                id: 0,
                project,
                label: None,
            }],
            cursor: 0,
            limit: limit.max(1),
            next_id: 1,
        }
    }

    pub fn project(&self) -> &Project {
        &self.snapshots[self.cursor].project
    }

    pub fn current_snapshot(&self) -> SnapshotId {
        self.snapshots[self.cursor].id
    }

    /// Applique une transaction et crée UNE entrée d'historique. Renvoie les tâches de fond
    /// à lancer. En cas d'erreur, rien ne change.
    pub fn dispatch(&mut self, tx: &Transaction) -> Result<Vec<SideEffect>, CommandError> {
        if is_media_info_only(tx) {
            return self.patch_media_info(tx);
        }
        let applied = apply_transaction(self.project(), tx)?;
        // Une nouvelle action efface les « refaire » possibles, comme dans tout éditeur.
        self.snapshots.truncate(self.cursor + 1);
        self.snapshots.push(Snapshot {
            id: self.next_id,
            project: applied.project,
            label: Some((tx.label.clone(), tx.origin)),
        });
        self.next_id += 1;
        self.cursor += 1;
        // Au-delà de la limite, on oublie les états les plus anciens.
        while self.snapshots.len() > self.limit + 1 {
            self.snapshots.remove(0);
            self.cursor -= 1;
        }
        Ok(applied.effects)
    }

    /// Résultat d'un probe : c'est un fait sur le fichier, pas une action de montage. Il ne
    /// crée donc pas d'étape d'annulation et il est reporté dans tous les états de
    /// l'historique qui contiennent ce média (sinon annuler un montage « oublierait » la
    /// durée du fichier). Le premier Ctrl+Z après un import annule donc bien l'import.
    fn patch_media_info(&mut self, tx: &Transaction) -> Result<Vec<SideEffect>, CommandError> {
        // Validation sur l'état courant d'abord : en cas d'erreur, rien ne change.
        let applied = apply_transaction(self.project(), tx)?;
        for command in &tx.commands {
            let Command::SetMediaInfo(info) = command else {
                continue;
            };
            for snapshot in &mut self.snapshots {
                // `if let Some(x) = …` : n'exécute le bloc que si le média existe dans cet état.
                if let Some(asset) = snapshot
                    .project
                    .media
                    .iter_mut()
                    .find(|m| m.id == info.media)
                {
                    asset.info = Some(info.info.clone());
                }
            }
        }
        self.snapshots[self.cursor].project = applied.project;
        Ok(applied.effects)
    }

    /// Dry-run : applique sur une copie, sans toucher à l'historique (knowledge/02).
    pub fn preview(&self, tx: &Transaction) -> Result<PreviewDiff, CommandError> {
        let applied = apply_transaction(self.project(), tx)?;
        Ok(diff(self.project(), &applied.project))
    }

    pub fn can_undo(&self) -> bool {
        self.cursor > 0
    }

    pub fn can_redo(&self) -> bool {
        self.cursor + 1 < self.snapshots.len()
    }

    pub fn undo(&mut self) -> Result<(), CommandError> {
        if !self.can_undo() {
            return Err(CommandError::NothingToUndo);
        }
        self.cursor -= 1;
        Ok(())
    }

    pub fn redo(&mut self) -> Result<(), CommandError> {
        if !self.can_redo() {
            return Err(CommandError::NothingToRedo);
        }
        self.cursor += 1;
        Ok(())
    }

    /// Revient à un état précis de l'historique (clic dans le panneau Historique).
    /// Les états postérieurs restent disponibles pour « refaire ».
    pub fn go_to(&mut self, snapshot: SnapshotId) -> Result<(), CommandError> {
        let index = self
            .snapshots
            .iter()
            .position(|s| s.id == snapshot)
            .ok_or_else(|| {
                CommandError::out_of_range("snapshot", format!("{snapshot} is not in the history"))
            })?;
        self.cursor = index;
        Ok(())
    }

    pub fn history(&self) -> Vec<HistoryEntry> {
        self.snapshots
            .iter()
            .enumerate()
            .map(|(i, s)| HistoryEntry {
                snapshot: s.id,
                label: s.label.as_ref().map(|(l, _)| l.clone()),
                origin: s.label.as_ref().map(|(_, o)| *o),
                current: i == self.cursor,
            })
            .collect()
    }
}

/// Vrai si la transaction ne fait qu'enregistrer des résultats de probe.
fn is_media_info_only(tx: &Transaction) -> bool {
    !tx.commands.is_empty()
        && tx
            .commands
            .iter()
            .all(|c| matches!(c, Command::SetMediaInfo(_)))
}

/// Compare les clips de la séquence active avant et après.
pub fn diff(before: &Project, after: &Project) -> PreviewDiff {
    // Chaque clip avec sa piste : un clip déplacé sur une autre piste compte comme modifié.
    let clips = |p: &Project| -> BTreeMap<ClipId, (TrackId, Clip)> {
        p.active()
            .map(|s| {
                s.tracks
                    .iter()
                    .flat_map(|t| {
                        t.clips
                            .iter()
                            .map(move |c| (c.id.clone(), (t.id.clone(), c.clone())))
                    })
                    .collect()
            })
            .unwrap_or_default()
    };
    let (old, new) = (clips(before), clips(after));
    // BTreeMap : les ids sortent triés, le diff est donc stable d'une exécution à l'autre.
    PreviewDiff {
        added: new
            .keys()
            .filter(|id| !old.contains_key(*id))
            .cloned()
            .collect(),
        removed: old
            .keys()
            .filter(|id| !new.contains_key(*id))
            .cloned()
            .collect(),
        modified: new
            .iter()
            .filter(|(id, clip)| old.get(*id).is_some_and(|o| o != *clip))
            .map(|(id, _)| id.clone())
            .collect(),
        duration_before: before.active().map_or(Flicks::ZERO, |s| s.duration()),
        duration_after: after.active().map_or(Flicks::ZERO, |s| s.duration()),
        ranges_changed: ranges_changed(before, after),
        settings_changed: settings(before) != settings(after),
    }
}

/// Ce qui définit le format de la séquence active (et laquelle est active).
fn settings(p: &Project) -> Option<(crate::ids::SequenceId, u32, u32, crate::time::Rational)> {
    p.active().map(|s| (s.id.clone(), s.width, s.height, s.fps))
}

fn ranges_changed(before: &Project, after: &Project) -> u32 {
    let ranges = |p: &Project| -> BTreeMap<String, crate::model::MediaRange> {
        p.media
            .iter()
            .flat_map(|m| m.ranges.iter().map(|r| (r.id.0.clone(), r.clone())))
            .collect()
    };
    let (old, new) = (ranges(before), ranges(after));
    let added_or_modified = new.iter().filter(|(id, r)| old.get(*id) != Some(r)).count();
    let removed = old.keys().filter(|id| !new.contains_key(*id)).count();
    (added_or_modified + removed) as u32
}
