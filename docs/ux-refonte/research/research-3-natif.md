# Sensation native et fluide sur macOS : charte pour Bobine (Tauri + React)

Date : 2026-11-19. Méthode : quelques recherches web ciblées + connaissances établies (WWDC, HIG, Emil Kowalski, Raycast, Linear).
Niveau de confiance noté par règle : [S] source vérifiée en ligne, [C] convention largement admise / mesure usuelle non re-vérifiée sur source primaire, [B] proposition de budget pour Bobine (à valider à l'œil).
Limite honnête : les recherches n'ont pas ramené les valeurs primaires d'Emil Kowalski ni les chiffres exacts d'Apple ; les nombres marqués [C]/[B] sont à traiter comme points de départ, pas comme citations.

## Sources
- WWDC18 « Designing Fluid Interfaces » (modèle response + damping ratio, interruptibilité) : résumés [Nathan Gitter](https://medium.com/@nathangitter/building-fluid-interfaces-ios-swift-9732bb934bf5), [UIKit spring](https://medium.com/ios-os-x-development/demystifying-uikit-spring-animations-2bb868446773), [exemples SwiftUI](https://github.com/fradser/fluidinterfacesswiftui)
- [HIG Toolbars](https://developer.apple.com/design/human-interface-guidelines/toolbars.md), [WWDC25 session 310 (AppKit, Liquid Glass)](https://developer.apple.com/videos/play/wwdc2025/310/), [bonnes pratiques Liquid Glass](https://dev.to/diskcleankit/liquid-glass-in-swift-official-best-practices-for-ios-26-macos-tahoe-1coo), [notes Liquid Glass](https://morrick.me/archives/10068), [macOS 27 sidebars/toolbars (mjtsai, juin 2026, source tierce)](https://mjtsai.com/blog/2026/06/09/golden-gate-sidebars-and-toolbars/)
- Emil Kowalski : [great-animations](https://emilkowal.ski/ui/great-animations), [cours Animations on the Web](https://emilkowal.ski/ui/building-an-animation-course)
- Tauri natif : [8 conseils look and feel Tauri](https://dev.to/akr/8-tips-for-creating-a-native-look-and-feel-in-tauri-applications-3loe), [window-vibrancy](https://github.com/tauri-apps/window-vibrancy) ([README](https://docs.rs/crate/window-vibrancy/0.5.1/source/README.md)), [tauri-plugin-liquid-glass](https://docs.rs/crate/tauri-plugin-liquid-glass/latest), [issue transparence après bundle](https://github.com/tauri-apps/tauri/issues/13415), [checklist native-feel](https://raw.githubusercontent.com/yetone/native-feel-skill/master/SKILL.md), [démarrage Tauri instantané](https://dev.to/tinyforge/tauri-cold-launch-was-1s-heres-how-i-got-it-to-feel-instant-32lh)

## 1. Charte « sensation native » (36 règles)

### A. Retour et latence
1. Tout clic, touche ou pression donne un retour visible en moins de 100 ms ; cible 16 ms (une frame) pour l'état pressed. [C] Test : capture vidéo 240 fps, ou `performance.now()` entre `pointerdown` et la frame peinte.
2. Aucun travail lourd sur le thread UI pendant un geste : toute opération > 50 ms passe en tâche de fond avec état de progression optimiste. [B]
3. Scrub de la timeline et glisser de clip : positionnés à chaque `pointermove` (pas de debounce), rendu via `transform`, pas de reflow. [B]
4. Une action annulable s'applique immédiatement (optimiste) et propose Annuler, plutôt que de demander confirmation. Dialogue de confirmation seulement pour l'irréversible. [C]
5. Démarrage : fenêtre affichée avec le fond final (pas de flash blanc) en < 300 ms, contenu interactif < 1 s. [B], voir [source Tauri](https://dev.to/tinyforge/tauri-cold-launch-was-1s-heres-how-i-got-it-to-feel-instant-32lh).

### B. Durées et courbes
6. Micro-retours (hover, pressed, focus, coche) : 100 à 150 ms. [C]
7. Apparition de popover, menu, tooltip : 120 à 200 ms ; sortie plus courte (≈ 100 ms). [C]
8. Panneau, sidebar, sheet, changement de layout : 200 à 300 ms. Au-delà de 300 ms, c'est ressenti comme lent dans un outil. Interface d'outil : jamais > 400 ms. [C], cohérent avec le principe « sous 300 ms » d'Emil Kowalski.
9. Courbe d'entrée : ease-out fort, ex. `cubic-bezier(0.23, 1, 0.32, 1)` ou `(0.16, 1, 0.3, 1)`. Jamais d'ease-in pour une réponse à l'utilisateur (déjà verrouillé par `motion.test.ts`). [C]
10. Éléments qui bougent à l'écran d'une position à une autre : ease-in-out ou spring, pas linéaire. Linéaire seulement pour une progression ou un défilement continu. [C]
11. Springs pilotés par geste (WWDC18) : exprimer en réponse (période) + amortissement, pas en durée. Défaut : amortissement 1,0 (sans rebond), réponse 0,3 à 0,4 s. Rebond léger (0,75 à 0,85) uniquement quand le geste a de l'élan (lancer, relâcher un drag). Exemples cités par des sources tierces : sheet 0,8 / 0,3 s, rotation 0,8 / 0,4 s, déplacement 1,0 / 0,4 s. [S pour le modèle, C pour les valeurs]
12. En CSS/Motion : spring équivalent `stiffness 400-500, damping 30-40, mass 1` pour un panneau ; `stiffness 700, damping 40` pour un retour vif. [B]
13. Pressed d'un bouton : `scale(0.97)` à `0.98` en 100 ms, jamais de scale < 0.95 ; hover : changement de teinte, pas de déplacement. [C]
14. Entrée d'un élément : depuis `scale(0.96-0.98)` + `opacity 0`, jamais depuis `scale(0)`. `transform-origin` = point d'ancrage (le bouton qui ouvre le popover), pas le centre. [C, Emil Kowalski]
15. Stagger de listes : 20 à 40 ms entre éléments, plafonné à 6-8 éléments (≤ 250 ms au total). Pas de stagger dans les listes qui se mettent à jour souvent. [C]
16. Fréquence d'usage : une action faite des dizaines de fois par session (lecture/pause, outil, raccourci, palette) n'est pas animée ou ≤ 100 ms. L'animation riche est réservée aux événements rares (ouverture de projet, fin d'export, découverte). [C]

### C. Interruption et continuité
17. Toute animation est interruptible : un nouvel input redirige depuis la valeur courante en conservant la vitesse (springs, pas keyframes figées). Test : déclencher ouverture/fermeture 5 fois en 500 ms, aucun saut visuel. [S, WWDC18]
18. Le geste prime sur l'animation : un drag reprend la main d'un élément en mouvement. [S]
19. Relâcher un drag : projeter l'élan (vitesse × ~0,2 s) pour choisir la cible, comme `UIScrollView.decelerationRate` ; seuil de dismiss par vitesse (≈ 0,11 px/ms) autant que par distance. [C]
20. `prefers-reduced-motion` : remplacer les déplacements par un fondu ≤ 100 ms ; garder les retours d'état. À tester en entrée ET en sortie. [S, règle utilisateur]
21. Seules `transform` et `opacity` s'animent ; `will-change` posé le temps du geste uniquement. [S, règle du dépôt]

### D. États d'interaction
22. Chaque contrôle a 5 états distincts : repos, hover, pressed, focus clavier, désactivé ; plus sélectionné pour les items. Hover seulement sur pointeur fin (`@media (hover:hover)`). [C]
23. Focus clavier : anneau 2 px, couleur d'accent, décalage 1-2 px, visible seulement via `:focus-visible` ; jamais sur clic souris. Les champs de texte reçoivent un anneau d'accent doux (comme macOS), pas un contour rouge navigateur. [C]
24. Cible de clic ≥ 24 px de haut pour une barre d'outils dense desktop (28 px confortable), ≥ 44 pt seulement sur tactile. Zone de hit étendue invisible pour les petites icônes. [C, HIG macOS contrôles 22-28 pt]
25. Curseur : `default` (flèche) sur tout sauf texte éditable (`text`), poignées (`ew-resize`, `grab/grabbing`), liens réels. Jamais `pointer` (main) sur boutons d'app : c'est un marqueur web. [C]

### E. Densité, typographie, hiérarchie
26. Grille d'espacement 4 px (4, 8, 12, 16, 24). Marges de panneau 12-16 px, padding de ligne de liste 6-8 px vertical. Rayon concentrique : rayon intérieur = rayon extérieur − padding. [C, HIG Liquid Glass : concentricité, [WWDC25 310](https://developer.apple.com/videos/play/wwdc2025/310/)]
27. Échelle typographique restreinte : 4 tailles maximum à l'écran. Référence macOS : corps 13 px, secondaire 11-12 px, titre de section 11 px capitales ou 13 px semi-gras, titre de panneau 15-17 px. Pas de 14/15 px « web » pour l'UI d'outil. [C]
28. Ratio de contraste : texte principal ≥ 4,5:1, secondaire ≥ 3:1 sur matériau. Hiérarchie par graisse et opacité (100 % / 60 % / 35 %) plus que par couleur. [C]
29. Chiffres tabulaires (`font-variant-numeric: tabular-nums`) pour timecodes, valeurs, durées, sinon ça saute à chaque image. `-webkit-font-smoothing: antialiased` (sur fond sombre notamment). Satoshi : activer ses features tabulaires si présentes, sinon un chiffre mono pour le timecode. [C]
30. Peu d'éléments : au repos, une barre d'outils ≤ 7 items visibles, un seul bouton primaire par zone, tout le reste en divulgation progressive (menu « … », inspecteur contextuel, survol). Règle de test : un novice nomme chaque élément en < 3 s. [B]

### F. Couleur et matériaux
31. Un accent de marque unique pour la sélection et l'action primaire ; les couleurs sémantiques par type de contenu (vidéo, audio, texte, forme, effet, sous-titre) sont réservées au contenu (clips, pistes, pastilles) et jamais à l'habillage. Garder la DA colorée de Bobine en concentrant la saturation sur le contenu et en laissant le chrome neutre : c'est le choix de Final Cut/Logic/Linear. [C]
32. Couleurs sémantiques : même teinte en clair et sombre avec luminance ajustée (OKLCH), saturation ≥ 60 % pour les clips, 10-15 % d'opacité pour les fonds d'état. [B]
33. Liquid Glass / vibrancy : réservé à la couche de contrôle flottante (barres d'outils, sidebar, palette), jamais au contenu, jamais empilé sur lui-même (conseil Apple, [source](https://dev.to/diskcleankit/liquid-glass-in-swift-official-best-practices-for-ios-26-macos-tahoe-1coo)). Les inspecteurs sont plutôt un fond plein quasi opaque. [S]
34. Ombres teintées marque, 2 niveaux seulement (popover, modale), pas d'ombre sur les cartes au repos. [règle utilisateur]

### G. Divulgation, états vides, gestes, son
35. États vides : une phrase d'action + une seule action primaire + glisser-déposer visible ; jamais un panneau vide. Les listes se remplissent avec un exemple ou un guide au premier lancement. [C]
36. Gestes trackpad : pinch = zoom de la timeline/viewer centré sur le curseur ; défilement à deux doigts avec inertie native (ne pas l'émuler en JS) ; scroll élastique sur le conteneur principal désactivé (voir §2) mais conservé dans les listes ; Maj+molette = horizontal ; clic droit et Ctrl-clic ouvrent le même menu contextuel. [C]
37. Son et haptique : haptique Force Touch (NSHapticFeedbackManager, niveau `alignment`) pour l'aimantation (snap) sur une coupe ou la tête de lecture ; pas de son d'UI sauf fin d'export. Un snap haptique par événement, jamais en rafale (> 1 par 80 ms). [C]

## 2. Ce qui trahit le web dans Tauri et la correction

| Symptôme | Correction |
|---|---|
| Texte sélectionnable partout, glisser fantôme des images | `body { user-select: none; -webkit-user-select: none }`, réactiver sur champs, transcripts, sous-titres. `-webkit-user-drag: none` sur `img`. |
| Curseur main sur les boutons | `cursor: default` global ; `text` seulement sur champs. |
| Rebond élastique de la page entière | `html, body { overflow: hidden; overscroll-behavior: none }` ; chaque panneau scrolle seul. Garder l'élastique natif dans les listes si voulu. |
| Menu contextuel du navigateur (Reload, Inspect) | `contextmenu` intercepté : menu maison, ou menu natif via l'API Menu de Tauri (popup à la position du curseur, apparence AppKit). |
| Menu de la barre macOS pauvre | Construire le menu natif complet (Bobine, Fichier, Édition, Présentation, Fenêtre, Aide) avec raccourcis affichés ; Édition avec Annuler/Rétablir routés vers le moteur. |
| Bip système sur une touche non gérée | Intercepter `keydown` et `preventDefault` ; [problème connu WKWebView](https://dev.to/akr/8-tips-for-creating-a-native-look-and-feel-in-tauri-applications-3loe). |
| Flash blanc au lancement | `backgroundColor` de la fenêtre et du webview posés dans `tauri.conf.json`, fenêtre `visible: false` puis `show()` après premier rendu ; thème clair/sombre synchronisé avec le système. |
| Barre de titre « boîte » | `titleBarStyle: "Overlay"` + `hiddenTitle` + feux tricolores à leur place, zone de glissement `data-tauri-drag-region` ; double-clic = zoom. Garder 28-52 px de marge gauche pour les feux. |
| Latence au clic perçue | Pas de `setTimeout` ni debounce sur pointer, pas de `click` (attend `mouseup`) pour les actions d'outil : agir sur `pointerdown` pour les boutons de transport. Éviter le délai de double-tap (`touch-action: manipulation`). |
| Défilement saccadé / sans inertie | Ne jamais intercepter `wheel` pour du smooth scroll JS ; `will-change: transform` sur le contenu de timeline ; listes virtualisées. |
| Focus ring bleu/rouge navigateur ou absent | `:focus-visible` unique (règle 23), `outline-offset`. Rappel dépôt : règles globales dans `@layer base`. |
| Polices web, rendu plus fin ou plus gras que macOS | `-webkit-font-smoothing: antialiased`, `text-rendering: optimizeLegibility`, tailles 11/13 px, Satoshi pour le branding mais SF (`-apple-system`) pour les champs système si on veut le natif (l'utilisateur préfère Satoshi : à garder, assumé). |
| Transitions de page / layout en fondu lent | Springs interruptibles (règle 17), pas de CSS `transition: all`. |
| Pas de pinch | Événements `gesturestart/gesturechange` (WebKit) ou `wheel` avec `ctrlKey` ; zoom autour du curseur. |
| Fenêtre « plate » sans matériau | `window-vibrancy` (`apply_vibrancy`, ou `apply_liquid_glass` sur macOS 26+) : exige `transparent: true`, `macOSPrivateApi: true` et fond HTML transparent. Attention : API privée, donc refus Mac App Store ; transparence qui disparaît après bundle ([issue](https://github.com/tauri-apps/tauri/issues/13415)). |
| Glisser-déposer natif fichiers vs interne | Déjà géré par pointer events dans Bobine. |
| Dark/light non suivi, accent système ignoré | Lire `prefers-color-scheme` et l'accent via `AccentColor` CSS ou plugin ; au minimum suivre clair/sombre. |
| Pas d'aperçu Quick Look, dock bounce, Touch ID, Spotlight | Intégrations natives à ajouter côté Rust si utiles (NSDockTile pour la progression d'export). |

## 3. Limites que seule une app Swift/AppKit lève

1. Vibrancy derrière du contenu GPU. Avec Tauri, `NSVisualEffectView` se place derrière le WKWebView (reparenté dans la vue de verre). Le viewer wgpu de Bobine est une surface séparée ; l'ordre des couches et la transparence composite entre WKWebView, la couche Metal et le verre sont fragiles et non documentés dans mes sources (aucun résultat sur wgpu, point NON vérifié : à prototyper). Un `NSSplitViewController` natif donne en revanche le verre flottant de la sidebar et l'inspecteur « edge-to-edge » de Tahoe sans bricolage ([WWDC25 310](https://developer.apple.com/videos/play/wwdc2025/310/)).
2. Liquid Glass authentique : réfraction, lensing et adaptation à l'arrière-plan, rayon de fenêtre concentrique aux contrôles de barre d'outils. Un backdrop-filter CSS n'en reproduit qu'une imitation ; `apply_liquid_glass` ne couvre que le fond de fenêtre.
3. Menus et barres d'outils natifs : `NSToolbar` (items, personnalisation, glisser pour réordonner, recherche), menus contextuels avec images et sous-menus natifs, menu Fenêtre/Aide avec recherche. Tauri propose des menus natifs mais pas une vraie `NSToolbar` ni les groupes de glass.
4. Gestes et événements : pression Force Touch, `NSPressureGesture`, rotation et smart-zoom (double tap deux doigts), scroll avec phases (`NSEvent.phase`, momentum) donnant une inertie exacte ; WebKit expose seulement `wheel` et `gesture*`.
5. Texte système : vérification orthographique, dictée, Services, correction automatique, `NSTextView`, accessibilité VoiceOver complète sur la timeline (un canvas n'est pas accessible).
6. Performance : composition cohérente avec Core Animation à 120 Hz ProMotion sans passer par le moteur de rendu WebKit ; animations de layout sans reflow DOM ; mémoire (un WKWebView coûte une centaine de Mo ; budget macOS Bobine 300 Mo déjà serré).
7. Intégrations : plein écran et Stage Manager exacts, tabs de fenêtre natives, Handoff, Share Sheet, Quick Look, NSDockTile, Metal HDR EDR piloté par le système.
8. Distribution : l'API privée de transparence interdit le Mac App Store.

Compromis recommandé : garder Tauri, viser 90 % du ressenti par les règles 1-37 et le tableau §2 ; si la vibrancy derrière le viewer wgpu ou la NSToolbar deviennent bloquantes, la voie hybride est une coquille AppKit (NSSplitViewController, NSToolbar) hébergeant le WKWebView et la surface Metal, plutôt qu'une réécriture totale.

## 4. Références par app (extraits utiles, valeurs non vérifiées en source primaire)
- Linear : chrome neutre, accent unique, états de ligne par couleurs sémantiques, tout au clavier avec palette, animations ≤ 150 ms. Raycast : fenêtre qui apparaît instantanément (< 100 ms), liste dense avec une seule sélection, aucune animation décorative.
- Things 3 : ressorts doux avec amortissement léger, déplacement physique d'une tâche à l'autre, états vides illustrés avec une phrase. Arc/Dia : sidebar rétractable, couleur de fenêtre dérivée du contenu.
- Screen Studio / Pixelmator Pro : inspecteur contextuel selon la sélection, peu de sections, aperçu temps réel pendant l'ajustement. Final Cut / Logic : inspecteur par type de clip, couleurs de rôles (vidéo, dialogue, musique, effets) : modèle direct pour la règle 31.
