# Recherche UX 2 : motion design et design d'interface, pour la refonte de Bobine

Date : 2026-11-19. Méthode : recherche web (résumés de sources, peu de lecture de pages complètes). Fiabilité : les faits sur Figma Motion, Rive, After Effects, Remotion, Canva, Jitter viennent de docs ou de presse ; les points marqués (non vérifié) sont à confirmer. Fable et Linearity Move : aucune source trouvée dans cette passe, donc rien n'en est tiré. Motion Canvas : rien trouvé non plus, donc je m'appuie sur Remotion pour le côté « vidéo = code paramétré ».

## 0. Ce qui a changé fin 2026

- **Figma Motion** est sorti en bêta ouverte le 24 juin 2026 (Config 2026) : timeline à keyframes dans Figma Design, préréglages d'animation, easings et springs, composants animés réutilisables, variables de motion, agent qui pose de vraies keyframes éditables, export CSS / JSON / React / MP4 / WebM / SVG animé / GIF / Lottie. Smart Animate reste pour les transitions écran à écran ; Motion pour l'animation dans le temps d'un cadre.
  - [alternativeto](https://alternativeto.net/news/2026/6/figma-launches-a-new-integrated-motion-design-tool-alongside-code-layers-and-new-ai-features/), [designcompass](https://designcompass.org/en/2026/06/26/figma-motion-config-2026/), [cmswire](https://www.cmswire.com/digital-experience/figma-launches-code-layers-motion-at-config-2026/), [aide Figma : ressorts personnalisés](https://help.figma.com/hc/en-us/articles/41414048690839), [aide : easings en variables](https://help.figma.com/hc/en-us/articles/41238219562007), [forum : springs physiques](https://forum.figma.com/product-updates-3/new-figma-motion-updates-physics-based-springs-style-and-lottie-export-previews-59976), [API plugin Motion](https://developers.figma.com/docs/plugins/api/Motion/)
- **Rive** remplace les « inputs » de state machine par du **data binding** (view models, instances, liaisons, convertisseurs) : [doc](https://rive.app/docs/editor/data-binding/overview), [guide de migration](https://rive.app/docs/editor/data-binding/migration-guide), [blog](https://rive.app/blog/data-binding-in-rive-a-shared-language-for-designers-and-developers).
- **Spline** a ajouté une vraie timeline à keyframes (bêta sept. 2025) à côté de son système états + événements : [blog](https://blog.spline.design/introducing-3d-timeline-animation), [doc états](https://docs.spline.design/interaction-states-events-and-actions/how-state-based-animation-works.md).

## 1. Patterns à transposer dans Bobine (22)

Format : source, pourquoi, comment (mapping sur le code existant de Bobine).

### A. Keyframes, easing, springs

1. **Presets d'animation d'abord, keyframes ensuite (« preset puis affiner »).**
   Source : Figma Motion (presets + agent qui génère des keyframes éditables), Jitter (presets déplacer, fondu, échelle, masque, flou ; texte par ligne, mot, lettre) : [Jitter aide](https://help.jitter.video/en/articles/12089209-what-is-jitter).
   Pourquoi : le novice ne voit jamais un graphe, mais le preset reste éditable, donc pas de cul-de-sac.
   Comment : un preset d'entrée/sortie est TOUJOURS matérialisé en keyframes sur la timeline du clip (déjà le cas en V3). Ajouter un bouton « Détacher en keyframes » explicite et un badge « preset » sur les lignes de propriété tant qu'elles ne sont pas modifiées à la main.

2. **Ressort défini par une seule valeur « rebond » (0 à 1) plus durée, pas par masse/raideur/amortissement.**
   Source : Figma Motion (champ Bounce normalisé, `physicalSpringToNormalized`) ; le prototypage Figma classique expose Stiffness/Damping/Mass dans une modale et laisse glisser le graphe : [aide prototypage](https://help.figma.com/hc/en-us/articles/360051748654-Prototype-easing-and-spring-animations).
   Pourquoi : deux curseurs compréhensibles couvrent 95 % des besoins ; la physique brute reste dans un mode avancé.
   Comment : `Easing::Spring` garde ses paramètres physiques dans le modèle, mais le popover d'easing n'expose que « Rebond » et « Durée perçue » ; un lien « Avancé » ouvre raideur, amortissement, masse. Afficher la courbe résultante ET l'aperçu d'une bille (déjà en V5), avec la durée de stabilisation calculée.

3. **Courbes et ressorts sauvegardables comme variables partagées.**
   Source : Figma (easing/timing en variables, réutilisables dans tout le système) : [aide](https://help.figma.com/hc/en-us/articles/41238219562007).
   Pourquoi : « le Bobine » de la marque doit avoir UNE signature de mouvement (ex. « Sec », « Doux », « Élastique »), réutilisée partout.
   Comment : la bibliothèque d'easings de l'utilisateur (V5) devient une section du brand kit (voir §2). Un clip référence l'easing par nom ; changer le nom-token change tous les clips qui le référencent.

4. **Presets d'easing nommés par intention, avec aperçu animé au survol.**
   Source : Jitter (Slow down, Accelerate, Elastic, Bounce, Overshoot) ; Figma (aperçu des presets avant application) ; Apple Motion (présets avec aperçu).
   Pourquoi : « Ease in out » ne dit rien à un novice ; « Rebondit » si.
   Comment : garder les 8 vignettes V5 mais afficher un mini-déplacement en boucle au survol (transform seulement). Les libellés décrivent l'effet, pas la formule.

5. **Intensité unique (« Léger / Normal / Fort ») sur un preset plutôt que dix paramètres.**
   Source : Jitter, Apple Motion (comportements avec paramètres minimaux), Cavalry (Behaviours composables) : [School of Motion](https://schoolofmotion.com/blog/getting-started-with-cavalry-5-things-every-beginner-should-know).
   Comment : déjà « intensité » en V5 ; étendre aux animations de texte et aux transitions, avec un « Plus… » qui révèle tout.

6. **Comportements au lieu de keyframes pour les mouvements répétitifs ou « vivants ».**
   Source : Apple Motion (Basic Motion / Parameter / Simulation behaviors, Sequence Replicator qui décale sans keyframes) : [guide Motion](https://support.apple.com/guide/motion/motn1531fca0/mac) ; Cavalry (Behaviours Oscillator, Noise, Stagger, Fall-off).
   Pourquoi : un comportement est paramétrique, retimable et ne pollue pas la timeline.
   Comment : V7 a déjà rotation continue / flotter / dépassement en effets de catégorie `behavior`. Ajouter « Décalage » (stagger) comme comportement de texte : par caractère, mot, ligne, avec fall-off (début, centre, fin). Ce décalage est le levier numéro un des animations de texte en motion design.

7. **Animer une propriété par « avant / après » (smart animate) entre deux états d'un clip.**
   Source : Figma Smart Animate : [aide Smart Animate](https://help.figma.com/hc/en-us/articles/360051748654) (même famille d'articles) et la distinction Smart Animate vs Motion (voir [issoh](https://www.issoh.co.jp/tech/details/12722/)).
   Pourquoi : le novice pense « il est ici, puis là », pas « keyframe sur position à t = 12 f ».
   Comment : sur un clip, deux boutons « État de début » / « État de fin » : on pose le transform voulu dans le viewer, Bobine crée les deux keyframes (auto-key existe) et propose un easing. Les propriétés non modifiées ne sont pas animées.

8. **Timeline d'animation en lignes de propriétés repliables sous le clip, avec bascule « courbes ».**
   Source : After Effects (Graph Editor), Figma Motion (timeline dans le canevas), Cavalry (courbes pilotées par un Behaviour visibles dans le Graph Editor, loop avec offset) : [Cavalry 2.0](https://medium.com/cavalry-animation/cavalry-2-0-sweating-the-small-stuff-3fb5fe862211).
   Comment : déjà en V5. À ajouter : aperçu en lecture seule de la courbe d'un comportement (rotation, flotter) dans l'éditeur de courbe, comme Cavalry, pour que les comportements ne soient pas une boîte noire. Option « boucle avec décalage ».

### B. Composants, instances, overrides

9. **Propriétés essentielles : exposer 5 à 8 réglages d'un composant, masquer le reste.**
   Source : After Effects, Essential Properties / Master Properties et Essential Graphics (panneau d'un modèle, on édite sans ouvrir la composition imbriquée) : [aide Adobe](https://helpx.adobe.com/after-effects/using/master-properties.html), [School of Motion](https://www.schoolofmotion.com/blog/master-properties-after-effects). Mise en garde d'Adobe : toutes les propriétés ne sont pas exposables.
   Pourquoi : c'est exactement le modèle « composant avec interface publique » ; l'instance n'affiche que ce que l'auteur a exposé.
   Comment : un composant Bobine déclare `exposed: [{label, path, type, default}]`. L'Inspector d'une instance ne montre QUE ces champs (texte, couleur, logo, durée…) avec un lien « Ouvrir le composant ».

10. **Instances avec overrides visibles et « Rétablir ».**
    Source : Figma (composants, instances, pastille de propriété modifiée), Framer (variantes) et Rive (view model instance).
    Comment : le clip-instance stocke `component_ref + overrides` (diff seulement). Un point coloré marque chaque champ modifié, clic droit « Rétablir la valeur du composant ». Modifier le composant maître se propage aux instances, sauf aux champs surchargés.

11. **Variantes de composant (propriété × valeur) plutôt que dix composants.**
    Source : Figma components/variants ; Rive (enum dans le view model) ; Spline (états).
    Comment : variantes typiques : `Position = bas-gauche | bas-centre | haut`, `Style = plein | contour`, `Animation = glisse | fondu | rebond`. L'Inspector affiche des menus segmentés ; changer une variante rejoue l'aperçu.

12. **Animation INCLUSE dans le composant (entrée, maintien, sortie) avec sections de temps protégées.**
    Source : After Effects, Responsive Design – Time (intro et outro verrouillés, le milieu s'étire) : [aide Adobe](https://helpx.adobe.com/sea/after-effects/using/responsive-design.html) ; Figma Motion (composants animés réutilisables).
    Pourquoi : un lower third dure 3 s ou 8 s selon le texte ; l'entrée et la sortie ne doivent pas être étirées.
    Comment : un composant a trois segments : `in` (durée fixe), `hold` (élastique), `out` (durée fixe). Étirer l'instance n'étire que `hold`. Les keyframes sont relatives au début de segment (comme les mots de sous-titres, déjà relatifs au clip).

13. **Data binding : un « view model » par composant, alimenté par n'importe quoi.**
    Source : Rive (view models, instances, convertisseurs, valeurs pilotées par l'éditeur, le code ou un script) : [doc](https://rive.app/docs/editor/data-binding/overview) ; Remotion (props par défaut + props d'entrée fusionnées, schéma Zod, `calculateMetadata`) : [parametrized rendering](https://remotion.dev/docs/parametrized-rendering).
    Pourquoi : la même interface sert l'humain (Inspector), l'agent IA (commande) et les données (CSV, transcript).
    Comment : les champs exposés sont typés (texte, couleur, image, nombre, énumération, durée). L'API de commandes unique expose `SetComponentProp(instance, key, value)` ; l'agent et le MCP l'utilisent directement. Possibilité plus tard de lier un champ à une donnée (nom de l'intervenant lu dans le transcript).

### C. Layout et responsive

14. **Auto layout vidéo : empilement et espacement entre éléments qui se redimensionnent selon leur contenu.**
    Source : Figma auto layout (direction, espacement, padding, hug/fill) ; Figma ne sait pas encore lier direction/alignement aux variables : [forum](https://forum.figma.com/suggest-a-feature-11/feature-request-use-variables-to-control-auto-layout-settings-like-direction-alignment-hug-fill-41822) (lacune à ne pas copier).
    Pourquoi : un titre qui passe de 1 à 2 lignes doit pousser son sous-titre, et la barre de fond du lower third doit suivre la largeur du texte.
    Comment : un clip « groupe » peut avoir un mode `layout: stack(dir, gap, padding, align)`. Parley mesure déjà le texte : sa taille devient la taille « hug » du nœud, et le fond (forme) en « fill ». Un seul passage de layout avant le rendu, partagé lecteur / export.

15. **Contraintes d'ancrage (pin) aux bords et à la zone sûre, pas des positions absolues.**
    Source : Figma constraints (gauche/droite/centre/échelle), Framer ; Remotion (la composition lit largeur et hauteur).
    Comment : chaque calque peut être ancré `{bord ou zone sûre, décalage}`. En 9:16 la zone sûre est différente (interfaces TikTok/Reels en haut et en bas) : le preset de zone sûre appartient au format, pas au clip.

16. **Formats déclinés : variables de format (modes) plutôt que copies.**
    Source : Figma variable modes utilisés comme breakpoints (limite : le mode ne bascule pas tout seul) : [forum](https://forum.figma.com/suggest-a-feature-11/automatic-variable-mode-switching-for-true-responsive-previews-44209) ; Figma, variante qui s'insère à son point de rupture : [aide](https://figma-signup.helpjuice.com/design-a-site/create-a-responsive-component-that-automatically-adapts-to-each-breakpoint) ; Canva Magic Switch (taille, copie ou mise à jour, lots de formats cochés) : [aide Canva](https://www.canva.com/help/resize/).
    Pourquoi : Canva travaille sur la conception entière et sur une copie ; un montage vidéo n'est pas une page : il faut garder UN montage et des « sorties ».
    Comment : une séquence a une liste de `FormatMode` (16:9, 9:16, 1:1, 4:5). Les valeurs qui diffèrent par format sont des `overrides par mode` sur le clip (échelle, ancrage, taille de police, variante de composant). Le cadrage d'une vidéo source est un recadrage intelligent par mode (point d'intérêt, voir 17). Export : cocher plusieurs formats d'un coup, comme Magic Switch.

17. **Recadrage guidé par un point d'intérêt, animé.**
    Source : Canva Magic Resize / Magic Switch (recadrage automatique) ; `ConformStrategy` déjà dans Bobine.
    Comment : par clip et par format, un « point focal » en keyframes (l'agent peut le proposer via détection de visage ou du sujet : non vérifié côté faisabilité). Le cadrage 9:16 suit ce point.

18. **Aperçu simultané de tous les formats (vignettes) et bascule d'un clic.**
    Source : Figma (cadres côte à côte pour responsive), Canva (lot de formats).
    Comment : layout « Formats » : viewer principal + rangée de vignettes des autres modes en direct (rendu basse résolution). Un clic fait changer le mode d'édition. Marque « modifié manuellement » sur un format qui s'écarte de l'automatique.

### D. Tokens et brand kit

19. **Kit de marque en variables avec modes (clair/foncé, marque A/B).**
    Source : Figma variables et modes ; Jitter (brand kit : polices, couleurs, logos ; polices importées) : [Jitter modèles de marque](https://jitter.video/templates/brand) ; Hera (flux de motion avec brand kit) : [blog Hera](https://hera.video/blog/ai-motion-design-workflow-with-brand-kit).
    Comment : `BrandKit { colors{nom→valeur}, fonts{titre,corps,légende}, logos[], motion{easings, durées}, text_styles[] }` stocké dans le projet, éditable dans un panneau « Marque ». Tout champ couleur/police de l'Inspector propose d'abord les tokens (« Accent », « Titre »), puis une valeur libre.

20. **Un token au lieu d'une valeur : lien visible et rupture explicite.**
    Source : Figma (variable liée vs valeur détachée).
    Comment : un champ lié à un token affiche son nom comme une pastille ; « Détacher » le transforme en valeur. Changer le token dans le kit met à jour les clips, les styles de sous-titres JSON (V3) et les composants.

21. **Tokens de motion (durées et courbes de la marque), pas seulement couleurs et polices.**
    Source : Figma (variables d'easing et de timing) ; tokens `--dur-*` / `--ease-out` déjà dans l'UI de Bobine.
    Comment : `motion.fast = 150 ms`, `motion.base = 300 ms`, `motion.signature = spring(rebond 0,2)`. Les presets d'entrée/sortie les lisent, donc tout le montage prend « le mouvement de la marque ».

22. **Retour visuel immédiat : aperçu au survol, bille, mini-boucles, état « modifié ».**
    Source : Figma (aperçu des presets), Jitter (aperçu de modèles), Rive (essai direct).
    Comment : survol d'un preset ou d'une variante = aperçu sur le clip dans le viewer sans commit (comme la proposition IA : prévisualiser puis Appliquer). Échap annule. Mouvement : transform et opacity seulement, `prefers-reduced-motion` respecté.

## 2. Modèle proposé : composants + auto layout + tokens pour la vidéo

### 2.1 Les trois couches

```
BrandKit (tokens, par projet, importable/exportable)
  colors:  accent, texte, fond, ...
  fonts:   titre, corps, légende
  motion:  durées (fast/base/slow), easings nommés (signature, doux, sec)
  logos, styles de texte, styles de sous-titres (JSON V3)

Component (définition, dans le projet ou une bibliothèque)
  nœuds:   arbre de clips (texte, forme, image, groupe)  -> chaque nœud peut avoir un auto layout
  exposed: 5-8 propriétés publiques typées (texte, couleur, logo, durée, énumérations)
  variants: propriétés × valeurs (position, style, animation)
  timing:  segments in / hold / out (hold élastique)
  mode overrides: valeurs par FormatMode (16:9, 9:16, 1:1, 4:5)

Instance (dans la timeline)
  component_ref + overrides (diff) + variant + format overrides
```

Résolution d'une valeur : valeur d'instance > override du format > valeur du composant > token du kit > défaut. Un seul résolveur Rust (core), reflété par `project/*.ts` pour l'overlay, avec valeurs de référence communes testées (même règle que `ease` en V5 et `motion.rs` en V7).

### 2.2 Titre

- Composant `Titre` : nœud texte (police `fonts.titre`, couleur `colors.texte`) dans un groupe en auto layout vertical (gap `0,2 em`) avec un sous-titre optionnel.
- Exposés : `texte`, `sous-texte`, `couleur d'accent`, `animation` (enum : Révélation par mot, Glisse, Rebond).
- Animation incluse : `in` 400 ms (spring de la marque, décalage par mot via comportement stagger), `hold`, `out` 250 ms.
- Responsive : ancrage zone sûre ; en 9:16 la taille passe de `1 × base` à `1,4 × base` (override de mode), largeur max à 90 % de la zone sûre, Parley re-casse à la largeur réelle.

### 2.3 Lower third

- Composant `LowerThird` : groupe auto layout horizontal (padding `0,6 em`, gap `0,5 em`) avec [barre d'accent (forme, fill en hauteur)] + groupe vertical [Nom (hug), Fonction (hug)] + fond (forme, fill du groupe, coins arrondis tokenisés).
- Variantes : `Style = barre | carte | souligné`, `Alignement = gauche | droite`.
- Exposés : `nom`, `fonction`, `logo` (optionnel), `couleur`.
- Auto layout : la largeur de la carte = largeur du plus long des deux textes + padding, donc le fond suit un nom long sans retouche manuelle.
- Timing : `in` = barre qui s'étire puis textes en fondu décalé ; `hold` = durée élastique (le dérusheur l'étire pour couvrir la parole du sujet) ; `out` = sortie inversée. Étirer le clip ne touche pas l'entrée et la sortie (principe Responsive Design – Time d'After Effects).
- Format 9:16 : ancrage bas dans la zone sûre TikTok/Reels, largeur 92 %, empilement du logo au-dessus.

### 2.4 Sous-titre

- Les 8 styles JSON de V3 deviennent des composants `StyleSousTitre` avec auto layout (page = bloc texte, fond « boîte » en hug) et des tokens (`fonts.légende`, `colors.accent` pour le mot actif).
- Exposés : style (variante), position (bas / milieu), mot actif (couleur token), taille relative.
- Responsive : une taille par mode via l'échelle existante (`caption_scale`) + nombre de mots par page par mode (9:16 = pages plus courtes, 2 à 3 mots).
- Les pages et les mots restent relatifs au début du clip (invariant V3).

### 2.5 Format décliné (16:9 / 9:16 / 1:1)

1. Une séquence maîtresse + des `FormatMode` ; le format actif est un mode d'édition (onglet ou menu « Format » à côté des onglets de compositions).
2. Pour chaque clip vidéo : `ConformStrategy` + point focal par mode (keyframable).
3. Pour chaque instance de composant : overrides de mode (échelle, ancrage, variante). Les composants s'adaptent seuls via auto layout et ancres ; seuls les écarts voulus sont stockés.
4. Zone sûre et débords : indicateurs par format dans le viewer (déjà : zones sûres en V3).
5. Export : « Exporter tous les formats » (cases à cocher, comme les lots de Canva) vers un dossier, avec le même brand kit et la même loudness.
6. L'agent IA : « décline en 9:16 » = création du mode, propositions de point focal, vérification des collisions de texte, un seul Appliquer.

### 2.6 Impacts techniques (pour la suite, pas à implémenter ici)

- `ClipSource::Component { id, overrides }` (tagué en interne comme les autres sources) ; résolution des composants en clips « aplatis » AVANT le lecteur et l'export, donc aucun nouveau chemin de rendu.
- Commandes : `CreateComponent`, `InstantiateComponent`, `SetComponentProp`, `SetVariant`, `ResetOverride`, `SetFormatOverride`, `SetBrandToken`. Undo par la Command API existante.
- `format_version` 3 + `persist::migrate`.
- Piège de cohérence : une propriété liée à un token doit être référencée par nom stable ; renommer un token met à jour les références (comme les ids d'effets, uniques dans LEUR clip).

## 3. Anti-patterns

1. **Copier-coller des séquences par format** (Canva ancien Magic Resize « Copy & resize » seul) : les corrections ne se propagent plus. Garder UNE séquence et des modes.
2. **Magic Resize « boîte noire »** : un redimensionnement automatique sans prévisualisation ni overrides locaux frustre vite ; Canva signale d'ailleurs qu'il agit sur le design entier plutôt que sur des éléments ([source](https://www.canva.com/help/resize/)). Prévoir un résultat par défaut ET des corrections par mode.
3. **Tout exposer** : si un composant montre cinquante champs, il perd son intérêt (Adobe limite d'ailleurs les propriétés exposables). 5 à 8 champs, le reste « Ouvrir le composant ».
4. **Interface physique brute pour le novice** (masse, raideur, amortissement par défaut) : valeurs cachées derrière « Avancé ».
5. **Overrides invisibles** : si l'utilisateur ne voit pas qu'un champ diffère du composant, il croit que « le composant est cassé ». Pastille + Rétablir obligatoires.
6. **Variables qui ne pilotent pas la structure** : Figma n'a pas encore de variable pour direction/alignement d'auto layout ([forum](https://forum.figma.com/suggest-a-feature-11/feature-request-use-variables-to-control-auto-layout-settings-like-direction-alignment-hug-fill-41822)) ; prévoir d'emblée que les modes puissent changer les variantes et la mise en page.
7. **Un mode qui ne bascule pas tout seul** : dans Figma, le mode de variable reste fixé manuellement sur le cadre ([forum](https://forum.figma.com/suggest-a-feature-11/automatic-variable-mode-switching-for-true-responsive-previews-44209)). Dans Bobine, le format de la séquence active DOIT choisir le mode.
8. **Comportements écrasant les keyframes sans le dire** : Apple Motion ignore une partie des keyframes quand on ajoute certains comportements à un réplicateur ([doc](https://support.apple.com/guide/motion/motn1531fca0/mac)). Signaler le conflit dans l'UI (ligne barrée, info-bulle) plutôt que de l'ignorer en silence.
9. **Bibliothèque de modèles énorme et plate** (centaines de modèles Jitter/Hera, comptes qui varient selon les sources) : sans tri par intention (« présenter quelqu'un », « annoncer »), elle noie. Peu de composants, très bien réglés, triés par intention.
10. **Animer par le texte seul avec l'IA** (type Hera) sans keyframes éditables : l'agent de Bobine doit produire des keyframes et des instances que l'utilisateur modifie, passant par `proposal.ts`.
11. **Dépendre de valeurs en dur** (hex, px, ms) dans les composants : tout passe par tokens, sinon la marque ne se change pas en un clic.
12. **Layout par pixels de la séquence** : un composant écrit pour 1920 px casse en 1080 px ; unités relatives (em, % de zone sûre, petit côté de 1080 comme les styles de sous-titres).
13. **Résolutions différentes entre aperçu et export** : tout nouveau calcul de layout doit passer par le même chemin lecteur/export (règle déjà en place pour `GraphicLayers`).

## 4. Ordre de mise en œuvre suggéré (sans toucher au code maintenant)

1. Brand kit + tokens (couleurs, polices, motion) : petit modèle, gros gain de cohérence, utile aux sous-titres V3 et aux animations.
2. Auto layout sur groupes (texte hug + fond fill) : débloque le lower third.
3. Composants + instances + overrides + variantes, avec segments in/hold/out.
4. Modes de format + overrides + export multi-formats.
5. Agent : commandes sur composants et formats.

Cette suite est une proposition ; elle sort du milestone en cours et devrait passer par `IDEAS.md` ou une décision de l'utilisateur avant tout code.

## 5. Limites de cette recherche

- Fable et Linearity Move : non couverts (aucun résultat exploitable). Framer : seulement une mention indirecte. Motion Canvas : rien. Figma Motion : sources majoritairement secondaires (presse, blogs) ; les pages d'aide Figma citées sont les plus fiables. Plans et tarifs : non vérifiés.
- Hera : pas d'export HTML confirmé ; ses chiffres de modèles varient selon les annuaires.
- Aucune interface authentifiée (Figma, Canva) consultée.
