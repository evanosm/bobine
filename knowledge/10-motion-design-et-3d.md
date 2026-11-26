# 10. Motion design et 3D (après le POC)

Statut : vision et pré-spécification. Rien n'est implémenté dans le POC, mais quelques choix du POC
doivent déjà le permettre (voir « Ce que le POC doit anticiper »).

## Objectif

Faire de l'éditeur un outil **tout-en-un** : monter, animer et intégrer de la 3D dans la même app,
la même timeline et le même projet, sans aller-retour vers un logiciel de motion ou de 3D. Le motion
design est intégré à cette app, pas confié à une app séparée de la suite.

Ce n'est **pas** un After Effects ni un Blender allégé. La règle : couvrir les 80 % de besoins
de motion et de 3D des créateurs vidéo (titres animés, habillage, logos, infographies, produits 3D,
mockups), avec la simplicité d'un éditeur de montage. Ce qui dépasse ce cadre (modélisation,
simulation, rendu photoréaliste) reste dans les outils spécialisés, qu'on importe.

## Principes

- **Une seule timeline.** Texte, formes, compositions imbriquées et scènes 3D sont des clips comme
  les autres. Pas de mode motion séparé, pas de deuxième app.
- **Préréglages d'abord, keyframes ensuite, courbes en dernier.** Trois niveaux de profondeur :
  1. Préréglages et comportements : glisser « Entrée : glisse + fondu » sur un clip, ou « Flotter »
     sur un logo. Aucun keyframe visible.
  2. Keyframes dans l'Inspector (déjà au POC).
  3. Éditeur de courbes et chemins de mouvement, dans la section Avancé.
- **Comportements plutôt qu'expressions.** Un comportement (flotter, tremblement, rebond, rotation
  continue, suivre un autre calque, réagir à l'audio) est un paramètre animé procédural, réglable et
  sans code. Pas de langage d'expressions au départ : trop complexe pour l'utilisateur et pour le
  déterminisme. Les comportements sont des données, donc l'IA et les plugins peuvent les poser.
- **Manipulation directe dans le viewer.** Poignées de transform, chemin de mouvement éditable,
  gizmo 3D. Le viewer devient un canvas, comme dans Figma.
- **L'IA anime aussi.** Tout passe par `dispatch` : « fais entrer le titre en rebondissant depuis
  la gauche », « fais tourner le produit 3D lentement pendant tout le clip ».
- **Léger, mesuré.** Chaque brique (moteur vectoriel, texte, 3D) est chargée à la première
  utilisation, pas au démarrage. Budgets dans « Légèreté » ci-dessous.

## Motion design

### Calques et sources

- **Texte** : mise en forme riche, polices système et importées, tokens du brand kit (`08`).
  Animateurs par caractère, mot ou ligne (décalage, opacité, échelle, flou, avec un délai en cascade).
  **Avancé par V3** (knowledge/12) : clips texte (`ClipSource::Text`) avec style complet, polices
  système, importées et OFL embarquées, révélation par mot ou par lettre (fondu, pop, glisse,
  machine à écrire) pilotée par une propriété animable `text_reveal`. Restent : animateurs par
  ligne, flou, tokens du brand kit.
- **Formes vectorielles** : rectangle, ellipse, polygone, étoile, tracé libre à la plume. Remplissage,
  contour, dégradés, coins arrondis, tracé animé (trim path, pour les effets de dessin progressif).
  **Avancé par V3** : rectangle à coins arrondis, ellipse, ligne et flèche (`ClipSource::Shape`),
  remplissage (couleur ou dégradé), contour. Restent : polygone, étoile, plume, trim path.
- **Import vectoriel** : SVG (calques conservés), puis Lottie en import et en export. **V3** : un SVG
  s'importe comme une image (rastérisé par `resvg`, sans le texte SVG ni les calques séparés).
- **Compositions imbriquées** (précomps) : une séquence peut servir de source à un clip. C'est
  aussi la base des composants de `08`.
- **Nulls et parentage** : un calque suit les transformations d'un parent.

### Animation

- Keyframes sur toute propriété adressée par `PropPath` (`02`), easing par keyframe (déjà dans le modèle).
- Éditeur de courbes (vitesse et valeur), chemins de mouvement en courbe de Bézier dans le viewer.
- Comportements (voir Principes), avec réglage de l'intensité et de la fréquence et une graine
  aléatoire fixe pour rester déterministe.
- Bibliothèque de préréglages d'animation (entrées, sorties, emphases) : un préréglage est un
  fichier JSON de keyframes et de comportements, partageable puis vendable (marketplace).
- Réaction à l'audio : une propriété suit l'amplitude ou une bande de fréquence d'une piste.

### Compositing et effets

- Masques (formes et tracés, avec contour progressif), caches de piste (alpha, luminance).
- Modes de fusion courants (normal, addition, produit, écran, incrustation).
- Effets GPU de base : flou gaussien et directionnel, ombre portée, lueur, contour, correction
  colorimétrique simple, clé chroma. Chaque effet est un shader wgpu, une propriété animable par réglage.
- Flou de mouvement : sur les calques animés, par sur-échantillonnage temporel, réglable (désactivé
  en preview si la charge est trop forte).

## 3D

### Périmètre

On **intègre** de la 3D, on n'en **crée** pas : pas de modélisation, de sculpture ni de rig.

- **Import** : glTF / GLB en priorité (format ouvert, PBR, animations incluses), puis OBJ et USDZ.
  FBX : pas de SDK propriétaire dans l'app, conversion vers glTF conseillée (ou via un outil
  externe) à étudier.
- **Animations du fichier** : les animations glTF (squelettes, morph targets, transformations) se
  jouent sur la timeline et se découpent, se ralentissent et se bouclent comme un clip.
- **Scène** : un clip 3D contient une scène avec caméra, lumières et objets. Déposer un `.glb` dans
  le viewer crée la scène avec une caméra cadrée automatiquement et un éclairage studio par défaut.
- **Caméra** : orbite, travelling, focale, profondeur de champ, toutes animables. Préréglages de
  mouvement de caméra (tourner autour, rapprochement lent, présentation produit).
- **Matériaux** : ceux du fichier, avec réglages simples (couleur, rugosité, métal, émission).
  Remplacement d'une texture par une image ou une **vidéo de la timeline** (écran d'un téléphone 3D
  qui joue un clip : cas mockup très demandé).
- **Éclairage** : lumière d'environnement HDRI (quelques HDRI légers fournis), directionnelle,
  ponctuelle, ombres simples.
- **Texte et logos 3D** : extrusion d'un texte ou d'un SVG, avec biseau. Arrive après l'import.
- **Calques 2,5D** : tout calque 2D (vidéo, texte, forme) peut recevoir une position Z et une rotation
  X/Y, et partager la caméra d'une scène. C'est la passerelle la plus utile entre motion et 3D.

### Hors périmètre 3D

Modélisation, physique et particules 3D avancées, path tracing, simulation de fluides, rig.
Le suivi de caméra (match moving) pour incruster de la 3D dans une vidéo est une piste IA, à
étudier après le reste.

## Export lié au motion

- Export avec canal alpha : ProRes 4444 (encodeur natif FFmpeg, compatible LGPL), séquence PNG,
  WebM VP9 avec alpha.
- Export Lottie d'une composition vectorielle (pour le web et les apps).
- Export d'une seule composition ou d'un composant, pas seulement de la séquence.

## Stack envisagée (à valider par des spikes)

| Besoin | Piste | Pourquoi |
| --- | --- | --- |
| Rendu vectoriel | **V3 : `vello_cpu`** (Vello sur le CPU) ; `vello` (GPU, wgpu 30) reste possible | Spike de V3 (`docs/milestones/V3.md`) : mêmes pixels au viewer et à l'export quelle que soit la carte graphique, 5 à 7 ms pour 4 mots animés en 1080×1920 |
| Import SVG | `usvg` / `resvg` (V3, sans texte SVG) | Parsing et rendu SVG en Rust pur |
| Lottie | `velato` (sur vello) | Même pile que le vectoriel |
| Mise en forme du texte | **V3 : `parley`** (HarfRust) | Tranché par le spike de V3 : contours vectoriels nets à toutes les tailles, polices système, bidi |
| Import glTF | `gltf` | Crate de référence, Rust pur |
| Rendu 3D | Renderer PBR minimal maison sur wgpu | Un moteur complet (Bevy, etc.) est trop lourd et impose sa boucle ; on n'a besoin que d'afficher des scènes importées |
| Effets | Shaders WGSL dans `render` | Un seul pipeline GPU pour tout |

Nouvelle crate probable : `crates/scene` (calques, parentage, comportements, scène 3D), qui produit
une liste de choses à dessiner pour `render`. `core` reste sans GPU.

## Légèreté

- Installeur : la motion et la 3D ne doivent pas ajouter plus de 20 Mo (HDRI et préréglages compris).
- RAM au repos, projet vide : inchangée (budget de `01`). Les pipelines vectoriel et 3D ne sont créés
  qu'à la première utilisation.
- Lecture : une séquence 1080p avec 10 calques de texte et de formes animés et un modèle glTF de
  100 k triangles à 60 fps en preview, sur la machine modeste (voir `01`).
- Le rendu final peut être plus lent que la preview (flou de mouvement, ombres de qualité), jamais
  l'inverse.

## Commandes à prévoir

`AddTextClip`, `SetTextContent`, `SetTextStyle`, `AddShapeClip` (faites en V3, avec `SetShapeProps`
et `ImportFonts`), `SetShapePath`, `AddEffect`,
`RemoveEffect`, `SetEffectParam`, `AddMask`, `SetBlendMode`, `SetParent`, `AddBehavior`,
`RemoveBehavior`, `ApplyAnimationPreset`, `NestClips` (créer une composition imbriquée),
`ImportScene3D`, `SetCamera3D`, `AddLight3D`, `SetMaterialParam`, `SetLayer3D` (passage en 2,5D).
Toutes passent par `dispatch` et sont annulables. Les ids secondaires suivent la règle de `02`.

## Ordre de livraison proposé

Après le POC (voir `07`, section « Après le POC ») :

1. **Motion 1** : texte, formes, compositions imbriquées, parentage, préréglages d'animation,
   manipulation directe dans le viewer. Va avec les composants de `08`. V3 (knowledge/12) en livre
   une partie : texte, formes simples, préréglages d'entrée et de sortie, poignées du viewer.
2. **Motion 2** : éditeur de courbes, comportements, masques, modes de fusion, effets de base,
   export alpha.
3. **3D 1** : import glTF, scène avec caméra et éclairage par défaut, animations du fichier,
   texture vidéo (mockups), calques 2,5D.
4. **Motion 3 et 3D 2** : Lottie, réaction à l'audio, flou de mouvement, texte et logos 3D extrudés,
   profondeur de champ.

## Ce que le POC doit anticiper

Repris dans le tableau « Anticiper l'après-POC » de `02` :

- **Compositing en espace linéaire, alpha prémultiplié, textures intermédiaires en `Rgba16Float`**
  (M2). Les fondus, les flous et la 3D sont faux en sRGB 8 bits, et changer ça plus tard touche
  tout le renderer. Si le budget 4K60 ne tient pas sur la machine modeste, repli en `Rgba8` pour la
  preview seulement, le rendu final restant en flottant.
- **Matrices 4×4 dans le renderer**, même pour la 2D : passer en 2,5D sera un ajout, pas une réécriture.
- **Le rendu d'un clip passe par « rendre la source à l'instant t »** (déjà dans `02`) : texte,
  formes, compositions et scènes 3D seront de nouveaux variants de `ClipSource`.
- Une composition imbriquée sera une `Sequence` utilisée comme source : prévoir l'invariant « pas
  de cycle » (une séquence ne peut pas se contenir elle-même) dès que ce variant arrive.

## Questions ouvertes

- Éditeur de composition imbriquée : dans un onglet de timeline, ou en « entrant » dans le clip ?
- Langage d'expressions un jour (pour les utilisateurs avancés), ou seulement des comportements
  et des plugins ?
- USDZ et FBX : la demande justifie-t-elle le coût ?
- Particules 2D (confettis, étincelles) : comportement simple ou système dédié ?
