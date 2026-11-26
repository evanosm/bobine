# 12. Milestones V1 : de POC à produit vendable

Statut : pré-spécification, issue d'une recherche marché (novembre 2026). Rien n'est implémenté.
Ce brief prend la suite de `07` : le POC (M0 à M7) est fait, la V1 transforme Bobine en produit
qu'on peut mettre entre les mains d'un early access payant.

Les milestones V1 sont notés **V0 à V10** pour ne pas les confondre avec M0 à M7. Même règle qu'au
POC : ordre strict, un `docs/milestones/Vx.md` et une mise à jour de `bench/RESULTS.md` à la fin de
chacun, toute idée hors brief dans `IDEAS.md`.

Les recommandations s'appuient sur l'observation des concurrents. Les sources sont en fin de
section ; [?] signale une information non vérifiée. La recherche UI s'est faite sur le web (pas
d'accès à Mobbin pendant la recherche).

## Fil rouge

**L'agent est le cœur du produit.** Chaque milestone se demande : « est-ce que l'agent peut le faire,
et est-ce que l'utilisateur voit ce qu'il fait ? ». Toute nouvelle fonction arrive avec ses commandes
dans `dispatch`, donc pilotable par l'agent et par le MCP dès le premier jour.

**La V1 contient tout le minimum d'un logiciel de montage actuel** (décision de l'utilisateur).
Repère : ce qu'un créateur trouve dans CapCut desktop ou Final Cut, sans la génération d'images.

Les principes du README restent non négociables : l'IA produit des décisions, jamais des pixels ;
simple par défaut, réglable au pixel près ; légèreté mesurée.

## Décisions de l'utilisateur (18 novembre 2026)

- **Texte en V1 : oui**, avec tout le socle d'un éditeur actuel (voir le tableau ci-dessous).
- **Freemium** : l'offre gratuite donne accès à **tout sauf l'IA**.
- **Pas de BYOK** dans le produit. Seul le **MCP** reste comme accès « avec sa propre IA », le temps
  d'avoir un modèle économique fiable. L'agent intégré passe par les crédits Bobine (V8).
- **Raccourci de l'agent : `Ctrl+<`**, avec un bouton agent « fancy » toujours affiché en haut.

## Socle d'un éditeur 2026 : où chaque fonction arrive

| Fonction | État |
| --- | --- |
| Import, proxys, multi-pistes, coupe, trim, ripple, roll, slip, slide, marqueurs | Fait (M2, M3) |
| Dérush : moniteur source, points d'entrée et de sortie, favoris et rejets, recherche dans les transcripts | V1 |
| Export avec préréglages réseaux sociaux, normalisation du volume | Fait (M4) |
| Transcription locale, suppression des silences | Fait (M5) |
| Changer le format et la cadence d'un projet à tout moment | V1 |
| Titres et texte animé, formes, images et stickers | V3 |
| Sous-titres automatiques animés façon TikTok, modifiables | V3 |
| Fondus en poignées, transitions, vitesse (constante, rampes, inverse, arrêt sur image), recadrage et incrustation (PiP) | V4 |
| Keyframes et easing utilisables par tous | V5 |
| Effets procéduraux, correction colorimétrique, scopes, LUT et filtres, clé chroma | V6 |
| Audio : table de mixage (volume et panoramique par piste), ducking, réduction de bruit, égaliseur simple | V6 |
| Transform 3D, caméra, parentage, trajectoires | V7 |

Hors V1, notés pour plus tard : recadrage automatique 9:16 qui suit le sujet, stabilisation,
masques, multicam, compositions imbriquées (`10`), modèles de projets complets.

## Vue d'ensemble

| # | Milestone | Livrable | Condition de passage |
| --- | --- | --- | --- |
| V0 | Refonte UI | Sélecteur de 7 layouts (Montage et Export d'abord), layout Montage aéré, barre contextuelle, Inspector par intention, tokens d'espacement et de mouvement, chrome natif, moments de plaisir | Budgets de `01` inchangés, timeline à 60 fps pendant la lecture, test « 5 min sans aide » dans le layout Montage |
| V1 | Accueil, compositions et dérush | Logo animé pendant le vrai chargement, écran d'accueil, projets récents, réglages de composition modifiables à tout moment, layout Dérush | Lancement < 2 s ; changer cadence ou format d'un projet monté = une transaction annulable |
| V2 | Agent au premier plan | `Ctrl+<`, bouton agent, sidebar agent dépliable ou détachable, sélection façon inspecteur des DevTools, conversation suivie, voix, curseur de l'agent, validation commande par commande | 20 demandes à la voix et au clavier, FR et EN |
| V3 | Texte, formes et sous-titres | Moteur de texte, clips texte et formes, images et stickers, sous-titres automatiques avec 8 styles animés | Critères de la section V3 |
| V4 | Fondus, transitions et vitesse | Poignées de fondu, transitions de base, vitesse et rampes, recadrage, PiP | Critères de la section V4 |
| V5 | Keyframes et easing | Préréglages d'easing en vignettes, lignes de keyframes sous le clip, éditeur de courbe, ressorts, layout Keyframes | Critères de la section V5 |
| V6 | Effets, couleur et audio | 12 effets à 3 préréglages, correction colorimétrique, scopes, LUT, filtres, clé chroma, table de mixage, ducking, réduction de bruit ; layouts Effets, Audio, Colorimétrie | Export identique à la preview, budget de lecture tenu |
| V7 | Motion et caméra 3D | Calques 2,5D, caméra à point d'intérêt, préréglages de caméra, parentage, trajectoires, comportements | Critères de la section V7 |
| V8 | Comptes, abonnement et crédits | Compte facultatif, offre Pro (IA), crédits via un proxy Bobine, paiement par un Merchant of Record | Montage et export sans compte ni réseau ; achat → IA utilisable en moins d'une minute |
| V9 | Onboarding | Projet d'exemple guidé, états vides, astuces contextuelles | Première vidéo exportée en moins de 5 min pour un novice |
| V10 | Early access | Builds signées 3 OS, prévente, édition Fondateur, retours testeurs | Démo V1 (fin de ce brief) sans accroc sur les 3 OS |

**Pourquoi cet ordre** : la refonte (V0) d'abord, car tout ce qui suit s'affiche dans cette UI.
V1 et V2 sont ce qu'on voit dans les 30 premières secondes. V3 et V4 complètent le socle d'un
éditeur. Les keyframes (V5) passent avant les effets et la caméra, qui s'appuient dessus. Les
comptes (V8) précèdent l'onboarding (V9), qui offre l'essai de l'IA.

---

## V0. Refonte UI : aérée, moins de charge mentale, abordable, soignée et animée

### Ce qu'on observe

- **Clipchamp**, le plus proche de ce qu'on vise : barre flottante contextuelle au-dessus du viewer
  (sans sélection : toute la vidéo ; avec un clip : ses actions + « Plus »), panneau de propriétés
  à droite dont les onglets changent selon le média, colonnes d'icônes repliables.
- **CapCut desktop** : 4 zones seulement (médias et éléments, aperçu, propriétés, timeline).
- **Screen Studio** : choix par défaut affirmés, la timeline sert à corriger. On lui reproche de ne
  pas pouvoir régler ces défauts : il faut de bons défauts **et** une section Avancé.
- **Resolve** : ses 7 pages perdent les débutants, chacune ayant ses propres outils et règles.
  Leçon retenue pour les layouts de Bobine : un seul projet, une seule timeline, un layout par
  défaut qui suffit.
- **Figma UI3** : panneaux flottants abandonnés (ils mangent le canevas), retour à des panneaux fixes
  et redimensionnables, seules les barres d'outils flottent. Afficher la valeur quand elle n'est pas
  celle par défaut plutôt que la cacher derrière une icône. Libellés gardés (accessibilité).
- **Linear (refonte de mars 2026)** : « ne réclamez pas une attention que vous n'avez pas méritée ».
  Navigation atténuée, moins de séparateurs, « la structure se ressent, elle ne se voit pas ».
- Apps « premium » (Arc, Raycast, Zed, Things) : la vitesse et la retenue d'abord. Raycast n'anime
  pas sa palette. **Plus une action est fréquente, moins elle s'anime.**
- **Liquid Glass** (Apple, 2025-2026) : la transparence baisse contraste et lisibilité. Pas de verre
  sous du texte.
- Tauri 2 : `window-vibrancy` (Mica sous Windows 11, vibrancy sous macOS, rien sous Linux). Acrylic
  et Blur lents au redimensionnement. `backdrop-filter` calculé par le CPU sous WebKitGTK : interdit
  sous Linux.

### Sept layouts de travail (décision de l'utilisateur)

Pas sept onglets visibles en permanence, mais **sept layouts livrés**, chacun avec ses propres
panneaux et sa propre disposition : **Dérush, Montage, Effets, Keyframes, Audio, Colorimétrie,
Export**.

- **Un seul sélecteur** dans la barre du haut : il affiche le nom du layout courant (« Montage ▾ ») et
  ouvre la liste des layouts avec leur icône et leur raccourci. Aussi dans la palette et le menu
  Fenêtre. La barre du haut reste sobre (charge mentale de V0).
- Raccourcis `Alt+1` à `Alt+7`, déclarés par touche physique (`Digit1`…) pour fonctionner en AZERTY,
  où les chiffres demandent Maj (même exception que `Ctrl+<`).
- Les 7 pages de Resolve perdent les débutants : chaque page a ses outils, sa timeline, ses règles.
  Ici, **un layout n'est qu'un arrangement de panneaux** (les layouts nommés de M3, livrés par
  défaut). Le projet, la timeline, la sélection, la tête de lecture et la sidebar agent restent les
  mêmes partout. Changer de layout est instantané (0 ms), sans rien perdre.
- **Montage est le layout par défaut** et suffit pour faire une vidéo de bout en bout. Les autres
  servent à approfondir, jamais à débloquer une fonction : tout réglage reste atteignable depuis
  l'Inspector de Montage.
- Chaque layout se personnalise (dock de M3) et se réinitialise ; l'utilisateur peut enregistrer
  les siens, qui rejoignent la liste.
- **L'agent tient compte du layout** comme d'un indice d'intention : en Colorimétrie, « plus chaud »
  vise la couleur ; en Audio, « plus fort » vise le volume. Il peut proposer de changer de layout,
  sans le faire seul (c'est de l'état d'affichage, hors `dispatch`).

| Layout | Panneaux et disposition | Arrive en |
| --- | --- | --- |
| Dérush | Médias en grand à gauche (grille, aperçu au survol), moniteur source au centre avec points d'entrée et de sortie, transcript cherchable à droite, favoris et rejets ; timeline réduite | V1 |
| Montage | Viewer au centre, timeline dessous, Inspector contextuel, colonne d'icônes (détail ci-dessous) | V0 |
| Effets | Bibliothèques d'effets et de transitions en grand à gauche, viewer avant/après, pile d'effets du clip à droite | V6 (transitions en V4) |
| Keyframes | Timeline haute avec les lignes de propriétés dépliées, éditeur de courbe en grand, viewer réduit avec trajectoires | V5 |
| Audio | Pistes audio hautes, table de mixage (volume et panoramique par piste, vumètres), loudness, égaliseur, réduction de bruit, ducking ; viewer réduit | V6 |
| Colorimétrie | Viewer avant/après en grand, scopes (forme d'onde, vectorscope, histogramme), correction, LUT, filtres | V6 |
| Export | L'écran d'export de M4 en layout plein, avec file d'attente et export de plusieurs formats d'un coup | V0 |

Un layout n'apparaît dans le sélecteur qu'une fois son milestone livré.

### Layout Montage

- **Layout par défaut de Montage** (remplace le layout par défaut de `04`) :
  - viewer au centre (~60 % de la hauteur), timeline dessous ;
  - **sidebar Agent** sur toute la hauteur du bord droit (~360 px), dépliée par défaut, repliable en
    un rail de 48 px qui garde le bouton agent (détail en V2) ;
  - à sa gauche, l'**Inspector** (~300 px), contextuel : il n'apparaît que lorsqu'un élément est
    sélectionné ;
  - à gauche, une **colonne d'icônes de 48 px** avec libellés courts : Médias, Texte, Sous-titres,
    Audio, Effets, Transitions. Son panneau s'ouvre au clic et se replie seul ;
  - Historique caché, accessible par la palette et le menu.
- Le dock complet de M3 reste disponible dans chaque layout (« Personnaliser le layout »).
- **Barre contextuelle flottante** au-dessus de la timeline : 5 à 7 boutons au plus, puis « … ».
  Sans sélection : Couper, Supprimer les silences, Sous-titres. Sur un clip : Scinder, Vitesse,
  Volume, Fondu, Effets. Hauteur 36 px, cibles de 32 px.
- **Inspector par intention** : onglets Vidéo, Audio, Texte, Effets, Animation, filtrés selon le type
  de clip (3 à 5 visibles). Dans chaque onglet, 3 à 5 réglages essentiels, puis **Avancé replié**.
  Une valeur modifiée porte un point et un bouton « Réinitialiser » (règle de `04`).
- **Têtes de piste simplifiées** : icône, muet et verrou visibles ; nom, solo et hauteur au survol
  ou dans « … ». Pistes de 48 à 56 px par défaut. Poignées de trim au survol (zone de 8 à 12 px).
- **Une seule action principale** (rouge `accent-solid`) par écran : Exporter, ou Appliquer dans une
  proposition de l'IA.

### Tokens

| Famille | Valeurs |
| --- | --- |
| Espacements | 4 / 8 / 12 / 16 / 24 / 32 / 48 px ; marge intérieure des panneaux 16 px |
| Texte | 11 (méta), 13 (UI), 15 (titres de section), 20-24 (accueil, écrans vides) |
| Cibles | 28 px (contrôle standard), 32 px (actions fréquentes), 36-40 px (action principale) |
| Surfaces | 3 niveaux. L'élévation se marque par une surface plus claire, pas par une ombre. Liseré intérieur de 1 px à 6-8 % de blanc ; ombres larges et douces pour les éléments flottants seulement |
| Couleurs | Gris légèrement chauds, peu saturés, générés en LCH depuis quelques variables (Linear) ; chrome atténué, le contenu domine |
| Icônes | **Heroicons Solid** (décision de l'utilisateur, licence MIT, `@heroicons/react`), à la place de Lucide. Variante **micro** (16 px, pleine) dans l'UI dense (timeline, têtes de piste, Inspector), **mini** (20 px, pleine) dans la colonne d'icônes, la barre du haut et les boutons. Heroicons compte environ 300 icônes : celles qui manquent pour la vidéo (waveform, keyframe, aimant, lame, piste…) sont dessinées à la main dans le même style (formes pleines, grille de 16 et 20 px) et rangées dans `ui/src/components/ui/icons` |
| Dégradé IA | **Réservé à l'IA** : bouton agent, proposition, « réflexion… », curseur de l'agent. Jamais décoratif |

**Mouvement** (remplace la règle « 150 ms max » de `04` et `11`) :

| Token | Valeur | Usage |
| --- | --- | --- |
| `--dur-instant` | 0 | Palette, sidebar agent, raccourcis, scrub, sélection, tête de lecture, glisser |
| `--dur-fast` | 120 ms | Survol, clic (`scale(0.97)` sur `:active`), toggles |
| `--dur-base` | 200 ms | Menus, popovers, tooltips |
| `--dur-slow` | 280 ms | Panneaux, écran d'export, écran d'accueil |
| `--ease-out` | `cubic-bezier(0.23, 1, 0.32, 1)` | Défaut. Jamais d'ease-in dans l'UI |

Ressorts sans rebond (amortissement 1), sauf le dépôt d'un clip (rebond ≤ 0,2). Animer seulement
`transform` et `opacity`. `prefers-reduced-motion` coupe tout sauf les fondus d'opacité. Pendant la
lecture, une classe `body.playing` coupe flou et animations décoratives, pour ne pas recomposer la
webview au-dessus de la surface wgpu.

### Moments de plaisir (avec leurs limites)

1. **Export terminé** : la bobine tourne puis une coche, moins de 1,2 s. Au premier export de la
   session seulement, désactivable.
2. **Proposition de l'IA** : la zone concernée pulse au dégradé pendant le calcul, puis les changements
   apparaissent en fondu (200 ms).
3. **Suppression des silences** : les trous se referment avec un ressort (300 ms), une fois par action.
4. **Chargement** : squelettes pour les vignettes et les waveforms, pas de spinners.
5. **Icônes** animées au survol dans la navigation seulement, 150 ms au plus, jamais dans la timeline.
6. **Interdit** : toute animation sur le scrub, la lecture, la palette, un glisser.

### Chrome natif

- Mica sous Windows 11, vibrancy sous macOS, limités à la colonne d'icônes et aux en-têtes, jamais
  derrière la timeline, le viewer ou du texte courant. Linux : fond opaque. Flou réservé aux surfaces
  flottantes passagères (palette, barre contextuelle), fond opaque à 85 % au moins.
- Barre de titre personnalisée : `titleBarStyle: "Overlay"` et boutons de fenêtre décalés sous macOS
  (bug connu de `trafficLightPosition` en build de production, à tester), Snap Layouts conservés
  sous Windows (point délicat d'une fenêtre sans cadre).
- Retirer les réflexes web : `tauri-plugin-prevent-default`, `user-select: none` hors champs et
  transcript, `overscroll-behavior: contain`.
- Motion via `LazyMotion` et `m` (~5 Ko), `<ViewTransition>` de React 19.3 pour les changements d'écran.
- Timeline : zoom centré sur la tête de lecture, barre de défilement horizontale, ligne d'accroche
  fine pendant le magnétisme.

### Critères

- Budgets de `01` inchangés (lancement, RAM au repos).
- 500 clips : timeline à 60 fps **pendant la lecture** 4K.
- `prefers-reduced-motion` : aucune animation hors opacité (test automatisé sur les tokens).
- Cinq testeurs novices dans le layout Montage : importer, couper, exporter en moins de 5 min sans aide.
- Tous les réglages restent atteignables depuis le layout Montage (Avancé) : aucun réglage de M3 à M7 perdu.
- Changer de layout pendant la lecture : aucune frame perdue, sélection et tête de lecture conservées.

### Sources

clipchamp.com/en/blog/floating-toolbar-property-panel-clipchamp · clipchamp.com/en/blog/new-sidebar ·
figma.com/blog/our-approach-to-designing-ui3 · linear.app/blog/behind-the-latest-design-refresh ·
linear.app/changelog/2026-03-12-ui-refresh · screen.studio/guide/adding-editing-zooms ·
tourboxtech.com (pages de Resolve) · infinum.com (Liquid Glass et accessibilité) ·
dezeen.com (Material 3 Expressive) · bjango.com/articles/interactiondensity · zed.dev/blog/videogame ·
learn.microsoft.com/windows/apps/design/motion/timing-and-easing · github.com/tauri-apps/window-vibrancy ·
bugs.webkit.org/show_bug.cgi?id=240865 · motion.dev/docs/react-reduce-bundle-size ·
react.dev/blog/2026/09/09/react-19-3

---

## V1. Écran d'accueil et compositions

### Logo animé

- Consensus (Microsoft, guides de plateforme) : un splash seulement si un délai est inévitable,
  jamais de délai artificiel, transition sans couture vers l'interface.
- **Décision** : logo Bobine animé en **SVG + CSS** (pas de Lottie ni de Rive pour un seul logo),
  joué **pendant le vrai chargement** et interrompu dès `ui:ready`. 800 ms au plus ; réduit à un
  fondu si l'UI est prête en moins de 300 ms ou avec `reduced-motion`. Budget de lancement de `01`
  (< 2 s) inchangé. Le logo animé sort du « hors périmètre » de `11`.

### Écran d'accueil

- Premiere est critiqué pour son accueil dans une fenêtre séparée, orienté import plutôt que
  création. Resolve affiche des vignettes de projets, sans plus. Descript ouvre un projet tutoriel.
- **Dans la fenêtre principale** :
  - grande zone de dépôt centrée avec 3 actions au plus : **Nouveau projet** (accepte le dépôt de
    fichiers), **Ouvrir**, **Projet d'exemple** (V9) ;
  - projets récents en vignettes (image du milieu de la séquence), nom, date, durée, format ;
    clic droit : afficher dans le dossier, retirer de la liste ;
  - « Nouveautés » seulement après une mise à jour, discret ;
  - zone compte (V8) discrète, jamais bloquante.
- Accessible à tout moment (menu Fichier, palette), comme le bouton Home de Resolve.
- Liste des récents : état d'affichage dans la config de l'app, pas dans un projet.

### Compositions : format verrouillé mais modifiable à tout moment

Ce que font les autres :
- **Resolve** verrouille la cadence dès qu'un média est importé : sa limite la plus critiquée.
- **Final Cut** déduit format et cadence du premier clip sans prévenir (critiqué), puis bloque la cadence.
- **Premiere** « Match source » ; il faut passer en mode Custom pour tout modifier.
- **After Effects** change la cadence d'une composition à tout moment (keyframes stockées en temps).
- **CapCut** : ratio choisi près du viewer, changeable à tout moment (calques recadrés).

Décisions (le modèle en Flicks permet ce qu'After Effects fait) :

- **Nouveau projet** : préréglages visuels (YouTube 16:9, Shorts / TikTok / Reels 9:16, Carré 1:1,
  Instagram 4:5, Cinéma 2.39:1) et « Automatique (d'après le premier clip) », sélectionné par défaut.
  **Avancé** replié : résolution exacte, cadence (23,976 à 120 et personnalisée), fréquence
  d'échantillonnage (48 kHz), espace couleur de travail, couleur de fond.
- **Automatique** (comportement actuel de `02`) devient visible : toast « Projet réglé sur 1080p
  30 i/s d'après interview.mp4 · Modifier ».
- **Verrouillé** veut dire : rien ne change le format dans le dos de l'utilisateur (un clip différent
  est adapté, avec le badge de `02`). Mais tout se change à tout moment depuis « Réglages de la
  composition » (palette, menu, badge de format dans la barre du haut) :
  - **Résolution ou ratio** : stratégie pour les clips existants (Ajuster, Remplir, Garder la taille
    en pixels), positions mises à l'échelle ou ancrées au centre ;
  - **Cadence** : les points de montage gardent leur position en temps, puis sont alignés sur la
    nouvelle grille d'images ; le dialogue annonce le nombre de coupes qui bougent d'une image ;
  - **une seule transaction**, preview sur la timeline, un Ctrl+Z, pilotable par l'agent
    (« passe ce projet en vertical pour TikTok »).
- Plusieurs compositions par projet (le modèle les supporte) : onglets au-dessus de la timeline.

### Layout Dérush

Trier les rushes avant de monter. Reprend le moniteur source et le montage trois points notés dans
`IDEAS.md` (repris de FilmCraft).

- **Médias en grand** : grille avec aperçu au survol (scrub sur la vignette), liste avec durée,
  format, badges (proxy, transcription, hors ligne).
- **Moniteur source** : le viewer affiche le média sélectionné, sans le poser sur la timeline.
  `I` / `O` posent les points d'entrée et de sortie **sur le média** ; `,` insère la plage à la tête de
  lecture (commande `media.place` existante), `.` l'ajoute en fin de timeline.
- **Favoris et rejets** : marquer une plage d'un média comme favorite (`F`) ou rejetée (`X`) ; filtre « favoris seulement » dans les Médias.
- **Transcript cherchable** (offre Pro) : chercher une phrase dans tous les rushes, cliquer un résultat
  ouvre le média à ce mot.
- **Agent** : « trouve les passages où je parle du prix », « garde les meilleures prises de l'intro »
  produisent des favoris ou une proposition de montage, toujours en preview.
- Le moniteur source réutilise la surface wgpu unique (un seul viewer à la fois, règle de `04`) :
  il bascule entre source et séquence, avec un indicateur clair (« Source : interview.mp4 »).

### Commandes

`SetSequenceSettings` étendue avec `ConformStrategy` ; `SetMediaRange` (favori, rejet, plage marquée
sur un média : données du projet, annulables) ; `CreateSequence`, `RenameSequence`,
`DuplicateSequence` (« version verticale du même montage »).

### Critères

- Lancement à froid → accueil interactif < 2 s, logo compris.
- Projet 16:9 de 50 clips → 9:16 en Remplir, puis 30 → 25 i/s : une transaction chacun, invariants de
  `02` verts, Ctrl+Z revient à l'identique (test automatisé).

### Sources

community.adobe.com (« Integrate home screen with main window ») ·
larryjordan.com/articles/the-importance-of-first-import-into-davinci-resolve ·
larryjordan.com/articles/how-to-set-and-change-project-settings-in-final-cut-pro ·
support.apple.com/guide/final-cut-pro/ver3363b44e · forum.blackmagicdesign.com/viewtopic.php?p=844073 ·
uxpin.com/studio/blog/splash-screen

---

## V2. L'agent au premier plan

### Ce qu'on observe

- **Trois gestes distincts** chez Cursor : édition au point d'attention, panneau agent, envoi de la
  sélection comme contexte. Raycast : Tab bascule la recherche vers l'IA (fait au M6).
- **Premiere Pro, assistant en bêta publique (juin 2026)** : panneau ancré, raisonnement dépliable,
  mode « toujours demander la permission », annulation de tout le dernier tour. **Descript
  Underlord** : mentions `@`, conversations conservées. C'est le standard à dépasser.
- **Voix** : Wispr Flow et Superwhisper utilisent le maintien pour parler et le double appui pour
  le mode mains libres.
- **Présence visible** : Google Antigravity (curseur, liste de tâches), tldraw (agents incarnés avec
  un état). Article tldraw « Agents can't point » : attribuer chaque action, l'ancrer à un élément,
  pouvoir la rejeter seule. Piège : la bordure animée de Claude in Chrome signalée à 50 % de CPU.
- **Confiance** : Cursor 3 applique d'office et ses utilisateurs réclament la validation
  modification par modification. La transaction en preview de Bobine est le bon modèle.

### Invocation

- **`Ctrl+<`** (décision de l'utilisateur), `Cmd+<` sous macOS. Trois gestes sur la même touche :
  - **appui bref** : déplie la **sidebar agent** (si besoin) et place le curseur dans son champ ;
    un second appui la replie ;
  - **maintien** : parle tant que la touche est maintenue, envoi au relâchement ;
  - **double appui** : mains libres, jusqu'à Échap ou un nouvel appui.
- Points à vérifier avant de figer :
  - Aucun éditeur courant (Premiere, Final Cut, Resolve, CapCut) ne l'utilise à notre connaissance [?].
  - Sur un clavier AZERTY, `<` a sa propre touche (à droite de Maj gauche). En QWERTY US, il faut
    Maj : `Ctrl+Maj+,`. Le raccourci se déclare donc par la touche physique (`IntlBackslash`) en plus
    du caractère `<`, en exception à la règle `event.key` de `04` (comme J/K/L).
  - Sous macOS avec un clavier français, `Cmd+<` peut servir à passer d'une fenêtre à l'autre [?] :
    vérifier, et retomber sur `Ctrl+<` si c'est le cas.
- **Bouton agent toujours affiché** dans la barre du haut : l'élément le plus « fancy » de l'app.
  - Dégradé IA, légère lueur.
  - Il montre l'état : inactif, à l'écoute (vumètre intégré), réflexion (balayage lent du dégradé),
    proposition prête (pastille).
  - Animé seulement quand l'agent fait quelque chose, immobile au repos (coût CPU nul).
  - Infobulle avec le raccourci.
- `Ctrl/Cmd+K` reste la palette (recherche + Tab vers l'IA).
- Raccourci global à tout l'OS : en option, désactivé par défaut.
- Tout est déclaré dans le registre d'actions.

### Sidebar agent (décision de l'utilisateur)

Une vue agent permanente, comme le panneau latéral de Claude, plutôt qu'une carte qui s'ouvre et se
ferme.

- **Trois états** : dépliée (~360 px, défaut du layout Montage), repliée en rail de 48 px (bouton
  agent + pastille d'état), ou **détachée dans sa propre fenêtre** (second écran). La fenêtre
  détachée ne contient que de la webview : pas de surface wgpu, donc pas le problème du viewer.
  La sidebar est la même dans tous les layouts ; c'est aussi un panneau du registre, dockable quand
  on personnalise un layout.
- Contenu, de haut en bas : fil de conversation, proposition en cours (liste de commandes cochables,
  voir Validation), puis zone de saisie avec ses **puces de contexte**, le micro et le bouton de
  sélection.
- **Conversation suivie** dans un même fil : « et baisse aussi la voix » modifie la proposition en
  cours (idée de `IDEAS.md`). Historique des conversations par projet, dans un journal local ;
  « Nouvelle conversation » repart d'un contexte vide.
- **Trois intentions dans le même champ** :
  - **demander** : une question (« pourquoi ce clip est-il plus sombre ? », « combien de temps dure
    l'intro ? ») reçoit une réponse dans le fil, sans transaction, grâce aux requêtes en lecture
    seule. Au M6, une réponse sans proposition n'était qu'une notification ;
  - **modifier** et **animer** : une proposition, comme aujourd'hui.
- **Streaming** : texte et étapes au fil de l'eau. Les requêtes en lecture seule apparaissent comme
  des étapes dépliables (« lit le transcript de interview.mp4 »).
- Sans IA (offre gratuite, V8) : la sidebar reste visible et présente le Pro, sans bloquer le
  montage. Elle se replie d'un clic et reste repliée.

### Sélection façon inspecteur des DevTools

Inspiré du sélecteur d'éléments des outils de développement des navigateurs : on pointe un élément de
l'interface pour le donner à l'agent.

- **Mode sélection** : bouton viseur dans la zone de saisie, ou `Ctrl+Maj+C` (le raccourci des
  DevTools, libre dans Bobine). Le curseur devient un viseur.
- **Au survol**, l'élément sous le pointeur est entouré (contour au dégradé IA) avec une étiquette :
  type, nom, temps (« Clip · interview.mp4 · 0:12 → 1:04 »). Éléments pointables :
  - timeline : clip, piste, keyframe, marqueur, transition, mot ou page de sous-titre, plage de temps
    (glisser sur la règle) ;
  - viewer : calque sous le pointeur (texte, forme, image, vidéo), choisi par test de position sur
    les rectangles de composition ;
  - Inspector : une propriété ou un effet (« l'échelle de ce clip », « ce glow »).
- **Clic** : ajoute l'élément comme **puce de contexte** dans le champ. **Maj+clic** : en ajoute
  plusieurs sans quitter le mode. **Échap** : quitte le mode.
- **La sélection courante** de la timeline est proposée d'office en puce (« 3 clips sélectionnés »),
  qu'on garde ou retire d'un clic. Les mentions `@` au clavier donnent le même résultat.
- **Actions rapides** sur les puces, au-dessus du champ : Expliquer, Modifier, Animer. « Animer »
  pré-remplit la demande et propose les préréglages d'animation de V3 et V5 en suggestions.
- Clic droit sur n'importe quel élément : « Demander à l'agent » (ajoute la puce et donne le focus).
- Survoler une puce remet le contour sur l'élément dans la timeline ou le viewer, pour toujours
  savoir de quoi on parle.
- Côté agent : chaque puce devient une référence typée dans le contexte envoyé (id de clip, de
  keyframe, de mot, plage en Flicks), décrite par les requêtes existantes. Aucun nouveau droit :
  l'agent ne voit que ce que les requêtes en lecture seule lui donnent déjà.

### Voix

- Pipeline existant (M5) : whisper.cpp + VAD. Une commande est courte : **transcription au
  relâchement** (le streaming est un bonus si la latence l'exige).
- Vumètre pendant l'écoute, texte transcrit **éditable** avant l'envoi (envoi automatique en option),
  Échap annule.
- Langue de l'interface par défaut, détection auto en option. Modèle : le plus petit qui tient la
  latence (`base` ou `small`, à mesurer).
- Micro ouvert seulement pendant l'écoute, avec un indicateur. Audio jamais envoyé sur le réseau.

### Curseur de l'agent

- Un curseur nommé « Bobine », au dégradé IA, **piloté par les vraies opérations** :
  - pendant les requêtes en lecture seule, il désigne ce que l'agent lit (plage, clip, transcript) ;
  - quand la proposition arrive, il **rejoue chaque commande** : il va à la cible et la surligne
    pendant que la liste des commandes s'affiche.
- Pendant l'attente du LLM, il ne bouge pas et affiche « réflexion… ».
- 150 à 250 ms par déplacement, aucune attente artificielle, « Passer » saute le rejeu. Animé à la
  demande, jamais en boucle. Respecte `reduced-motion`.
- Le même curseur sert au MCP, avec le nom du client (« Claude Desktop »). Il prépare les curseurs
  de collaboration de `09`.

### Validation

- La barre de preview devient une **liste de commandes cochables** : décocher retire la commande,
  avec un nouveau dry-run immédiat. « Appliquer » crée **une seule** entrée d'historique.
- Cliquer une commande amène le curseur et la tête de lecture sur sa cible.
- Mode « demander avant chaque transaction » par défaut. Jamais d'application silencieuse par le MCP.
- Coût par tour en « demandes » (crédits, V8).

### Fournisseur de l'agent : fin du BYOK

- **Décision** : pas de BYOK dans le produit. L'agent intégré passera par les crédits Bobine (V8).
  Le MCP reste l'accès « avec sa propre IA » (Claude Desktop, Claude Code…).
- En V2 : l'écran « Réglages de l'IA » perd le choix du fournisseur et la clé API dans les builds de
  release. En attendant le proxy de V8, le transport Anthropic avec clé reste disponible **en build
  de développement seulement** (pour développer et lancer `live_requests`).
- L'abstraction `editor_ai::llm::Transport` ne change pas : le proxy de crédits sera un transport de
  plus, les tests restent sans réseau.

### Critères

- Les 10 demandes de `06` + 10 nouvelles (texte, sous-titres, fondus, effets, caméra, format) :
  au moins 8 sur 10 correctes au premier essai, au clavier et à la voix, en FR et en EN.
- Voix : relâchement → texte affiché < 1,5 s pour une phrase de 5 s (machine de dev Windows).
- Bouton et curseur ne consomment rien quand l'agent est inactif (CPU mesuré).
- Mode sélection : chaque type d'élément listé est pointable, et la puce produit la bonne référence
  dans le contexte de l'agent (test par type). Avec 3 clips pointés, « anime-les en cascade »
  s'applique aux 3 et à eux seuls.
- Une question (« combien de temps dure l'intro ? ») reçoit une réponse sans transaction.
- Sidebar détachée sur un second écran puis rattachée : conversation et proposition conservées.
- Build de release : aucun champ de clé API, aucun appel direct à un fournisseur (test).

### Sources

cursor.com/docs/reference/keyboard-shortcuts · manual.raycast.com/ai/quick-ai ·
community.adobe.com (assistant de Premiere Pro, bêta publique, juin 2026) · help.descript.com (Underlord) ·
docs.wisprflow.ai · superwhisper.com/docs · code.claude.com/docs/en/voice-dictation ·
tldraw.dev/blog/agents-cant-point · scalablepath.com/ai/google-antigravity-review ·
forum.cursor.com (« bring back per-change apply ») · claudeissues.com (CPU de Claude in Chrome)

---

## V3. Texte, formes et sous-titres

### Moteur de texte (premier pas technique)

Les styles réseaux sociaux exigent des contours épais (6 à 10 px), des ombres et des halos, nets à
toutes les tailles. Un atlas de glyphes bitmap (glyphon) se dégrade vite quand on agrandit.

- **Spike de 3 jours**, avant tout le reste de V3 :
  - **Parley + Vello** : contours vectoriels, et Vello est déjà la piste de `10` pour les formes et
    le SVG ;
  - **cosmic-text + atlas SDF** : contour, ombre et halo calculés dans le shader.
- Critère du spike : 1080×1920, 4 mots animés en pop avec contour 8 px et ombre, à 60 fps en
  preview ; rendu identique à l'export ; poids ajouté à l'installeur.
- Le moteur retenu sert aux titres, aux sous-titres, plus tard aux composants (`08`).
- Polices : celles du système, polices importées dans le projet, et un jeu de polices libres (OFL)
  embarquées : Montserrat, Anton, Bebas Neue, Archivo Black, Poppins, Inter, Bangers, Rubik,
  Nunito, DM Serif. Budget : moins de 8 Mo. Komika Axis et The Bold Font ne sont **pas** embarquées
  (licences a priori personnelles [?]).

### Titres et texte

- **Clip texte** sur une piste vidéo, comme un clip média : police, graisse, taille, couleur ou
  dégradé, contour, ombre, fond (boîte ou pastille, coins arrondis), alignement, interlettrage,
  interligne, majuscules.
- Édition directe dans le viewer (double-clic), poignées de transform, positions rapides
  (centre, tiers inférieur, haut…) et repères de zone sûre.
- **Animations d'entrée et de sortie** en préréglages : fondu, glisse, pop, machine à écrire,
  cascade par mot ou par lettre (délai réglable). Ces préréglages produisent des keyframes
  normales (V5).
- **Modèles de titres** : titre, sous-titre, tiers inférieur (nom + fonction), écran de fin,
  légende. Ce sont des préréglages de style, pas un nouveau système (les composants restent `08`).

### Formes, images et stickers

- **Formes** : rectangle (coins arrondis), ellipse, ligne, flèche. Remplissage, contour, opacité.
- **Images** (déjà supportées) : PNG avec transparence, plus SVG (via `usvg`, piste de `10`) et GIF
  animé.
- **Stickers emoji** : les emojis de la police système posés comme un clip image.

### Sous-titres automatiques façon TikTok

Ce que font les autres :
- Même flux partout : transcription au mot, découpage en « pages » de N mots, correction dans une
  vue texte, style, puis incrustation ou export d'un fichier. **L'animation n'existe qu'en
  incrustation** (un SRT ne s'anime pas).
- **Premiere 26.3 (juin 2026)** ajoute les sous-titres mot par mot, mais toujours pas le surlignage
  du mot actif (karaoké) : les utilisateurs le réclament et passent par des extensions payantes.
- **Resolve 20 Studio** : piste de sous-titres, préréglages animés (Word Highlight, Slide In…),
  style appliqué à toute la piste. Bug signalé : un texte corrigé n'était pas repris par
  l'animation. Le style doit toujours lire le texte édité.
- **CapCut, Submagic, Captions, Opus Clip, Veed** : thèmes prêts à l'emploi, mots-clés et emojis
  ajoutés par IA, brand kit, traduction, export SRT et VTT.
- **Tendance 2026** [?] : le jaune saturé façon Hormozi est jugé daté. Ce qui progresse : blanc gras
  avec contour, 2 à 3 mots par page, une seule couleur d'accent ; les pastilles ; la machine à écrire.

**Génération**
- Depuis le transcript local (M5, horodatage au mot affiné par la VAD) : une **proposition** (barre
  Appliquer / Annuler) qui crée une piste de sous-titres.
- Découpage automatique paramétrable :

  | Paramètre | Défaut (vertical) | Défaut (horizontal) |
  | --- | --- | --- |
  | Mots par page | 3 | 7 |
  | Caractères par ligne, lignes | 20, 1 | 42, 2 |
  | Vitesse de lecture maximale | 17 caractères/s | 17 caractères/s |
  | Durée minimale d'une page | 0,8 s | 0,8 s |
  | Coupure | aux pauses de la VAD et à la ponctuation | idem |

**Édition**
- **Panneau Sous-titres** (le panneau Transcription de M5 évolue) : texte modifiable, synchronisé
  avec la lecture. Corriger un mot garde les temps des mots inchangés et répartit ceux des mots
  ajoutés au prorata des caractères.
- **Piste de sous-titres** dans la timeline : bords glissables pour le timing, scinder, fusionner,
  déplacer.
- Édition directe dans le viewer (double-clic sur un sous-titre).
- **Styles à trois niveaux** : style de la piste → page → mot (couleur, agrandissement, emoji).
  Chaque niveau se réinitialise.
- **Zones sûres** affichables dans le viewer : TikTok, Reels, Shorts. Repère courant pour du
  1080×1920 : environ 130 px en haut, 320 à 480 px en bas, 120 à 164 px à droite [?, pas de
  spécification officielle]. Position par défaut des sous-titres : 65 % de la hauteur.

**Huit styles livrés** (noms neutres, aucun nom de créateur), tous entièrement modifiables et
enregistrables comme nouveaux styles :

| Style | Police | Rendu | Casse, mots par page | Animation, mot actif |
| --- | --- | --- | --- | --- |
| Impact | Anton ou Montserrat 900 | blanc, contour noir 6 px, ombre légère | MAJ, 2-3 | apparition par le bas ; mot actif jaune ou vert |
| Show | Bangers | jaune ou blanc, contour noir 8 px, ombre | MAJ, 3-5 | page entière + zoom ; mots-clés en rouge |
| Karaoké | Montserrat 800 | mots à venir blancs à 60 %, mot actif à 100 % ou en couleur | phrase, 1-2 lignes | couleur du mot actif synchronisée sur la voix |
| Pop | Montserrat 900 | blanc, contour noir | MAJ, 2-4 | chaque mot 80 % → 110 % → 100 % (ressort) ; mot actif à 115 % |
| Mot à mot | Bebas Neue | blanc, contour épais | MAJ, 1 | flash ou zoom à chaque mot |
| Pastille | Poppins 700 | fond arrondi plein (noir, blanc ou couleur de marque) | 2-4 | la pastille suit le mot actif |
| Minimal | Montserrat 700 | blanc, contour 3 px, ombre portée | 2-3 | fondu ou zoom léger, une couleur d'accent |
| Classique | Inter 600 | blanc sur boîte noire translucide | phrase, 2 lignes | aucune |

Paramètres d'un style : police, graisse, taille, casse, remplissage, contour, ombre, fond (boîte ou
pastille), position normalisée (0 à 1), animation d'entrée par mot, couleur et échelle du mot actif,
découpage. Un style est une donnée (JSON) : l'agent et plus tard la marketplace peuvent en créer.

**IA (offre Pro)** : la génération (transcription) et, en propositions comme le reste : mots-clés
mis en valeur, emojis en stickers, traduction dans une piste par langue, filtre de grossièretés
(masque `***` ou bip). Sans IA, on peut toujours importer un SRT ou taper ses sous-titres à la main
et utiliser tous les styles.

**Exports** : SRT et VTT (texte seul), **ASS** (karaoké par mot avec `\k`, contour, ombre,
position : le meilleur format d'échange stylé), et incrustation par le compositing partagé
(rendu déterministe piloté par le temps en Flicks). Import SRT et VTT.

### Modèle et commandes

- `TrackKind::Caption` ; un clip de sous-titre porte ses mots (`text`, `start`, `end` en Flicks)
  et des surcharges de style par mot. Styles dans `Project.caption_styles` (prépare le brand kit de `08`).
- `ClipSource::Text` et `ClipSource::Shape` (prévus par `02` et `10`).
- Commandes : `AddTextClip`, `SetTextContent`, `SetTextStyle`, `AddShapeClip`, `SetShapeProps`,
  `AddCaptions`, `SetCaptionText`, `SplitCaption`, `MergeCaptions`, `SetCaptionStyle`,
  `SetCaptionWordStyle`, `CreateCaptionStyle`, `UpdateCaptionStyle`. Le retiming réutilise
  `TrimClip` et `MoveClip`.

### Critères

- Interview de 5 min transcrite : piste de sous-titres proposée en moins de 2 s.
- Corriger un mot dans le panneau : le viewer affiche le texte corrigé avec son animation à la frame
  suivante.
- Rendu export = rendu preview pour chaque style (test de déterminisme).
- SRT, VTT et ASS exportés relus sans erreur par FFmpeg ; ASS karaoké lu correctement par mpv.
- Demandes agent : « ajoute des sous-titres style Pop », « mets les mots importants en jaune »,
  « passe les sous-titres en bas de l'écran ».

### Sources

community.adobe.com (nouveautés de Premiere 26.3 ; demande de sous-titres karaoké) ·
larryjordan.com/articles/animate-subtitles-in-davinci-resolve-20 ·
forum.blackmagicdesign.com/viewtopic.php?p=1136762 · support.apple.com/guide/final-cut-pro/ver00e40835d ·
capcut.com/desktop/captions-for-video · descript.com/tools/video-caption-generator ·
submagic.co/blog/how-to-make-alex-hormozi-captions · opus.pro/blog/tiktok-caption-subtitle-best-practices ·
blitzcutai.com/blog/tiktok-caption-trends-2026 · adaptlypost.com (zones sûres 2026) ·
remotion.dev/elements/overlays/social-safe-zones · backlothelp.netflix.com (guide de style des sous-titres) ·
github.com/grovesNL/glyphon · github.com/linebender/parley · linebender.org/blog/tmil-25

---

## V4. Fondus, transitions et vitesse

### Fondus en poignées

Ce que font les autres :
- **Final Cut** : poignées aux coins des clips audio, forme au clic droit ; vidéo par keyframes d'opacité.
- **Resolve** : poignées audio **et** vidéo ; vidéo en linéaire seulement.
- **Premiere** : pas de poignées natives ; transitions Gain constant, Puissance constante (défaut), Exponentielle.
- **Descript** : poignée à chaque bord et chaque coupe, micro-fondus anti-clic automatiques.

Décisions :
- **Poignées aux deux coins supérieurs** de chaque clip, audio et vidéo, au survol. Info-bulle de
  durée (secondes et images), magnétisme sur les images.
- **Formes** au clic droit : audio Linéaire, **Puissance constante (défaut)**, S, Exponentielle ;
  vidéo Linéaire, **S (défaut)**, Ease out.
- **Ligne de volume** (rubber band) sur les clips audio : glisser verticalement règle le volume,
  Alt-clic pose une keyframe. Même chose pour l'opacité (option d'affichage).
- **Micro-fondus anti-clic** de 3 ms à chaque coupe audio, dans le mixeur, désactivables (Avancé).
- Raccourcis (registre) : fondu entrant et sortant de durée par défaut (0,5 s) sur la sélection.

### Transitions

- La règle de `02` interdit le chevauchement sur une piste : une transition est posée **sur une
  coupe** et utilise la matière au-delà des points d'entrée et de sortie. Sans matière, l'UI le dit
  et propose de raccourcir.
- **Transitions livrées** : fondu enchaîné, fondu au noir et au blanc, poussée, glissement, zoom,
  balayage, flou (réutilise le flou de V6, arrive avec lui). Audio : fondu enchaîné en puissance
  constante. Chacune avec durée, direction et easing.
- Panneau **Transitions** (colonne de gauche) : vignettes animées, glisser sur une coupe ; raccourci
  pour la transition par défaut sur la coupe la plus proche.

### Vitesse

- **Vitesse constante** de 10 % à 1 000 %, avec maintien de la hauteur du son (filtre `atempo` de
  FFmpeg, LGPL) ; durée du clip recalculée (ripple ou pas, selon le mode).
- **Lecture inverse**, **arrêt sur image** (crée un clip image fixe à la tête de lecture).
- **Rampes de vitesse** : courbe de vitesse sur le clip, préréglages en vignettes (Montage, Héros,
  Balle, Saut, Flash, comme CapCut), points éditables. Interpolation des images par répétition
  (l'interpolation optique est hors V1).

### Recadrage et incrustation

- **Recadrage** (haut, bas, gauche, droite, avec arrondi des coins) dans l'Inspector et par
  poignées dans le viewer.
- **Incrustation (PiP)** : positions rapides (coins) en un clic, bordure et ombre en option.

### Modèle et commandes

`ClipProps` reçoit `fade_in` et `fade_out` (`Fade { duration, curve }`, multipliés aux keyframes ;
invariant `fade_in + fade_out ≤ duration`), `crop`, `speed` (constante ou courbe), `reversed`.
Commandes : `SetClipFade`, `AddTransition`, `RemoveTransition`, `SetTransitionParams`,
`SetClipSpeed`, `SetSpeedRamp`, `ReverseClip`, `FreezeFrame`, `SetCrop`. La demande de `06` « Fais un
fondu de 1 s à la fin de la musique » devient une seule commande.

### Critères

- Fondu sortant de 1 s en puissance constante : gain à mi-fondu à −3 dB ± 0,5 (test du mixeur).
- Coupe franche entre deux clips audio : aucun clic audible, pic à la jonction sous le seuil (test).
- Vitesse 200 % puis 50 % : synchro A/V tenue, son sans changement de hauteur.
- Export identique à la preview pour fondus, transitions et rampes.

### Sources

support.apple.com/guide/final-cut-pro/ver39580fed · support.apple.com/guide/final-cut-pro/ver66d503b23 ·
manuel Resolve 18.6, part1128 · helpx.adobe.com/premiere-pro/using/audio-transitions.html ·
help.descript.com/timeline/automatic-microfades · capcut.com/tools/speed-ramp

---

## V5. Keyframes et easing

Le modèle a déjà les keyframes sur toute propriété, avec un easing par keyframe qui s'applique au
**segment qui suit** (`crates/core/src/animation.rs`). Le POC n'a que le losange dans l'Inspector et
des points sur le clip. V5 rend tout ça agréable pour un débutant et complet pour un pro.

### Ce qu'on observe

- **Débutants** : ils comprennent « valeur à un instant » et « lent au début / à la fin » en
  vignettes. Ils ne comprennent pas le graphe de vitesse, la distinction spatial / temporel ni
  l'« influence » d'After Effects.
- **CapCut** : losange à côté de la propriété (comme Bobine) + préréglages de courbe en vignettes.
  Le geste d'un clic, puis une vignette, marche.
- **Jitter** : préréglages d'easing avec un curseur d'**intensité**, easing doux par défaut. Le plus
  accessible.
- **Flow** (extension After Effects, très populaire) : son succès vient des vignettes, de
  l'application en un clic et des bibliothèques sauvegardées, plus que de la puissance de l'éditeur.
- **Premiere** : plainte n°1, la position crée des trajectoires courbes inattendues (Bézier spatial
  automatique par défaut). **Apple Motion** : le mode enregistrement global, qu'on oublie de couper.
- **Figma** : ressorts réglés par un seul curseur « rebond ». **Resolve 21** : boîte pour étirer une
  sélection de keyframes, inversion, édition sur plusieurs clips.
- Les pros veulent : saisie numérique de la courbe, copier/coller d'easing, mise à l'échelle de la
  durée d'un groupe.

### Trois niveaux

**Niveau 1 : préréglages (par défaut)**
- Sélectionner une keyframe ou le segment entre deux keyframes, puis un popover : **8 vignettes
  animées** (une bille se déplace au survol), appliquées en un clic :

  | Vignette | Courbe | cubic-bezier |
  | --- | --- | --- |
  | Linéaire | Linear | 0, 0, 1, 1 |
  | Doux | Ease In-Out | .42, 0, .58, 1 |
  | Démarre lentement | Ease In | .42, 0, 1, 1 |
  | Freine | Ease Out | 0, 0, .58, 1 |
  | Rapide puis stop | Expo Out | .16, 1, .3, 1 |
  | Dépassement | Back Out | .34, 1.56, .64, 1 |
  | Anticipation | Back In | .36, 0, .66, −.56 |
  | Maintien | Hold | (variante du modèle) |

- **« Plus… »** : Sine, Quad, Cubic, Quart, Quint, Expo (entrée, sortie, les deux), Back In-Out,
  Material standard (.2, 0, 0, 1), ressorts. Valeurs d'easings.net, à recontrôler en implémentant.
- **Curseur d'intensité** (Jitter) : interpole entre le linéaire et la courbe choisie.
- Easing par défaut d'une nouvelle keyframe : **Doux** pour les propriétés visuelles, **Linéaire**
  pour le volume.
- Le spatial n'est pas exposé : une trajectoire de position est **droite** par défaut, seul le temps
  est easé. Les trajectoires courbes arrivent en V7, par choix explicite.

**Niveau 2 : keyframes sur la timeline**
- Résumé des keyframes toujours visible sur le clip.
- Chevron sur le clip : **lignes de propriétés dépliables** sous le clip, seulement les propriétés
  animées.
- Forme du point selon l'easing sortant : losange = linéaire, rond = easé, carré = maintien.
- **Inspector** :
  - losange plein sur une keyframe, contour si la propriété est animée, vide sinon ;
  - champ teinté quand la propriété est animée. Modifier sa valeur hors d'une keyframe en crée une
    (auto-key implicite, comme CapCut et After Effects) ;
  - **pas de mode enregistrement global** (la plainte d'Apple Motion) ;
  - « Réinitialiser » propose : remettre la valeur, ou supprimer toute l'animation (annulable).

**Niveau 3 : courbes (Avancé)**
- Éditeur cubic-bezier : carré avec 2 poignées, saisie de 4 nombres, aperçu par une bille et par la
  vraie valeur. Dépassement autorisé (y hors de [0, 1]).
- **« Enregistrer comme préréglage »** : bibliothèque d'easings de l'utilisateur, dans la config de
  l'app (pas dans le projet), exportable en JSON (prépare la marketplace).
- **Ressorts** : nouvelle variante `Easing::Spring { bounce }` (un seul curseur, comme Figma), dont
  la durée est celle du segment. Elle donne aussi Rebond et Élastique, qu'un cubic-bezier seul ne
  sait pas faire. Changement de modèle : `format_version` + migration.
- Un vrai graphe de valeur multi-keyframes reste hors V1 (`IDEAS.md`).

### Interactions et raccourcis

- Sélection : clic, Maj/Ctrl+clic, rectangle dans les lignes dépliées.
- Glisser dans le temps avec magnétisme (tête de lecture, autres keyframes, bords, marqueurs) ;
  Maj désactive le magnétisme ; info-bulle du décalage.
- **Alt+glisser** un bord de sélection : étire ou resserre la durée du groupe.
- `Alt+←/→` décale les keyframes sélectionnées d'une image (quand des keyframes sont sélectionnées,
  sinon le décalage de clip actuel).
- `[` et `]` : keyframe précédente et suivante (J/K sont pris par la lecture).
- `F9` : Doux ; `Maj+F9` : Démarre lentement ; `Ctrl+Maj+F9` : Freine (repris d'After Effects).
- Copier/coller des keyframes à la tête de lecture, temps relatifs conservés, collables sur un autre
  clip. « Copier l'easing / Coller l'easing » sur une multi-sélection. Inverser l'ordre. Supprimer.
- Indicateur sur le bord du clip quand un trim cache des keyframes.
- Tout dans le registre d'actions.

### Layout Keyframes

Timeline avec les lignes de propriétés dépliées pour tous les clips sélectionnés, éditeur de courbe
en grand sous le viewer, trajectoires affichées dans le viewer. Les mêmes outils restent accessibles
depuis le layout Montage, en plus petit.

### Commandes

`SetKeyframe` et `RemoveKeyframe` existent. Nouvelles : `SetKeyframeEasing` (plusieurs keyframes),
`MoveKeyframes`, `ScaleKeyframes`, `PasteKeyframes`, `ReverseKeyframes`, `ClearAnimation`.
L'agent peut ainsi répondre à « fais entrer le titre avec un rebond » ou « adoucis toutes les
animations du clip ».

### Critères

- Un novice anime une position avec un easing Dépassement en moins d'une minute, sans aide.
- 20 keyframes sélectionnées, étirées à 200 % puis annulées : une transaction chacune, Ctrl+Z exact.
- Ressort : rendu export = preview ; ancien projet sans `Spring` rouvert sans changement (migration).

### Sources

helpx.adobe.com/after-effects/using/speed.html ·
helpx.adobe.com/after-effects/desktop/animate-in-after-effects/animation-keyframes/keyframe-interpolation.html ·
community.adobe.com (interpolation spatiale linéaire par défaut dans Premiere) ·
support.apple.com/guide/final-cut-pro/ver8e3f1f04 · support.apple.com/guide/motion/motn1474a02c ·
jayaretv.com (éditeur de keyframes de Resolve 21) · capcut.com/tools/speed-ramp ·
help.figma.com (easing et ressorts) · rive.app/docs/editor/animate-mode/interpolation-easing ·
jitter.video/changelog/2023-11-08-easings-intensity · aescripts.com/flow · easings.net

---

## V6. Effets, couleur et audio

### Effets procéduraux

Chaque effet est un **shader WGSL** dans `crates/render`, sans vidéo ni image de stock. **3
préréglages** chacun, **tous les paramètres** réglables et keyframables (Avancé replié). Un curseur
« Intensité » module tous les paramètres d'un coup.

**Déterminisme** : tout aléatoire (shake, grain, glitch) vient d'une **graine stockée dans le
modèle** et du temps de la séquence. Export = preview, projet rouvert = même image.

Il n'existe aucun classement public de popularité des effets. La liste croise les tendances CapCut
2026 (glitch, RGB split), les catalogues de plugins (Sapphire, Universe, FilmConvert) et les besoins
des créateurs. Les valeurs des préréglages sont des propositions, à régler à l'œil.

| Effet | Paramètres principaux | 3 préréglages | Passes |
| --- | --- | --- | --- |
| Shake caméra | amplitude (px), fréquence (Hz), rotation (°), zoom de compensation, décroissance, graine | Main levée (2 Hz, 8 px, 0,3°) · Impact (12 Hz, 40 px, décroît en 0,3 s) · Séisme (18 Hz, 80 px, 3°) | 0 (modifie la matrice) |
| Flou gaussien | rayon, qualité | Léger (4) · Arrière-plan (15) · Fort (40) | 2 séparables |
| Flou directionnel | angle, longueur | Vitesse (20) · Swipe (60) · Fulgurant (120) | 1 |
| Flou radial / zoom | centre, force | Punch · Warp · Hyper | 1 |
| Glow | seuil, rayon, intensité, teinte | Doux · Néon · Rêve | 3 (flou partagé) |
| Aberration chromatique | décalage, linéaire ou radial, atténuation | Lentille · Glitch · Extrême | 1 |
| Grain et VHS | taille, intensité, couleur ; VHS : lignes, bavure chroma, tracking | 35 mm fin · 16 mm · VHS | 1 |
| Vignette | intensité, rayon, douceur, rondeur | Subtile · Cinéma · Tunnel | 1 |
| Glitch | intensité, taille des blocs, fréquence, RGB split, graine | Micro · Numérique · Chaos | 1 |
| Distorsion de lentille | k1, k2, zoom auto | Grand-angle · Fisheye · Coussinet | 1 |
| Pixelisation | taille des cellules, forme | Léger · Censure · Rétro 8-bit | 1 |
| Netteté | force, rayon | Léger · Net · Croquant | 1 |

Ordre : effets à 1 passe et shake, puis flou gaussien (réutilisé par le glow, l'ombre portée des
textes et la transition flou). Hors V1 : miroir et tuiles, light leak, effets temporels (écho,
traînées, vrai flou de mouvement).

### Couleur

- **Correction de base** : exposition, contraste, hautes lumières, ombres, saturation, vibrance,
  température, teinte. En espace linéaire (compositing de M2).
- **LUT** `.cube` importées (texture 3D, 1 passe), intensité réglable.
- **Filtres** : une dizaine de « looks » livrés (chaud, froid, noir et blanc, délavé, ciné…), chacun
  étant un préréglage de correction + LUT procédurale, donc modifiable.
- **Clé chroma** (vert, bleu, couleur choisie) : tolérance, douceur, suppression du débordement.

### Audio

- **Ducking** : la musique baisse automatiquement sous la voix. Calculé avec la VAD de M5, il produit
  des **keyframes de volume** en proposition (visibles, modifiables, annulables), pas un traitement
  caché. Réglages : atténuation (−12 dB), attaque, relâchement.
- **Réduction de bruit** : RNNoise via `nnnoiseless` (port Rust, licence BSD), intensité réglable,
  dans le mixeur.
- **Égaliseur simple** : préréglages (Voix plus claire, Moins de grave, Téléphone, Radio) + 3 bandes
  en Avancé.
- **Table de mixage** : volume et panoramique **par piste** (nouveau dans le modèle : `Track` n'a
  aujourd'hui que muet et verrou), solo, vumètres par piste et général, loudness intégré (LUFS) du
  mixage, avec la cible du préréglage d'export.

### Scopes

Forme d'onde, vectorscope et histogramme, calculés sur le GPU à partir de l'image composée (un
compute shader, mis à jour à 15 i/s pendant la lecture pour ne pas peser), affichés seulement dans
le layout Colorimétrie ou si on les ouvre.

### Layouts Effets, Audio et Colorimétrie

Elles arrivent avec ce milestone (tableau des layouts de V0). Colorimétrie : viewer avant/après
(curseur de séparation), scopes, correction, LUT, filtres. Audio : pistes audio hautes, table de
mixage, égaliseur, réduction de bruit, ducking. Effets : bibliothèques d'effets et de transitions en
grand, viewer avant/après, pile d'effets du clip.

### UI

- Panneau **Effets** (colonne de gauche) : vignettes animées sur l'image courante du clip, recherche,
  glisser-déposer sur un clip (événements pointer, voir `CLAUDE.md`). Survol d'un préréglage : aperçu
  dans le viewer sans transaction.
- Onglet **Effets** de l'Inspector : pile ordonnable, activer ou désactiver, préréglage, Intensité,
  Avancé avec tous les paramètres et leurs losanges.

### Modèle et commandes

`ClipProps.effects: Vec<Effect>` (`Effect { id, kind, enabled, seed, params }`, paramètres
`Animatable` adressés par `PropPath`), correction de couleur et égaliseur comme effets. Commandes de
`10` : `AddEffect`, `RemoveEffect`, `SetEffectParam`, plus `MoveEffect`, `ApplyEffectPreset`,
`ApplyDucking`.

### Critères

- Rendu export = preview à l'octet près pour chaque effet et préréglage, graine fixe (test).
- 1080p, 5 effets empilés : 60 fps en preview sur la machine de dev ; flou rayon 40 en 4K mesuré.
- Ducking sur l'interview + musique : la musique ne masque jamais la voix (écoute), keyframes
  modifiables à la main.
- Pipelines créés à la première utilisation : RAM au repos inchangée.

### Sources

capcut.com/help · help.maxon.net (Universe Camera Shake) · firecut.ai/blog/top-premiere-pro-plugins-2026 ·
pixflow.net (handheld camera shake)

---

## V7. Motion design, transform et caméra 3D

Reprend « Motion 1 » et « 3D 1 » de `10` pour le transform et la caméra. Couvrir 80 % de ce que les
créateurs font dans After Effects, avec l'approche d'Apple Motion et de Jitter.

### Ce qu'on observe

- **After Effects** : calques 3D plats, caméra à 1 nœud ou à point d'intérêt, outils Orbit / Pan /
  Dolly, profondeur de champ liée au point d'intérêt.
- **Apple Motion** : comportements sans keyframes (Dolly, Sweep, Zoom Layer, Spin, Overshoot…).
- **Screen Studio** : zooms automatiques en blocs sur une piste, Auto ou Manuel.

### Socle

1. **Transform complet** : position X/Y/Z, rotation X/Y/Z, échelle liée ou X/Y, point d'ancrage
   déplaçable dans le viewer. Les matrices 4×4 du renderer le permettent (`10`).
2. **Calques 2,5D** : un interrupteur « 3D » par clip (vidéo, image, texte, forme). Les calques 3D
   partagent la caméra de la composition.
3. **Caméra** : un clip caméra à point d'intérêt sur une piste dédiée, une seule active à la fois.
   Focale, profondeur de champ en option (la plus coûteuse, désactivable en preview).
4. **Préréglages de caméra** qui génèrent des **keyframes éditables** (V5) : Dolly avant et arrière,
   Push, Orbite gauche et droite, Pan, Tilt, Grue, Zoom lent (Ken Burns), Punch-in (110 % en
   2 images).
5. **Parentage et nulls**.
6. **Manipulation directe** : poignées dans le viewer, gizmo 3D, **trajectoire de position** visible
   et courbe par choix explicite (poignées de Bézier), droite par défaut (V5).
7. **Comportements** (procéduraux, graine fixe, `10`) : Tremblement, Rotation continue, Flotter,
   Dépassement. Le shake de V6 et le tremblement partagent le même bruit.

### Commandes

Reprises de `10` : `SetParent`, `AddBehavior`, `RemoveBehavior`, `ApplyAnimationPreset`,
`SetCamera3D`, `SetLayer3D`. Nouvelles : `AddCameraClip`, `ApplyCameraPreset`, `AddNull`.
Demandes de test : « dolly in lent sur le dernier clip », « fais tourner le logo sur l'axe Y pendant
tout le clip », « orbite de 30° autour de l'interview avec un léger flou de profondeur ».

### Critères

- Un préréglage de caméra appliqué puis retouché dans l'Inspector : keyframes normales, annulables.
- 1080p, 10 calques 2,5D animés + caméra : 60 fps en preview sur la machine de dev.
- Export = preview (comportements compris).

### Sources

helpx.adobe.com/after-effects/using/cameras-lights-points-interest.html ·
blog.frame.io/2017/11/15/3d-space-after-effects · support.apple.com/guide/motion ·
jitter.video/product · screen.studio/help

---

## V8. Comptes, abonnement et crédits

### Business model

> **Remplacé le 2026-11-19 par `13-business.md`** pour les offres, les prix et ce qui est gratuit (la
> transcription et la VAD deviennent gratuites). Les sections Comptes, Abonnement hors ligne et Proxy de
> crédits ci-dessous restent valables, précisées par `13` (§8).

Décisions de l'utilisateur : **freemium, tout sauf l'IA en gratuit** ; **pas de BYOK** ; le MCP
reste, le temps d'avoir un modèle économique fiable.

Repères du marché (prix 2026) :

| Outil | Modèle | Prix indicatif |
| --- | --- | --- |
| DaVinci Resolve | Gratuit + Studio en achat unique, sans compte | 295 $ |
| Final Cut Pro | Achat unique, ou Creator Studio par abonnement | 299,99 $ ou 12,99 $/mois |
| CapCut Pro | Abonnement | 7,99 à 19,99 $/mois selon la région [?] |
| Descript | Abonnement + crédits IA | 16 à 65 $/mois |
| Premiere Pro | Abonnement + crédits génératifs | 22,99 $/mois |
| Filmora | Achat unique ou abonnement + crédits IA | 79,99 $ perpétuel |
| Screen Studio | Passé de l'achat unique à l'abonnement | 29 $/mois |

**Offres** (à valider) :

| Offre | Contenu | Prix indicatif |
| --- | --- | --- |
| Gratuit | **Tout le montage** : texte, sous-titres manuels et importés avec tous les styles, transitions, effets, couleur, audio, motion, 3D, export sans filigrane | 0 € |
| Pro | **L'IA** : agent (sidebar, palette, voix) avec des crédits mensuels inclus, transcription et sous-titres automatiques, suppression des silences, propositions IA des sous-titres (mots-clés, emojis, traduction) | abonnement, 8-12 €/mois |
| Crédits | Packs en plus de l'abonnement, affichés en « demandes », valables 12 mois. Prix API +25-40 % (Merchant of Record, fraude, support) | dès 10 € |
| Studio | Cloud de `09` : review, stockage, collaboration, par siège | 12-20 €/mois |

Pourquoi un **abonnement** pour le Pro : l'IA coûte chaque mois (même principe que `09` : on
facture ce qui coûte chaque mois). Un achat unique ne couvre pas des crédits récurrents.

**Ce qui est « IA »** et donc Pro : tout ce qui passe par l'agent, la transcription, la VAD et ce
qui en découle. Exception décidée : le **ducking** (V6) reste gratuit, même s'il utilise la VAD
(c'est un outil de montage).

**MCP gratuit pendant la phase de test** (décision de l'utilisateur) : il ne coûte rien à Bobine et
donne aux testeurs l'agent avec leur propre client (Claude Desktop, Claude Code). Son passage au Pro
se rediscute avec le modèle économique, avant la sortie de l'early access (V10).

**Coût d'une demande à l'agent** (estimation, à mesurer avec le journal : 3 tours, ~15 000 jetons
de contexte par tour, 1 500 en sortie, cache actif) : ≈ 0,06 $ avec Sonnet 5.5, ≈ 0,12 $ avec Opus
5.5, ≈ 0,01 $ avec Haiku 5.5. Une vidéo d'une heure multiplie par 2 ou 3. Les crédits mensuels du Pro
se dimensionnent là-dessus (ex. : 150 demandes Sonnet ≈ 9 $ de coût brut : à recalculer).

**BYOK** : retiré (V2). La recherche montrait qu'il ne coûte rien et plaît aux utilisateurs avertis
(Zed, JetBrains), mais il brouille l'offre et cannibalise les crédits tant que le modèle n'est pas
stabilisé. À reconsidérer plus tard, éventuellement réservé au Pro (comme Raycast).

**Paiement** : un **Merchant of Record** (Paddle, Polar ou Lemon Squeezy, ~5 % + 0,50 $) plutôt
que Stripe en direct : il facture, collecte et reverse la TVA partout (OSS UE au-delà de 10 000 € de
ventes B2C transfrontalières, Royaume-Uni, États-Unis). Pack minimum de 10 € (les frais fixes pèsent
10-15 % sur un pack à 5 €). Franchise de TVA française et réforme en cours : à valider avec un
comptable.

### Comptes

- **Aucun compte pour monter et exporter** (comme Resolve). Le compte sert au Pro, aux crédits et au
  cloud (`09`).
- **Flux** (RFC 8252) : navigateur système, client public avec PKCE, redirection **loopback**
  `127.0.0.1` sur port éphémère (`tauri-plugin-oauth`) en principal, **deep link**
  (`tauri-plugin-deep-link`) en secours. Google et GitHub refusent souvent les schémas personnalisés.
- Fournisseur derrière un OIDC générique, aucun SDK Tauri officiel : Supabase Auth ou Better Auth
  auto-hébergé. Connexion par code à usage unique par e-mail + Google + Apple.
- Jetons dans le trousseau (`keyring`), jamais dans un fichier.

### Abonnement hors ligne

- Droit Pro = **jeton signé** (JWT, clé publique embarquée), vérifié hors ligne, renouvelé en
  arrière-plan, période de grâce de 7 jours sans réseau pour les fonctions IA locales
  (transcription, silences). L'agent demande de toute façon le réseau.
- Abonnement expiré : retour au Gratuit, aucun projet bloqué, les sous-titres et coupes déjà faits
  restent.

### Proxy de crédits

- Service Bobine qui détient la clé du fournisseur LLM, décompte les demandes, applique plafonds et
  limites de débit. Côté app, c'est un `Transport` de plus : la boucle de l'agent ne change pas, les
  tests restent sans réseau.
- Anti-fraude dès le premier jour : compte vérifié, pas de crédits gratuits illimités, plafonds par
  compte, essai lié à une carte ou à une vérification (les abus sur les inscriptions IA vont de 1 sur
  6 à 1 sur 14 selon Stripe ; une rétrofacturation arrive après consommation des jetons).
- Modèle par défaut : Sonnet ; Haiku pour les demandes simples (routage à mesurer).
- Seul le contexte de l'agent transite (borné au M6), jamais les médias. Hébergement en Europe.

### Critères

- Hors réseau et sans compte : tout le montage et l'export fonctionnent ; les fonctions IA affichent
  un message clair (test automatisé).
- Achat chez le Merchant of Record → agent utilisable dans l'app en moins d'une minute.
- Jeton falsifié refusé ; jeton expiré hors ligne accepté pendant la période de grâce (tests).

### Sources

platform.claude.com/docs/en/about-claude/pricing · zed.dev/docs/account/plans-and-pricing ·
manual.raycast.com/ai/byoai · jetbrains.com/help/ai-assistant/2026.2/licensing-and-subscriptions.html ·
polar.sh/docs/merchant-of-record/fees · docs.stripe.com/tax/supported-countries/european-union ·
macrumors.com/2026/01/28/apple-creator-studio-now-available · rfc-editor.org/rfc/rfc8252 ·
docs.rs/crate/tauri-plugin-oauth · better-auth.com/docs/integrations/electron ·
labs.cloudsecurityalliance.org (marché de revente de jetons) · ia.acs.org.au (fraude aux crédits Canva)

---

## V9. Onboarding

### Ce qu'on observe

- **Descript** : projet tutoriel interactif au premier lancement, réouvrable depuis l'aide.
- **Linear** : 7 étapes courtes, on crée de vraies issues. **Arc** : environ 90 s, on essaie au lieu
  de lire.
- Consensus : court, toujours ignorable, centré sur une action réelle.

### Décisions

- **Projet d'exemple** depuis l'écran d'accueil : interview courte avec des silences et une musique
  (dans l'installeur, moins de 15 Mo, ou téléchargé à la demande).
- **Trois actions guidées**, bulles ancrées à l'élément concerné :
  1. `Ctrl+<` ou le bouton agent : « supprime les silences et ajoute des sous-titres », au clavier
     ou à la voix ;
  2. regarder le curseur de l'agent, Appliquer, puis Ctrl+Z pour voir que tout s'annule ;
  3. exporter avec le préréglage Shorts.
- L'étape 1 demande l'IA : elle propose un **essai** du Pro (compte + vérification, V8). Si
  l'utilisateur refuse, le parcours bascule sur une version manuelle (couper, poser un titre,
  exporter).
- **Passer** toujours visible ; « Projet d'exemple » et « Revoir la découverte » dans le menu Aide.
- **États vides** : timeline (« Glissez un clip ici ou demandez à l'agent »), Médias (import et
  formats acceptés), Inspector sans sélection (raccourcis utiles). Une phrase et un bouton.
- **Astuces contextuelles** à la première utilisation d'une fonction, une seule fois. Pas de
  checklist persistante.

### Critères

Cinq testeurs novices : première vidéo exportée (silences supprimés, sous-titres) en moins de
5 min, sans aide. Mesuré à la main, noté dans `docs/milestones/V9.md`.

### Sources

supademo.com/user-flow-examples/descript · candu.ai/blog/linear-onboarding-teardown ·
builtformars.com/company/arc

---

## V10. Early access

- Builds signées et notarisées sur les 3 OS : compte Apple Developer et certificat Windows
  indispensables avant toute vente (`07`).
- Édition **Fondateur** en prévente : prix réduit annoncé comme temporaire (ex. 12 mois de Pro à
  prix réduit), gérée par le Merchant of Record.
- Liste d'attente, démo publique (mode démo du M7), feuille de route publique.
- Canal de mise à jour `beta` (prévu au M7).
- Retours, corrections, puis reprise de l'ordre de `07` : review et liens de partage (`09`), reste de
  Motion 1 (compositions imbriquées, `10`), composants (`08`).

## Démo de fin de V1

1. Lancer l'app : logo, puis écran d'accueil avec les projets récents.
2. Déposer une interview 4K et une musique : toast « réglé sur 4K 25 i/s », layout Montage. Passer par le layout Dérush pour marquer un favori dans l'interview.
3. Maintenir `Ctrl+<` et dire « supprime les silences, ajoute des sous-titres style Pop et baisse la
   musique sous la voix » : curseur de l'agent, liste de commandes, décocher une commande, Appliquer.
4. Corriger un mot des sous-titres, passer le mot actif en jaune.
4 bis. `Ctrl+Maj+C`, pointer deux clips dans la timeline et le logo dans le viewer, puis « Animer » :
   « fais-les entrer en cascade avec un rebond ».
5. Ajouter un titre en tiers inférieur avec une entrée « glisse », easing Dépassement en vignette.
6. Poignées : fondu de 2 s à la fin de la musique ; transition « zoom » sur une coupe.
7. Au clavier : « ajoute un léger shake sur le dernier clip et un dolly in lent » ; ouvrir l'effet,
   passer au préréglage Impact.
8. « Passe ce projet en vertical pour TikTok » : preview, Appliquer, Ctrl+Z, Ctrl+Maj+Z.
9. Exporter en Shorts (sous-titres incrustés) et en SRT.
10. Se déconnecter et couper le réseau : tout le montage fonctionne, l'IA affiche un message clair.
11. Basculer en anglais et refaire l'étape 3 en anglais.

## Ce que ce brief change dans les autres

À répercuter au début du milestone concerné, pas avant :

- `00` : retirer du « hors périmètre » ce que la V1 intègre (comptes, crédits, effets, titres, texte).
- `02` : `Fade`, `Transition`, `Effect`, vitesse, recadrage, `TrackKind::Caption`, `ClipSource::Text`
  et `Shape`, `Easing::Spring`, `ConformStrategy`, caméra et parentage.
- `04` : sélecteur de 7 layouts, Montage par défaut (V0), tokens de mouvement au lieu de « 150 ms max », exception
  `IntlBackslash` pour `Ctrl+<`.
- `06` et `CLAUDE.md` : fin du BYOK dans les builds de release (V2), transport « crédits » (V8).
- `11` : Heroicons Solid au lieu de « Lucide, trait de 1,5 px » ; tokens d'espacement, surfaces et
  mouvement (V0) ; logo animé (V1) ; dégradé IA réservé à l'IA.
- `07` : la V1 s'insère entre le POC et « Après le POC ».
- `10` : V3 et V7 avancent une partie de Motion 1 et 3D 1.

## Questions ouvertes

- **MCP après la phase de test** : reste gratuit ou passe au Pro ? À trancher avant V10.
- Prix du Pro et nombre de demandes incluses : à fixer une fois le coût réel par demande mesuré.
- `Cmd+<` sous macOS avec un clavier français : à vérifier (V2).
- Fournisseur d'authentification et Merchant of Record : un spike d'un jour chacun (Supabase ou
  Better Auth ; Paddle ou Polar).
- ~~Moteur de texte : Parley + Vello ou SDF~~ : tranché par le spike de V3, **Parley + Vello CPU** (mesures et raisons dans `docs/milestones/V3.md`).
