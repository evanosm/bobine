# Refonte UX : direction proposée (2026-11-19)

À valider par l'utilisateur avant tout code. Rapports sources (recherche web, 2026) : `research/` à côté de ce fichier.
Complète l'audit écran par écran de `docs/audit/2026-11-19.md` (constats) : ici, la direction et le plan.

Cadre décidé le 2026-11-19 : refonte de l'UI React, aucun changement de moteur ; « simple d'abord, pro à la demande » ;
macOS d'abord ; recherche, puis validation, puis agents.

## 1. Constat en cinq lignes

- Premier écran : 6 à 7 zones et environ 65 à 80 contrôles avant toute sélection. Cible : moins de 25.
- Effets, Texte, Mixage, Sous-titres sont atteignables par 4 chemins (colonne d'icônes, layouts, menu Fenêtre, palette).
- Inspector : jusqu'à 11 onglets. Fondu, volume, vitesse réglables à 3 endroits.
- Composants recopiés (Row ×5, Segmented ×2, Toggle ×2, ~50 `<button>` bruts, pas de Dialog commun) : chaque écran a sa propre physique.
- L'app trahit le web : curseur main, texte sélectionnable, rebond de page, aucun menu natif macOS.

## 2. Principes (ce qui tranche les débats)

1. **Un seul espace de travail.** Pas de « pages » à la Resolve. Ce qu'on fait dépend de ce qu'on sélectionne, pas d'un layout choisi d'avance. Les 7 layouts restent, rangés dans « Présentation › Espaces pro ».
2. **Un seul chemin par fonction.** Chaque fonction a une place évidente ; palette et raccourcis restent des accélérateurs, jamais une seconde interface.
3. **La couleur est au contenu.** Habillage neutre (gris chauds) ; le rouge Bobine pour la sélection et l'action principale ; une teinte saturée par type de contenu (vidéo, audio, texte, forme, sous-titre, effet) sur les clips, pistes, pastilles et onglets de la bibliothèque.
4. **Essentiel, Avancé, Expert.** Chaque réglage a un niveau. On ne voit que l'Essentiel ; le reste se déplie et le choix est mémorisé.
5. **Prévisualiser avant d'appliquer.** Survol d'un préréglage (effet, transition, courbe, style de sous-titre) = aperçu dans le viewer. Proposition IA = fantôme sur la timeline, Entrée applique, Échap annule, application clip par clip possible.
6. **Tout geste répond en moins de 100 ms**, toute animation est interruptible, rien d'animé au-delà de 300 ms dans l'outil. Les animations riches sont réservées aux moments rares (ouverture, fin d'export, découverte).
7. **Un préréglage devient des keyframes visibles.** Jamais de boîte noire : on part d'un préréglage, on l'affine.

## 3. L'écran par défaut

```
┌─ ● ● ●  Projet ▾ ───────────── [ Demander ou chercher  ⌘K ] ──────── ▶ Exporter ┐
│ ┌Ajouter┐ ┌──────────────────────────── viewer ───────────────┐ ┌ Inspector ─┐  │
│ │ Médias│ │                                                   │ │ (si sélec- │  │
│ │ Texte │ │                                                   │ │  tion)     │  │
│ │ Sons  │ │                                                   │ │ Essentiel  │  │
│ │ Sous- │ │                                                   │ │ ▸ Avancé   │  │
│ │ titres│ └──────────── ◀◀  ▶  ▶▶   00:01:12:04 ────────────┘ └────────────┘  │
│ │ Effets│  ┌ barre contextuelle (selon la sélection) : Couper · Vitesse · Fondu ┐  │
│ └───────┘  ├──────────────── timeline magnétique pleine largeur ──────────────┤  │
│            │ ▇▇▇ vidéo bleue ▇▇▇▇▇ ▇▇▇ texte violet ▇▇  sous-titre jaune ▇▇   │  │
│            │ ≈≈≈≈≈≈≈≈≈ audio vert ≈≈≈≈≈≈≈≈≈≈≈≈≈≈≈≈≈≈≈≈≈≈≈≈≈≈≈≈≈≈≈≈≈≈≈≈≈≈≈≈≈  │  │
└───────────────────────────────────────────────────────────────── ◉ Bobine ───────┘
```

- **Barre du haut (5 éléments)** : feux tricolores intégrés, nom du projet (menu : renommer, compositions, formats), champ « Demander ou chercher », bouton Exporter. Langue, thème, layouts passent dans le menu natif et les Réglages.
- **Bibliothèque « Ajouter »** : une seule colonne qui remplace colonne d'icônes, tiroir et layouts Effets/Audio. Onglets colorés par type. Repliable (⌘1).
- **Viewer** : transport réduit (lecture, image par image, timecode) ; le reste au survol ou dans le menu « … ». Le viewer étroit garde lecture et timecode.
- **Inspector** : n'apparaît qu'avec une sélection, glisse depuis la droite (spring, 220 ms). Sections par intention : Cadre, Animation, Son, Style, Effets. Essentiel ouvert, Avancé replié.
- **Timeline** : pleine largeur, magnétique, en-têtes de piste compacts ; plus la piste est haute, plus le clip montre de détail (nom, puis vignettes, puis forme d'onde, puis keyframes).
- **Agent** : plus de barre latérale permanente. On l'appelle depuis le champ du haut (⌘K : actions d'abord, puis « Demander à Bobine ») ou `Ctrl+<` (dictée). La conversation s'ouvre en panneau flottant à droite, garde son historique par projet, se range dans la pastille « ◉ Bobine » en bas à droite. Ses propositions s'affichent sur la timeline, pas dans le chat.

## 4. Sensation native (charte courte, chiffrée)

| Domaine | Règle |
|---|---|
| Durées | Micro-états 100 à 150 ms ; menus et popovers 120 à 200 ms (sortie ≈ 100 ms) ; panneaux 200 à 300 ms ; jamais plus de 400 ms |
| Courbes | `--ease-out` actuel pour les entrées ; springs (amortissement 1, réponse 0,3 s) pour ce qui se déplace ; rebond léger seulement après un lancer |
| Pressed | `scale(0.97)` en 100 ms ; entrée depuis `scale(0.96)` + opacité, origine au déclencheur |
| Fréquence | Lecture, outils, palette : pas d'animation ou ≤ 100 ms |
| Curseur | Flèche partout ; `text` sur les champs ; jamais la main |
| Sélection | `user-select: none` global, réactivé dans les champs, transcripts, sous-titres |
| Défilement | `overscroll-behavior: none` sur la page ; inertie native dans les listes ; pinch = zoom autour du curseur |
| Menus | Menu natif macOS complet, généré depuis le registre d'actions ; menu contextuel jamais celui du navigateur |
| Fenêtre | Barre de titre `Overlay`, fond de fenêtre posé (pas de flash blanc), affichée après le premier rendu |
| Typo | 4 tailles max ; corps 13 px ; chiffres tabulaires pour timecodes et valeurs |
| Haptique | Retour du trackpad à l'aimantation sur une coupe ou la tête de lecture, au plus une fois par 80 ms |
| Mouvement réduit | Déplacements remplacés par un fondu ≤ 100 ms, testé en entrée et en sortie |

## 5. Choix techniques (rapport `research/research-4-tech.md`)

| Question | Recommandation | Pourquoi |
|---|---|---|
| Client Swift natif ? | **Non pour l'instant.** Rester sur Tauri, + 3 à 4 semaines de « Tauri natif » (menus natifs, Liquid Glass via `window-vibrancy` à prototyper, haptique). Réévaluer après V8. | Réécriture estimée à 28 à 41 semaines pour 35 000 lignes d'UI, puis deux UI à maintenir. Gain : ~70 à 100 Mo de RAM et le flou natif au-dessus du viewer. |
| Motion et texte animé en web ? | **Non.** Garder Parley + Vello comme seule source de pixels ; ajouter des animateurs de texte par lettre, mot ou ligne (décrits en données, calculés en Rust, édités en TS). | Le web casse aperçu = export, ne peut pas passer sous une vidéo (webview au-dessus de wgpu), et exporte la 4K à 5 à 20 images/s contre 1 à 8 ms par image aujourd'hui. |
| Autres briques | Spikes d'un jour avant d'adopter : cache de mots dessinés une fois puis animés sur le GPU ; copie zéro VideoToolbox → wgpu ; Apple SpeechAnalyzer pour la dictée. Ne valent pas leur coût : timeline WebGPU, Rive dans l'UI, nouvelle gestion d'état. | Chiffres estimés, non mesurés. |

Animation de l'UI : garder `motion` (déjà là), ajouter des tokens de spring (`--spring-panel`, `--spring-snappy`) à côté des `--dur-*`.

## 6. Plan de la refonte (lots pour les agents)

Lot 0 en premier (il fige les briques communes), puis les lots 1 à 6 en parallèle, chacun dans son worktree et son `CARGO_TARGET_DIR`.

| Lot | Contenu | Fichiers principaux |
|---|---|---|
| 0. Fondations | Composants partagés (Row, Field, Segmented, Toggle, Dialog, Sheet, Section à niveaux) ; tokens de spring ; règles natives globales (curseur, sélection, défilement, focus, menu contextuel) | `components/ui`, `styles/` |
| 1. Coquille | Barre du haut à 5 éléments, bibliothèque « Ajouter » unique, Inspector qui glisse, layouts rangés en « Espaces pro », agent appelé à la demande | `layout/`, `TopBar.tsx`, `ai/AgentSidebar.tsx` |
| 2. Inspector | Sections par intention, niveaux Essentiel / Avancé / Expert, un seul endroit pour fondu, volume, vitesse | `inspector/` |
| 3. Timeline | Détail selon la hauteur de piste, couleurs par type, propositions fantômes, pinch, haptique ; découpage de `TimelinePanel.tsx` (2 405 lignes) | `timeline/` |
| 4. Viewer | Transport minimal et responsive, contrôles au survol, aperçu des préréglages au survol | `viewer/` |
| 5. Export et accueil | Un écran, un choix évident, détails repliés ; accueil orienté reprise | `export/`, `home/` |
| 6. Natif | Menu macOS généré depuis le registre d'actions, barre de titre Overlay, fond de fenêtre, haptique | `crates/app`, `actions/` |

### Interfaces des lots

- `layout/inspectorFocus.ts` : `focusInspectorSection(id)` (lot 3, barre contextuelle) demande une section de l'Inspector ; `useInspectorFocus()` renvoie `{ sectionId, nonce }` (lot 2). La `Section` partagée (`components/ui/Section.tsx`) qui porte cet `id` se déplie et défile seule jusqu'à être visible.
- `lib/haptics.ts` : `snapFeedback()` à appeler à chaque aimantation (lot 3) ; limité à un appel par 80 ms, il ne fait rien d'autre tant que le lot 6 ne l'a pas relié au trackpad (`createSnapFeedback(fire)`).
- Briques communes (lot 0) dans `components/ui` : `Row`, `Field`, `Segmented`, `Toggle` / `Switch`, `Dialog`, `Section` (niveaux `essential | advanced | expert`, repli mémorisé par id) ; ressorts `SPRING.panel` / `SPRING.snappy` (`styles/springs.ts`, `--spring-*` en CSS).

Vérification de chaque lot : `just lint`, tests ciblés, captures de fenêtre à 1 280 et 1 920 px de large, `prefers-reduced-motion` en entrée et en sortie.

## 7. Hors de cette refonte (à décider ensuite)

- **Composants, formats déclinés et charte de marque** (rapport `research-2-motion.md` §2) : change le modèle (`ClipSource::Component`, `format_version` 3). Proposé comme milestone à part.
- **Idées « réinventer le montage »** (rapport `research-1-montage.md` §3) : brief persistant, relecteur IA qui annote la timeline, journal du « pourquoi », variantes par plan, agent en branche de séquence. Vont dans `IDEAS.md` sauf décision contraire.

## 8. État au 2026-11-19 (intégration des lots 0 à 6 sur `v1`)

**Fait**
- Lots 1 à 6 fusionnés dans `v1` dans l'ordre, sans perte. Conflits résolus : Inspector contextuel (glissement du
  lot 1 + transition seule du lot 2), barre contextuelle (focus de section du lot 2, sans onglets), imports des actions
  (bibliothèque du lot 1 + langues du lot 6), clé `viewer.more` en double retirée.
- Lot 4 refait sur la base V1 (il partait de `main`) : la pastille de transport garde le moniteur source (entrée, sortie,
  placer, ajouter à la fin), et le menu « … » reprend entrée et sortie, marqueur, zoom de l'image, magnétisme, zones
  sûres et qualité de l'aperçu. Pendant la lecture, la pastille s'efface sauf au survol. Icônes du dépôt, pas lucide.
- Retour haptique branché sur l'aimantation de la timeline (glisser, rogner, keyframes, dépôt) : un seul retour en
  arrivant sur une cible (`snapFeedbackOn`, testé).
- `window.toggleLibrary` (⌘1) ajouté au menu natif Fenêtre.
- Section partagée : une demande de focus n'est traitée qu'une fois, même si la section est remontée (défaut signalé
  par le lot 2).
- Inspector, Animation : Entrée et Sortie alignées sur les champs voisins.
- Idées hors refonte ajoutées à `IDEAS.md` (composants et charte, « réinventer le montage »).

**Reste**
- Renommer le projet (aucune commande Rust), feuille `Sheet`, aperçu des préréglages au survol dans le viewer, zoom et
  plein écran du viewer comme actions du registre, durée totale de la séquence (plus affichée dans le viewer).
- Cases à cocher restantes de SilenceDialog et AiSettingsDialog ; palette sur le Dialog partagé ; `ProposalBar` plus
  monté (à supprimer) ; clés devenues inutiles (`layouts.switcher`, `layouts.title`, `text.animations.heading`…).
- Langue et thème encore dans le menu « … » (utile hors macOS) ; layouts nommés absents du menu natif.
- Écran de densité différente : image wgpu décalée après un déplacement de fenêtre (voir CLAUDE.md).

**Vérifié**
- `just lint` : OK (1 info Biome sur `biome.json`, déjà là). `pnpm test` : 63 fichiers, 353 tests passés.
- `cargo test --workspace --no-fail-fast` : 569 passés, 1 échec connu (`an_emoji_sticker_is_drawn`, sticker emoji).
- Captures (macOS, fenêtre de 1 440 px sur écran 1x, puis 1 280 et 1 512 px sur Retina) dans `captures/` : barre du
  haut à cinq éléments, bibliothèque unique à cinq onglets colorés, Inspector par sections qui n'apparaît qu'avec une
  sélection, pastille « Bobine », clips colorés par type, pastille de transport cachée pendant la lecture, export en
  vignettes, palette ⌘K.

**Non vérifié**
- Mouvement (ressorts, entrée et sortie, `prefers-reduced-motion`), menu natif et haptique sur trackpad, ⌘Z dans un
  champ, fenêtre sans flash blanc en thème clair : à faire à la main.
- 1 920 px de large : l'écran de la machine plafonne à 1 512 px.
- Palette dans la séquence de captures automatique : elle n'apparaît pas sur ces images (ouverte seule, elle s'affiche).
