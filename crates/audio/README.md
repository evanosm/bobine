# editor-audio

**Rôle** : sortie son (`cpal`), entrée micro pour la dictée à l'agent (V2, ouverte seulement pendant l'écoute), **horloge maître de la lecture** et calculs du mixage multi-clips (volume en dB keyframable, mute, solo). Brief : [knowledge/03-moteur-media.md](../../knowledge/03-moteur-media.md).

**Entrées** : des échantillons f32 entrelacés au format de la carte (décodés par `editor-media`).
**Sorties** : du son, un compteur d'échantillons joués (l'horloge), la latence de sortie mesurée.

**Ne doit pas** : modifier le projet ; bloquer dans le callback audio (pas d'attente de verrou : `try_lock` uniquement, pas d'allocation) ; décoder des fichiers (c'est `editor-media`).

## Modules

| Fichier | Contenu |
| --- | --- |
| `output.rs` | `AudioOutput` : flux cpal dans un thread dédié, file d'échantillons, pause, reset, latence, underruns ; `truncate_queue` retire le son en attente pour le remixer après une modification |
| `input.rs` | `AudioInput` (V2) : micro par défaut dans un thread dédié, échantillons gardés en mémoire (2 min au plus), dernier bloc pour le vumètre ; fermé au `drop` / `finish`. Le callback d'entrée convertit en f32 dans un petit `Vec` par bloc (hors lecture : acceptable) |
| `clock.rs` | `AudioClock` : frames jouées → position du média entendue (latence déduite) |
| `mix.rs` | Calculs purs du mixage : partie d'un bloc couverte par un clip, somme avec rampe de gain, enveloppe de gain par pas de 32 frames (`add_with_envelope`, V4 : fondus et micro-fondus de 3 ms), fondu de raccord après un remix (`crossfade_into`), écrêtage |
| `fx.rs` | V6 : réduction de bruit RNNoise (nettoyage de la voix) (`nnnoiseless`, retard d'une trame de 480 échantillons compensé par le mixeur), balance stéréo, ducking (`VoiceDetector` : niveau du bus des voix avec maintien ; `Ducker` : gain d'une piste baissée, rampes en dB). Utilisé par le mixeur de `editor-app` (lecture et export) |

## État (fin de M2)

Fait : sortie, horloge, latence, mixage. Le mixeur lui-même (qui lit les fichiers) est dans `editor-app` (`mixer.rs`) ; waveforms et loudness sont calculés par `editor-media` (`analysis.rs`).

## Tester

```sh
cargo test -p editor-audio
just dev   # ouvrir un fichier avec du son : le panneau de mesures indique « Horloge : audio »
```
