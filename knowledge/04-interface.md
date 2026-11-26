# 04. Interface

## Principes

- **Simple par défaut, réglable au pixel près.** Chaque panneau montre l'essentiel. Une section « Avancé », repliée par défaut, donne accès à tous les paramètres. Pas de « mode expert » global : la profondeur est là où on en a besoin.
- Chaque valeur numérique s'édite de trois façons : en tapant la valeur, en glissant sur le label (scrub), avec les flèches du clavier (Shift pour un pas plus grand). Les unités sont toujours affichées.
- Chaque réglage a un bouton « Réinitialiser au défaut » visible au survol.
- Le clavier d'abord : un parcours complet (import, montage, export) doit être faisable sans souris. Raccourcis proches de Premiere et Final Cut pour faciliter la migration, stockés dans un fichier JSON éditable (éditeur de raccourcis hors POC).
- Raccourcis compatibles AZERTY et QWERTY : ils sont définis par caractère (`event.key`), pas par position physique, pour que Cmd/Ctrl+Z annule bien sur un clavier français. Exception assumée : J/K/L restent J/K/L quelle que soit la disposition. Exceptions par **touche physique** (`event.code`, notées `code:` dans le JSON des raccourcis) : `Alt+1` à `Alt+7` des layouts (`Digit1`…, en AZERTY les chiffres demandent Maj) et, en V2, `Ctrl+<` / `Cmd+<` de l'agent, déclaré deux fois : par caractère (`mod+<`, qui couvre aussi `Ctrl+Maj+,` en QWERTY US) et par touche physique (`mod+code:intlbackslash`, la touche `<` à droite de Maj gauche en AZERTY). C'est aussi le seul raccourci en deux temps (appui bref, maintien pour parler, double appui) ; avec `Ctrl+Maj+C` (mode sélection de l'agent), les seuls actifs pendant la saisie dans un champ.
- Interface bilingue FR/EN (voir `01`) : chaque texte passe par une clé de traduction, prévoir des libellés jusqu'à 30 % plus longs en français, aucun texte dans les icônes.
- Thème sombre par défaut.
- Toute action de l'UI passe par `dispatch` (voir 02). L'UI n'a aucun état métier propre, seulement de l'état d'affichage (sélection, zoom, panneaux).

## Layout

Layout **Montage**, par défaut depuis V0 (`12`, « Layout Montage ») :

```
┌──┬───────────────────────────────────┬───────────┬───────────┐
│  │                                   │           │           │
│I │            Viewer (~60 %)         │ Inspector │  Agent    │
│c │                                   │ (~300 px, │ (~360 px, │
│ô │                                   │ si sélec- │ repliable │
│n ├───────────────────────────────────┤ tion)     │ en rail   │
│e │  [barre contextuelle flottante]   │           │ de 48 px) │
│s │            Timeline               │           │           │
└──┴───────────────────────────────────┴───────────┴───────────┘
 48 px : Médias, Texte, Sous-titres, Audio, Effets, Transitions (tiroir qui se replie seul)
```

- Le schéma ci-dessus n'est que le layout **par défaut**. L'interface est entièrement personnalisable (voir « Panneaux et layout » ci-dessous).
- Barre du haut, sobre : menus, **sélecteur de layout** (« Montage ▾ »), nom du projet, palette de commandes, Export (seule action principale rouge de l'écran). L'Historique n'y est plus : palette et menu Fenêtre.
- **Sept layouts de travail** (`12`, V0) : Dérush, Montage, Effets, Keyframes, Audio, Colorimétrie, Export, raccourcis `Alt+1` à `Alt+7`, aussi dans la palette et le menu Fenêtre. Un layout n'est qu'un arrangement de panneaux : projet, timeline, sélection, tête de lecture et sidebar agent sont les mêmes partout, et changer de layout est instantané. Un layout n'apparaît dans le sélecteur qu'une fois son milestone livré (V0 : Montage et Export).
- Les workspaces adaptatifs pilotés par l'IA sont hors POC.

## Panneaux et layout

**Au POC (M3)** :

- Chaque panneau (Médias, Viewer, Inspector, Timeline, Historique, Mesures, plus tard Transcription) est déclaré dans un **registre de panneaux** : un id stable, une clé de traduction pour le titre, un composant. Ajouter un panneau = ajouter une entrée au registre, rien d'autre.
- Le layout est un **arbre sérialisable** (JSON) : des splits horizontaux ou verticaux avec des tailles, et des groupes d'onglets aux feuilles. Aucune position en dur dans les composants.
- Redimensionner chaque séparation (souris et clavier), déplacer un panneau par glisser-déposer vers un bord ou dans un groupe d'onglets, fermer un panneau, le rouvrir depuis le menu Fenêtre ou la palette.
- « Réinitialiser le layout » revient au layout par défaut. Un layout invalide ou d'une ancienne version (panneau inconnu) se répare sans planter : les panneaux inconnus sont ignorés, le Viewer et la Timeline sont toujours présents.
- Layouts nommés : enregistrer le layout courant sous un nom, basculer de l'un à l'autre. Depuis V0, les layouts livrés sont les sept layouts de travail ; chacun garde sa personnalisation, se réinitialise, et les layouts de l'utilisateur rejoignent la liste du sélecteur.
- Depuis V0, autour de l'arbre : colonne d'icônes et Inspector contextuel (selon le layout), sidebar agent (partout). Les panneaux d'appoint (Médias, Transcription, Historique, Mesures) s'ouvrent dans le tiroir de la colonne d'icônes ; « Épingler » les ancre dans l'arbre. Seuls dans leur groupe, Viewer et Timeline n'ont pas de barre d'onglets ; « Personnaliser le layout » la fait réapparaître.
- Le layout est de l'**état d'affichage** : sauvegardé par utilisateur dans le dossier de config de l'app, jamais dans le fichier projet ni via `dispatch`, et sans entrée d'historique.
- Le Viewer est une surface wgpu native sous la webview : quand on le déplace ou le redimensionne, la surface native suit le rectangle de son panneau (même mécanisme qu'au M0). Un seul Viewer à la fois pour le POC.
- Fenêtres détachées (multi-écran) hors POC.

**Contrat de panneau** (pour que les panneaux de plugins se branchent plus tard sans refonte) : un panneau lit l'état du projet par les requêtes publiques et n'agit que via `dispatch`. Pas d'accès direct au store d'un autre panneau. Les panneaux internes respectent déjà ce contrat.

**Après le POC** : panneaux créés par l'utilisateur et par des plugins, voir `07`, section « Après le POC ».

## Timeline

- Rendu en canvas (2D ou WebGL), pas un élément DOM par clip, pour rester fluide avec plusieurs centaines de clips.
- Pistes vidéo en haut, audio en bas. Hauteur de piste réglable.
- Outils : Sélection (V), Lame (B). Couper à la tête de lecture : Cmd/Ctrl+B.
- Magnétisme sur la tête de lecture et les bords de clips, activable avec N.
- Trim par les bords, ripple trim avec un modificateur, déplacement entre pistes.
- Zoom fluide (pinch, Alt + molette), centré sur la tête de lecture quand elle est visible (V0), ajuster à la fenêtre (Shift+Z). Barre de défilement horizontale, ligne d'accroche fine pendant le magnétisme.
- Depuis V0 : têtes de piste simplifiées (icône, muet et verrou visibles ; nom, solo et « … » au survol), poignées de trim au survol (zone de 10 px), barre contextuelle flottante au-dessus de la timeline (7 boutons au plus, puis « … »).
- Waveforms sur les clips audio, vignettes sur les clips vidéo (début et fin, plus si on zoome).
- Les clips liés (vidéo + audio) se sélectionnent et bougent ensemble. Alt-clic pour n'en prendre qu'un.
- Marqueurs sur la règle de temps : M pour en poser un à la tête de lecture, double-clic pour le renommer. Ils servent aussi de cibles de magnétisme.
- **Surimpression de prévisualisation** : quand une transaction est en preview (IA), zones supprimées en rouge hachuré, ajouts et modifications en surbrillance, avec une barre « Appliquer / Annuler / Ajuster » et le temps gagné.

## Inspector

- Clip sélectionné : nom, source, in/out, volume (dB), opacité, transform (position, échelle, rotation, ancre).
- Chaque propriété keyframable a un losange à côté de son label : poser ou retirer un keyframe à la tête de lecture, aller au précédent ou au suivant.
- Les keyframes apparaissent comme des points sur le clip dans la timeline (éditeur de courbes hors POC).
- Sélection multiple : édition groupée des propriétés communes.
- Depuis V0, **par intention** : onglets filtrés par type de clip (Vidéo, Audio ; Texte, Effets, Animation avec leurs milestones), 3 à 5 réglages essentiels par onglet puis **Avancé** replié. Une valeur modifiée porte un point et son bouton « Réinitialiser » reste visible. Dans Montage, l'Inspector n'apparaît que lorsqu'un élément est sélectionné.

## Panneau Médias

- Vue liste et vue grille, recherche par nom (et dans les transcripts quand ils existent).
- Badges d'état : proxy en cours, transcription en cours, décodage logiciel, hors ligne.

## Historique

- Liste des transactions avec leur label et leur origine (icône utilisateur ou IA).
- Cliquer sur une entrée revient à cet état.

## Palette de commandes

Ouverture avec Cmd/Ctrl+K. Détail dans `06-ia.md`. Sans IA configurée, elle sert quand même de recherche instantanée dans toutes les actions et tous les réglages.

## Design system

- Tokens (couleurs, espacements, rayons, typographie, durées d'animation) en variables CSS, dans un seul fichier source. Valeurs et règles d'usage : `11-identite-visuelle.md`.
- Composants maison légers. Primitives Radix acceptées pour l'accessibilité (menus, dialogs, popovers, tooltips). Pas de grosse bibliothèque UI.
- Mouvement (V0, remplace « 150 ms maximum ») : tokens `--dur-instant` (0 : palette, sidebar agent, raccourcis, scrub, sélection, tête de lecture, glisser), `--dur-fast` (120 ms : survol, clic, toggles), `--dur-base` (200 ms : menus, popovers, infobulles), `--dur-slow` (280 ms : panneaux, écran d'export), courbe `--ease-out` (jamais d'ease-in). Animer seulement `transform` et `opacity`. Plus une action est fréquente, moins elle s'anime. `prefers-reduced-motion` coupe tout sauf les fondus d'opacité ; pendant la lecture, `body.playing` coupe flou et animations décoratives. Jamais bloquantes. Détail dans `12`, V0.

## Critères d'acceptation

- 500 clips sur la timeline : zoom et défilement à 60 fps.
- Désactiver `dispatch` rend l'UI inerte (preuve qu'il n'y a pas de logique métier cachée côté frontend).
- Parcours import → montage → export réalisable entièrement au clavier.
- Chaque réglage exposé a une valeur par défaut documentée et un bouton de réinitialisation.
- Déplacer, redimensionner, fermer et rouvrir chaque panneau, puis relancer l'app : le layout est restauré à l'identique. Un fichier de layout corrompu donne le layout par défaut, sans crash.
- Déplacer ou redimensionner le Viewer pendant la lecture : la surface native suit sans frame perdue visible ni décalage de plus d'une frame.
- Ajouter un panneau de test au registre suffit à le rendre disponible dans le menu Fenêtre et la palette (test automatisé).
