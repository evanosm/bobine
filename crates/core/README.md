# editor-core

**Rôle** : le cœur du produit. Modèle de projet, temps, Command API, transactions, undo, preview (dry-run), sauvegarde et journal. Brief : [knowledge/02-modele-et-command-api.md](../../knowledge/02-modele-et-command-api.md).

**Entrées** : des `Transaction` (via `Editor::dispatch`), des fichiers projet JSON, un journal `history.jsonl`.
**Sorties** : un nouvel état (snapshot), une entrée d'historique, ou une `CommandError` typée. Les effets à lancer (probe…) sont *renvoyés* (`Effect`), jamais exécutés ici.

**Ne doit pas** :
- dépendre d'une autre crate du projet, de FFmpeg, de wgpu, ou de quoi que ce soit qui touche au GPU ;
- utiliser des flottants pour le temps (toujours `Flicks`, voir `time.rs`) ;
- générer des ids, lire l'horloge, toucher au disque ou tirer de l'aléatoire dans `apply` (déterminisme).

## Modules

| Fichier | Contenu |
| --- | --- |
| `time.rs` | `Flicks` (i64, 1/705 600 000 s) et `Rational` |
| `ids.rs` | Identifiants typés, `new_id()` (ULID), ids dérivés (`<id>.a1`) |
| `model.rs` | `Project` (dont `fonts`, V3), `Sequence`, `Track`, `Clip`, `ClipSource` (média, texte, caméra, null), `MediaAsset`, `Marker`, propriétés animables, `PropPath` |
| `graphics.rs` | V3 : `TextSource`, `TextStyle` (+ patch), couleurs `#RRGGBB[AA]`, validation, `unit_progress` (révélation mot par mot) |
| `command.rs` | Les commandes (V5 : `SetKeyframeEasing`, `MoveKeyframes`, `ScaleKeyframes`, `PasteKeyframes`, `ReverseKeyframes`, `ClearAnimation` ; V4 : `SetClipFade`, `AddTransition`, `RemoveTransition`, `SetTransitionParams`, `SetClipSpeed`, `SetCrop` ; son : `SetCleanVoice`, ducking de piste dans `SetTrackState` ; plugins : `ReplaceClipMedia` ; V3 : `AddTextClip`, `SetTextContent`, `SetTextStyle`, `ImportFonts`), `Transaction`, `Origin`, `EditMode`, `ConformStrategy`. Doc comments **en anglais** (lus par le LLM) |
| `apply.rs` | `apply_transaction` : fonction pure, une fonction par commande |
| `sequences.rs` | V1 : réglages de séquence à tout moment (`ConformStrategy`, réalignement sur la nouvelle cadence, `moved_cuts`), plusieurs séquences (créer, renommer, dupliquer, activer, supprimer sauf la dernière : `last_sequence`), plages des médias (favori, rejet, points I/O) |
| `invariants.rs` | Règles vérifiées après chaque transaction |
| `animation.rs` | Interpolation des keyframes et easing (réutilisé par le rendu au M2) ; V5 : ressort (`spring`), easing inversé, validation des easings |
| `editor.rs` | `Editor` : snapshots, undo/redo, `go_to`, `preview` → `PreviewDiff` |
| `persist.rs` | Sauvegarde atomique, chargement, journal `history.jsonl`, rejeu |
| `playback.rs` | Ce qu'on voit et entend à l'instant t : calques vidéo (ordre, propriétés évaluées, fondus, recadrage, flou de transition : deux calques pendant une transition), sources audio (mute, solo, gain), clips à pré-ouvrir avec leur plage de lecture (`PlayedClip` : poignées des transitions, `gain_at` = volume × fondus × fondu enchaîné × micro-fondus de 3 ms). Utilisé par la lecture (M2) et l'export (M4) |
| `fades.rs` | V4 : `Fade`, `FadeCurve` (linéaire, puissance constante, S, exponentielle, ease out), `Clip::fade_factor`, raccourcissement des fondus d'un clip rogné |
| `speed.rs` | V4 : `Speed` (constante), `Clip::source_time_at` / `local_at_source` / `source_span`, `source_in` après un rognage ; E1 : courbe de vitesse (`Speed::Curve`), arrêt sur image (`Speed::Freeze`), lecture inverse (`ClipProps.reversed`), son suivi ou coupé (`SpeedSound`), préréglages (`SpeedPreset`) ; commandes `SetSpeedCurve`, `SetSpeedSound`, `FreezeFrame`, `ReverseClip` dans `clip_commands.rs` |
| `transitions.rs` | V4 : `Transition` sur une coupe, matière avant / après un clip, durée maximale, nettoyage en fin de transaction (`normalize`), invariants, ce que joue une piste à t (`moment_at`, `play_span`), gains du fondu enchaîné |
| `markers.rs` | Marqueurs attachés (2026-11-26) : ancrage règle ou clip (`MarkerAnchor`), instant du média retenu à la pose (`anchor_at_time`), `time` recalculé en fin de transaction (`normalize` : suit le clip, passe sur la moitié droite d'une coupe, part avec son clip) |
| `parenting.rs` | 0.5 : objet nul et parenté (`ParentFrame`, `chain_at`, commandes `AddNull` / `SetParent` / `ClearParent`, conversion des keyframes d'un enfant qui garde son image, `normalize` d'un parent disparu) |
| `crop.rs` | V4 : `Crop` (fractions + coins arrondis), patch et validation |
| `clip_commands.rs` | V4 : les commandes de fondus, transitions, vitesse, recadrage et nettoyage de la voix ; `ReplaceClipMedia` (lot P5 des plugins : le clip vidéo lit un autre média à la même place, tout le reste gardé, son lié inchangé) |
| `keyframes.rs` | V5 : les 6 commandes de keyframes (easing de plusieurs points, déplacer, étirer autour d'un pivot en temps de séquence, coller, inverser, effacer une animation), easing par défaut d'une nouvelle keyframe |
| `ducking.rs` | Validation du réglage de ducking d'une piste (`Track.ducking`, 2026-11-25) ; la baisse elle-même est calculée en direct par le mixeur |
| `clip_effects.rs` | 0.5 (lot E2) : pile d'effets d'un clip (`ClipProps.effects`, `ClipEffect`, `EffectKind` : tremblement, flash, flou gaussien, vignette, couleur, filtre), catalogue (bornes, préréglages, préréglage du geste `tap_in`), validation d'une pile reçue (`stack_problem` : 16 effets au plus, ids uniques dans le clip, valeurs bornées, options sûres), évaluation à un instant (`evaluate_stack` : mouvement des tremblements + effets d'image dans l'ordre, désactivé = rien à dessiner), tremblement à graine (`shake_at`) |
| `effect_commands.rs` | 0.5 (lot E2) : `AddEffect`, `RemoveEffect`, `SetEffect`, `MoveEffect`, `DuplicateEffect`, `ApplyEffectPreset`, et `PunchIn` (zoom d'impact : trois keyframes d'échelle, pas un effet de la pile). Paramètres animables par `PropPath::Effect { effect, param }` avec les commandes de keyframes habituelles |
| `text_animators.rs` | 0.3 : animateurs de texte par plage (`TextAnimator` : unité lettre / mot / ligne, plage début / fin / décalage en % ou en unités, forme, easing, ordre normal / inverse / aléatoire à graine / depuis le centre ; décalage, opacité, échelle, rotation, flou, couleur, interlettrage), part de sélection (`selection`, pure), marge fixe (`extent`), texte sur un tracé (`TextPath`), commandes `SetTextAnimators`, `SetTextPath`, paramètres animables (`PropPath::TextAnimator`, `PropPath::TextPathOffset`) |

## Choix à connaître

- **Ids dérivés** : une commande qui crée plusieurs objets ne porte que l'id principal. Les autres en sont dérivés de façon déterministe : audio lié `<id>.a1`, moitiés droites des clips liés `<new_id>.2`, copies liées de `DuplicateClip` `<new_id>.2`, coupes de `RippleDeleteRange` / `LiftRange` `<id_prefix>.<n>`, coupes d'une insertion ou d'un écrasement `<id>.e.<n>`.
- **Montage classique** (M3, inspiré de FilmCraft) : `AddClip`/`DuplicateClip` en mode `insert` (tout recule sur les pistes non verrouillées) ou `overwrite` (la place est vidée, y compris le son lié de ce qui est recouvert), `LiftRange` (lift) et `RippleDeleteRange` (extract), `RollEdit`, `SlipClip`, `SlideClip`. Tests : `tests/editing.rs`.
- **Ids uniques tous types confondus** : un clip ne peut pas porter l'id d'un média ou d'une piste.
- **Invariants en fin de transaction** : une transaction peut passer par un état intermédiaire invalide si l'état final est valide (ex. déplacer A puis B pour les échanger).
- **Clips liés** : toujours même position et même durée. Une commande qui désynchroniserait un lien échoue avec `LinkDesync` ; il faut inclure toutes les pistes concernées ou délier d'abord.
- **Alignement sur les frames** : positions, deltas et durées sur la timeline sont arrondis aux frames de la séquence à l'application ; les durées par défaut sont arrondies vers le bas pour ne jamais dépasser la fin du média.
- **`imbl`** plutôt que `im` (cité dans le brief) : même API, mais maintenu.
- **Changer le format (V1)** : l'ancien cadre est mis à l'échelle comme un tout dans le nouveau (facteur `f` selon `Fit` / `Fill` / `KeepPixelSize`) ; la cadence réaligne chaque coupe sur l'image la plus proche (fonction monotone : aucun chevauchement). Une piste verrouillée qui changerait fait refuser la transaction. Tests : `tests/compositions.rs` (dont le critère « 50 clips → 9:16 Remplir → 25 i/s, Ctrl+Z à l'identique »).
- **Vitesse (V4)** : le temps reste en `Flicks` ; « média lu après t » = t × vitesse, la vitesse (un `f32` du modèle) lue comme une fraction exacte au millionième et calculée en `i128`, arrondie au flick (dérivé, jamais stocké). 0.5-C : en `f64`, 0,33 valait 0,330000013 et la durée perdait une image. Après `SetClipSpeed`, la durée va sur l'image la plus proche, une de moins tant qu'elle lirait après la fin du média. `source_in` = début de la matière lue. Changer la vitesse garde la matière. Tests : `tests/fades_transitions_speed.rs`.
- **Courbe de vitesse (E1)** : `Speed::Curve { keyframes }` (2 à 64, vitesses 0,1 à 10, mêmes easings que les keyframes, instants relatifs au début du clip). Entre deux keyframes adoucies, 64 pas où la vitesse va en ligne droite ; l'aire (trapèzes) se calcule en `i128` au millionième, `local_for_offset` cherche l'instant par dichotomie. La durée du clip = temps pour lire sa matière le long de la courbe, sur l'image la plus proche (même `retime` que la vitesse constante). Un préréglage pose ses keyframes aux positions de sa forme sur la durée qu'elle donnera. Coupe : chaque moitié garde les keyframes du segment coupé (forme intacte). Pas de vitesse nulle dans une courbe : l'arrêt sur image est un clip à part (`Speed::Freeze`, sans son, inséré par `FreezeFrame` qui ouvre la place). Lecture inverse : `source_in` = FIN de la matière (`material_range`), un rognage de fin ne la touche pas. Champs en `serde(default)`, omis à leur valeur par défaut. Tests : `tests/speed_curves.rs`.
- **Transitions (V4)** : sur une coupe, identifiées par leurs deux clips ; une coupe (`SplitClip`, `RippleDeleteRange`, insertion) déplace la transition de sortie sur la moitié droite ; `normalize` retire celles dont la coupe a disparu et raccourcit celles qui débordent, avant les invariants.
- **Plusieurs séquences** : les commandes visent la séquence ACTIVE ; `SetActiveSequence` est une commande (le journal rejoue les changements d'onglet). Copie d'une séquence : ids `<new_id>.<ancien id>`.
- **Mouvement 2D (V7)** : pas de vraie 3D. Un calque est placé par son transform (position, échelle × `scale_xy`, rotation), évalué dans `playback::layer_for`. Ni caméra ni pivots (supprimés en 0.3 ; `persist::strip_motion` les retire à l'ouverture d'un projet 4). Tests : `tests/motion.rs`.
- **Objet nul et parenté (0.5)** : `ClipSource::Null` (jamais rendu) et `ClipProps.parent`. Repère du parent = similitude (position, `scale` uniforme, rotation), appliqué APRÈS le placement de l'enfant (`playback::VideoLayer.parent`). `SetParent` garde l'image à `at`, `ClearParent` et un parent supprimé la gardent à chaque image (`parenting::normalize`). Format 7. Tests : `tests/parenting.rs`.
- **Texte animé (0.3)** : `TextSource.animators` (liste ordonnée, ids uniques dans le clip), `TextSource.path`, `TextStyle.extra_strokes` / `extra_shadows` : tous en `serde(default)`, `format_version` reste 4. Une unité de rang `i` occupe la place `[i, i+1)` sur l'axe de la plage (l'ordre change les places : inverse, aléatoire xorshift à graine fixe, depuis le centre où deux unités symétriques ont la même place) ; `square` = part de la place couverte par la plage, les autres formes = valeur au milieu de la place ; puis l'easing (il peut sortir de 0..1 : rebond), puis `amount`. Une propriété vaut sa cible quand la part vaut 1 (`opacity: 0` = cachée). `playback` évalue les animateurs actifs (`LayerContent::Text.animators`, `.path`) ; le dessin est dans `editor-graphics`. Coupe et rognage traitent leurs keyframes (`TextAnimator::split_at` / `shifted`). Tests : `text_animators.rs`, `tests/graphics.rs`.

## Tester

```sh
cargo test -p editor-core                       # unitaires + intégration + propriétés
cargo test -p editor-core --test properties     # suites de commandes aléatoires (proptest)
just schema                                     # régénère schema/commands.json
```
