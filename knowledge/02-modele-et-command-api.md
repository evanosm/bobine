# 02. Modèle de projet et Command API

## Objectif

Un modèle de données simple et sérialisable, et une API de commandes unique utilisée par l'UI, par l'IA et, plus tard, par les plugins. C'est le cœur du produit : il doit être solide et entièrement testé avant de construire l'UI dessus.

## Représentation du temps

- Jamais de flottants pour le temps.
- Unité interne : le **flick** (1 flick = 1/705 600 000 s), stocké en `i64`. Il divise exactement les cadences courantes (23,976, 24, 25, 29,97, 30, 50, 59,94, 60 fps) et les fréquences audio (44,1 et 48 kHz).
- Les cadences sont des rationnels (`30000/1001`, pas `29.97`).
- La séquence a une cadence. Les positions manipulées dans l'UI sont alignées sur ses frames. Les positions internes calculées (coupes IA sur des silences) peuvent être au sample près, puis alignées sur la frame la plus proche à l'application.

## Modèle v0

```rust
struct Project {
    id: ProjectId,
    format_version: u32,
    settings: ProjectSettings,          // défauts des nouvelles séquences
    media: Vec<MediaAsset>,
    sequences: Vec<Sequence>,
    active_sequence: SequenceId,
    caption_styles: Vec<CaptionStyle>,  // V3 : styles de sous-titres du projet (brand kit, 08)
}

struct MediaAsset {
    id: MediaId,
    path: PathBuf,                      // absolu + chemin relatif au projet
    fingerprint: String,                // taille + hash des premiers et derniers Mo
    info: MediaInfo,                    // résultat du probe
    ranges: Vec<MediaRange>,            // V1 : favoris, rejets, points I/O (dérush), triés
    // proxy, waveform, transcript, VAD : dans le cache, référencés par fingerprint
}

struct MediaRange {                     // V1, temps du MÉDIA
    id: RangeId,
    kind: MediaRangeKind,               // Favorite | Rejected | Marked (une seule par média)
    start: Flicks, end: Flicks,         // 0 ≤ start < end ≤ durée du média
    label: String,
}

struct Sequence {
    id: SequenceId,
    name: String,
    width: u32, height: u32,
    fps: Rational,
    sample_rate: u32,                   // 48 000 par défaut
    tracks: Vec<Track>,                 // ordre = ordre d'affichage
    markers: Vec<Marker>,               // triés par temps
    micro_fades: bool,                  // V4 : fondus anti-clic de 3 ms aux bords des clips audio (vrai par défaut)
}

struct Marker {
    id: MarkerId,
    time: Flicks,
    duration: Flicks,                   // 0 = marqueur ponctuel, > 0 = plage
    label: String,
    color: MarkerColor,
    author: Option<String>,             // prépare les commentaires de review (09)
    resolved: bool,
}

struct Track {
    id: TrackId,
    kind: TrackKind,                    // Video | Audio | Caption (V3, dessinée au-dessus)
    name: String,
    muted: bool, locked: bool,
    caption_style: Option<CaptionStyle>,// V3, pistes de sous-titres : copie d'un style de la bibliothèque
    clips: Vec<Clip>,                   // triés par timeline_start, sans chevauchement
    transitions: Vec<Transition>,       // V4 : posées sur les coupes de la piste
}

struct Transition {                     // V4
    id: TransitionId,
    from: ClipId, to: ClipId,           // from finit exactement où to commence (même piste)
    kind: TransitionKind,               // Crossfade | DipToBlack | DipToWhite | Push | Slide | Zoom | Wipe
    duration: Flicks,                   // centrée sur la coupe : lead = d/2 avant, tail = d − lead après
    direction: TransitionDirection,     // Left | Right | Up | Down (poussée, glissement, balayage)
    easing: Easing,
}

struct Clip {
    id: ClipId,
    source: ClipSource,                 // média, texte ou forme (V3)
    link: Option<LinkId>,               // relie la vidéo et l'audio d'une même source
    timeline_start: Flicks,
    source_in: Flicks,
    duration: Flicks,
    enabled: bool,
    props: ClipProps,
}

struct ClipProps {
    volume_db: Animatable<f32>,
    opacity: Animatable<f32>,
    transform: Transform,
    fade_in: Option<Fade>,              // V4 : multipliés aux keyframes (opacité ou gain)
    fade_out: Option<Fade>,             // fade_in + fade_out ≤ duration
    crop: Crop,                         // V4 : gauche, haut, droite, bas (fractions), radius (0-1)
    pip: PipStyle,                      // V4 : bordure et ombre (incrustation)
    speed: Speed,                       // V4 : Constant { rate } (0,1 à 10) | Ramp { points } | Freeze
    reversed: bool,                     // V4 : lecture inverse
}

struct Fade { duration: Flicks, curve: FadeCurve }
// FadeCurve : Linear | ConstantPower (audio, défaut) | SCurve (vidéo, défaut) | Exponential | EaseOut
// Speed::Ramp : points { time (relatif au clip, comme les keyframes), rate }, linéaires entre eux

struct Transform {
    position: Animatable<Vec2>,         // en pixels de la séquence
    scale: Animatable<f32>,             // 1.0 = 100 %
    rotation: Animatable<f32>,          // degrés
    anchor: Vec2,
}

enum ClipSource {                       // JSON « tagué en interne » : {"type": "media", "id": "m1"}
    Media { id: MediaId },
    Text(TextSource),                   // V3 : texte, style, révélation animable (0 à 1)
    Shape(ShapeSource),                 // V3 : rectangle (coins arrondis), ellipse, ligne, flèche
    Caption(CaptionSource),             // V3 : page de sous-titre (piste Caption uniquement)
    // Plus tard (08) : ComponentInstance { component, variant, overrides }
}

struct TextSource {                     // V3
    text: String,
    style: TextStyle,                   // police, graisse, taille, remplissage (couleur ou dégradé),
                                        // contour, ombre, halo, fond (boîte ou pastille), alignement,
                                        // interlettrage, interligne, majuscules, largeur max,
                                        // unité et effet de révélation (mot ou lettre)
    reveal: Animatable<f32>,            // part des mots (ou lettres) visibles, PropPath::TextReveal
}

struct ShapeSource {                    // V3
    kind: ShapeKind,                    // Rectangle | Ellipse | Line | Arrow
    width: f32, height: f32,            // pixels de séquence
    corner_radius: f32,
    fill: ShapeFill,                    // { enabled, paint }
    stroke: StrokeStyle,                // { enabled, color, width }
}

struct CaptionSource {                  // V3
    words: Vec<CaptionWord>,            // { text (sans espace), start, end (relatifs au clip), style }
    style: CaptionStylePatch,           // surcharges de la page sur le style de la piste
}
// CaptionWord.style : { color?, scale?, emoji? } (troisième niveau de style).
// CaptionStyle : id, nom, TextStyle, position_y (0-1, 0,65 par défaut), entrée de page, opacité
// des mots à venir, mot actif (couleur, échelle, pastille), accent, découpage portrait et paysage.
// 8 styles livrés en JSON (crates/core/captions/), tailles pour un petit côté de 1080 px.

enum Animatable<T> { Static(T), Keyframed(Vec<Keyframe<T>>) }

struct Keyframe<T> {
    time: Flicks,                       // relatif au début du clip
    value: T,
    easing: Easing,                     // Linear | Hold | EaseIn | EaseOut | EaseInOut | Bezier(x1, y1, x2, y2)
}
```

Les keyframes sont dans le modèle dès le départ, même si leur UI arrive plus tard : l'agent IA et le reframe en ont besoin.

**Texte et formes (V3).** Leur taille est en pixels de séquence (pas « ajustée au cadre » comme un
média) ; la position du clip est celle du centre du bloc. Les couleurs sont des chaînes `#RRGGBB` ou
`#RRGGBBAA`. Les animations d'entrée et de sortie sont des keyframes normales (opacité, échelle,
position, `text_reveal`). `Project.fonts` liste les polices importées dans le projet (`ImportFonts`).
Ajouts compatibles (champs `serde(default)`, JSON de `Media` inchangé) : `format_version` reste 1.

**Sous-titres (V3).** Une page est un clip d'une piste `Caption` ; ses mots sont relatifs au début
du clip, comme les keyframes : `MoveClip`, `TrimClip` (le bord gauche d'un clip dessiné recule
librement), `SplitClip` les gardent à leur place sur la timeline (une coupe répartit les mots selon
leur début). Trois niveaux de style : piste → page → mot, chacun réinitialisable. Le rendu (viewer
et export) calcule l'état de chaque mot à l'instant t (`captions::page_frame`) ; exports SRT, VTT,
ASS (`subtitles`). Ajouts compatibles : `format_version` reste 1.

**Fondus, transitions, vitesse et recadrage (V4).** Un fondu multiplie l'opacité (vidéo) ou le
gain (audio) évalués aux keyframes ; il raccourcit avec le clip (rognage, coupe : le fondu
d'entrée reste à gauche, celui de sortie à droite). Une transition est posée SUR une coupe, sans
chevauchement : elle lit la matière au-delà du point de sortie du clip de gauche et avant le
point d'entrée du clip de droite ; sans matière, `AddTransition` est refusée
(`NotEnoughMaterial { available }`, la plus longue durée possible) et l'UI propose de raccourcir.
En fin de transaction, une transition dont la coupe a disparu est retirée, une transition devenue
trop longue (rognage) est raccourcie. Une coupe garde la transition sur la moitié droite.
La vitesse ne s'applique qu'aux clips de fichiers : le média lu à l'instant `t` du clip est
`source_in + ∫₀ᵗ vitesse` (inversé : `source_in + span − ∫₀ᵗ`), calcul dérivé en `f64` arrondi au
flick ; rien n'est stocké en flottant. `source_in` reste le début de la matière lue ; `span` =
matière couverte. Changer la vitesse garde la matière (la durée change, ripple ou non). Un
arrêt sur image est un clip `Speed::Freeze` (une image, sans son). Le recadrage est en fractions
de l'image (indépendant du fichier, du proxy et du format). Ajouts compatibles (champs
`serde(default)`, testé) : `format_version` reste 1.

### Réglages de séquence par défaut

- Plusieurs séquences par projet (V1) : onglets de compositions au-dessus de la timeline. Les commandes de clips, pistes, marqueurs et réglages visent la séquence ACTIVE ; en changer passe par `SetActiveSequence` (le journal doit pouvoir rejouer ce changement).
- Tant que la séquence est vide, ses réglages (résolution, fps) sont pris sur le premier clip vidéo ajouté. C'est le réglage par défaut. L'utilisateur peut le désactiver ou fixer les réglages à la main à tout moment.
- Un clip dont la cadence ou la résolution diffère de la séquence est adapté automatiquement (mise à l'échelle « Ajuster », conversion de cadence par frame la plus proche), avec un petit badge sur le clip.
- **Verrouillé mais modifiable à tout moment** (V1) : rien ne change le format dans le dos de l'utilisateur (le choix automatique est annoncé par un toast), mais `SetSequenceSettings` change taille et cadence d'une séquence montée, en UNE transaction :
  - **taille ou ratio** : `ConformStrategy` dit comment l'ancien cadre entre dans le nouveau. `Fit` (défaut) : tout l'ancien cadre reste visible ; `Fill` : il couvre le nouveau (bords recadrés) ; `KeepPixelSize` : chaque clip garde sa taille en pixels, centré. Avec `f` le facteur de l'ancien cadre dans le nouveau (min des ratios, max, ou 1), chaque clip vidéo reçoit `échelle × f × fit_avant / fit_après` et `position × f` (corrigée de l'ancre), keyframes compris : l'image d'ensemble est mise à l'échelle comme un tout ;
  - **cadence** : chaque début et fin de clip garde sa position en temps puis va à l'image la plus proche de la nouvelle grille (fonction monotone : aucun chevauchement créé) ; `source_in` suit le début (même image au même instant), sans dépasser la fin du média ; marqueurs alignés aussi. `moved_cuts` compte les coupes qui bougent (annoncé par le dialogue) ;
  - une piste verrouillée qui devrait changer fait refuser la transaction (`TrackLocked`) : le verrou n'a pas d'exception.

### Invariants (vérifiés après chaque transaction)

- Sur une piste, clips triés et sans chevauchement.
- `source_in + span` ≤ durée de l'asset, `span` = matière lue selon la vitesse (sauf images fixes) ; un arrêt sur image montre une image qui existe.
- `duration` > 0.
- Identifiants uniques (UUID v7 ou ULID), tous types confondus (plages des médias comprises).
- La séquence active existe ; les plages d'un média sont triées, non vides, dans le média, une seule `marked`.
- Les clips d'un même `link` bougent et se coupent ensemble, sauf commande explicite de déliaison.
- Pas de modification d'une piste verrouillée (clips et transitions).
- V4 : `fade_in + fade_out ≤ duration` ; vitesse entre 0,1 et 10, rampe triée d'au moins deux points, réservée aux clips de fichiers ; recadrage dans [0, 1] avec au moins 1 % d'image visible ; bordure et ombre valides.
- V4 : une transition relie deux clips voisins de sa piste (`from` finit où `to` commence), une seule par coupe, type permis sur la piste (audio : fondu enchaîné seulement ; sous-titres : aucune), durée tenue par la matière des deux clips et par leurs autres transitions.

## Commandes

Toute modification passe par `dispatch(Transaction)`. Commandes v0 :

| Commande | Paramètres | Notes |
| --- | --- | --- |
| `ImportMedia` | `paths` | Déclenche probe, proxy et waveform en arrière-plan |
| `AddClip` | `asset`, `track`, `at`, `source_in?`, `duration?` | Crée aussi le clip audio lié si la source en a |
| `MoveClip` | `clip`, `track?`, `at` | Respecte `link` |
| `TrimClip` | `clip`, `edge` (Start, End), `delta`, `ripple` | |
| `SplitClip` | `clip`, `at` | Coupe aussi les clips liés |
| `DeleteClips` | `clips`, `ripple` | |
| `RippleDeleteRange` | `tracks`, `start`, `end` | Base de la suppression des silences |
| `SetClipEnabled` | `clips`, `enabled` | |
| `SetClipProp` | `clip`, `prop`, `value` | `prop` typé : `VolumeDb`, `Opacity`, `Position`, `Scale`, `Rotation`, `Anchor`, `TextReveal` (V3, texte seulement) |
| `SetKeyframe` | `clip`, `prop`, `time`, `value`, `easing?` | Passe la propriété en `Keyframed` si besoin |
| `RemoveKeyframe` | `clip`, `prop`, `time` | |
| `AddTrack` / `RemoveTrack` | `kind`, `index?` / `track` | |
| `SetTrackState` | `track`, `muted?`, `locked?`, `name?` | |
| `SetSequenceSettings` | `width?`, `height?`, `fps?`, `auto_settings?`, `conform?` | V1 : `conform` = `ConformStrategy` (`fit`, `fill`, `keep_pixel_size`), cadence réalignée |
| `CreateSequence` / `RenameSequence` / `DuplicateSequence` / `SetActiveSequence` | `id`, `name`, réglages ? / `sequence`, `name` / `sequence`, `new_id`, `name?` / `sequence` | V1. La séquence créée ou copiée devient active ; ids de la copie dérivés `<new_id>.<ancien id>` |
| `SetMediaRange` / `RemoveMediaRange` | `media`, `id`, `kind`, `start`, `end`, `label?` / `media`, `id` | V1 (dérush) : favori, rejet, points I/O (une plage `marked` par média) |
| `LinkClips` / `UnlinkClips` | `clips` | |
| `AddMarker` / `UpdateMarker` / `RemoveMarker` | `marker` ou ses champs | Affichés sur la règle de la timeline |
| `AddTextClip` | `id`, `track`, `at`, `duration?`, `text`, `style?` (patch), `position?`, `mode?` | V3. Sur une piste vidéo, centré sur `position` |
| `SetTextContent` | `clip`, `text` | V3. Le style et l'animation restent |
| `SetTextStyle` | `clips`, `style` (patch : champs omis inchangés) | V3 |
| `AddShapeClip` | `id`, `track`, `at`, `duration?`, `kind`, `props?` (patch), `position?`, `mode?` | V3 |
| `SetShapeProps` | `clips`, `props` (patch) | V3 |
| `ImportFonts` | `paths` | V3. Polices TTF/OTF utilisables par les textes du projet |
| `AddCaptions` | `track`, `style?`, `pages` (`id`, `start?`, `end?`, `words` en temps de timeline) | V3. Sur une piste `caption` |
| `SetCaptionText` | `clip`, `text` | V3. Mots inchangés : mêmes temps ; ajoutés : au prorata des caractères |
| `SplitCaption` / `MergeCaptions` | `clip`, `word`, `new_id` / `clips` | V3 |
| `SetCaptionStyle` | `tracks`, `clips`, `style?`, `patch?`, `reset` | V3. Niveau piste (style de la bibliothèque) et page |
| `SetCaptionWordStyle` | `clip`, `words`, `style` (`color`, `scale`, `emoji`), `reset` | V3 |
| `CreateCaptionStyle` / `UpdateCaptionStyle` | `id`, `name`, `based_on?`, `patch?` / `id`, `name?`, `patch?`, `reset` | V3. Bibliothèque du projet |
| `SetClipFade` | `clips`, `fade_in?`, `fade_out?` (`duration`, `curve?`) | V4. Omis : inchangé ; durée 0 : retiré. « Fondu de 1 s à la fin de la musique » = une commande |
| `AddTransition` | `id`, `clip` (à gauche de la coupe), `kind`, `duration?` (0,5 s), `direction?`, `easing?`, `with_audio?` | V4. Remplace celle de la coupe ; le son lié reçoit un fondu enchaîné `<id>.a<n>` ; sans matière : `NotEnoughMaterial` |
| `RemoveTransition` / `SetTransitionParams` | `transitions` / `transition`, `kind?`, `duration?`, `direction?`, `easing?` | V4. Les fondus enchaînés audio suivent |
| `SetClipSpeed` / `SetSpeedRamp` | `clips`, `rate` / `preset?` ou `points?` (position 0-1, vitesse), `ripple` | V4. Même matière, durée recalculée ; préréglages Montage, Héros, Balle, Saut, Flash |
| `ReverseClip` / `FreezeFrame` | `clips`, `reversed` / `clip`, `at`, `new_id`, `duration?` (3 s) | V4. L'arrêt sur image coupe le clip et décale la suite (insertion) |
| `SetCrop` / `SetPipStyle` | `clips`, `crop` (patch) / `clips`, `border?`, `shadow?` (patchs) | V4. Positions rapides d'incrustation = `SetClipProp` (échelle, position) |
| `SetSequenceSettings` (ajout) | `micro_fades?` | V4. Micro-fondus anti-clic |

Chaque commande est une struct Rust avec `serde`, `schemars::JsonSchema` et `specta::Type`. Les doc comments Rust deviennent les descriptions du schéma : ils doivent être rédigés en anglais pour être compris par un LLM (unités, exemples).

**Déterminisme.** Une commande appliquée deux fois au même état, sur n'importe quelle machine, donne exactement le même résultat. Conséquences :
- Les identifiants des objets créés sont générés **avant** le dispatch et inclus dans la commande (`AddClip { id, … }`), jamais dans `apply`.
- Pas d'horloge, pas d'aléatoire, pas d'accès disque dans `apply`.
- Les commandes référencent les médias par `MediaId`, jamais par chemin. Seule `ImportMedia` porte des chemins, et elle fixe l'`id` de chaque média.
- Le résultat du probe est ajouté au projet par une commande dédiée (`SetMediaInfo`), pour que `apply` n'ait jamais à lire un fichier.

Erreurs : `CommandError` typé (clip introuvable, chevauchement, piste verrouillée, hors limites…) avec un `code` stable et des paramètres, que l'UI traduit (FR/EN), et un message anglais pour les logs et le LLM.

### Requêtes en lecture seule

Pour l'UI et l'IA : `GetSequenceSummary`, `GetClip`, `GetClipsInRange`, `FindClips(filtre)`, `GetSelection`, `GetPlayhead`, `GetTranscript(asset, range?)`, `GetSilences(asset, params)`.

## Transactions et undo

- `apply(state, command) -> Result<State, CommandError>` est une fonction pure. Les effets (tâches à lancer) sont renvoyés à part, jamais exécutés dans `core`.
- `Transaction { label, origin: User | Ai | Plugin, commands: Vec<Command> }` est appliquée de manière atomique (tout ou rien) et crée **une seule** entrée d'historique.
- Historique = pile de snapshots `im` (partage structurel). Limite configurable (200 par défaut).
- Undo et redo = changement de snapshot.
- Les gestes continus (glisser un clip, scrubber une valeur) sont regroupés en une transaction à la fin du geste.

## Prévisualisation (dry-run)

`preview(transaction) -> Result<PreviewDiff, CommandError>` applique la transaction sur une copie, sans toucher l'historique, et renvoie le diff : clips ajoutés, supprimés, modifiés, durée gagnée ou perdue, plages de médias changées et réglages de séquence changés (V1). L'UI l'affiche en surimpression avant validation. Indispensable pour toutes les fonctions IA.

## Sauvegarde

- JSON lisible avec `format_version` pour les migrations futures. Extension provisoire.
- Sauvegarde automatique toutes les 30 s (réglable) et à chaque fermeture. Écriture atomique (fichier temporaire puis renommage).
- Les données lourdes (proxys, waveforms, transcripts, VAD) vont dans un dossier de cache, indexées par empreinte du média, pas dans le JSON.
- Média introuvable à l'ouverture : clip marqué hors ligne, projet ouvert quand même, bouton « Localiser ».
- Journal des transactions : chaque transaction appliquée est ajoutée à un fichier `history.jsonl` à côté du projet (id, horodatage, origine, label, commandes, id du snapshot parent). Il sert à la récupération après crash dès le POC, et au versioning et à la collaboration ensuite (09).
- Récupération après crash : au lancement, si le journal contient des transactions plus récentes que la dernière sauvegarde, proposer de les rejouer.

## Anticiper l'après-POC

Rien de ceci n'est implémenté dans le POC, mais le code ne doit pas l'empêcher :

| Plus tard | Ce que le POC doit respecter |
| --- | --- |
| Composants, texte, formes (08) | `Clip.source` est un enum. Le rendu passe par une fonction « rendre la source d'un clip à l'instant t » qui pourra accueillir d'autres types de sources |
| Propriétés animables génériques (08) | Les propriétés sont adressées par un chemin typé (`PropPath`), pas par des champs codés en dur partout dans l'UI |
| Formats multiples et contraintes (08) | `Transform` est isolé dans sa propre struct pour pouvoir y ajouter des contraintes et des surcharges par format |
| Review et commentaires (09) | Les marqueurs ont un auteur et un état « résolu » |
| Versioning (09) | Journal des transactions persisté, snapshots identifiés |
| Collaboration (09) | Commandes déterministes, sérialisables, rejouables sur une autre machine, ids générés avant dispatch |
| Plugins | Toute action passe par `dispatch`, schéma JSON public des commandes |
| Motion design et 3D (10) | Compositing en espace linéaire, alpha prémultiplié, textures intermédiaires `Rgba16Float`. Matrices 4×4 dans le renderer, même en 2D. Texte, formes, compositions imbriquées et scènes 3D arriveront comme nouveaux variants de `ClipSource` |

## Critères d'acceptation

- Tests unitaires pour chaque commande : cas nominal et chaque violation d'invariant.
- Test de propriétés (`proptest`) : une suite aléatoire de commandes ne viole jamais les invariants, et annuler tout ramène à l'état initial.
- `schema/commands.json` est généré à la compilation et versionné.
- Les types TypeScript sont générés et utilisés tels quels par le frontend.
- Sauvegarder puis rouvrir un projet donne un état strictement identique (test aller-retour).
- Rejouer `history.jsonl` depuis un projet vide redonne exactement l'état final (test de déterminisme).
