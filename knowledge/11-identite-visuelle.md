# 11. Identité visuelle et direction artistique

Nom du produit : **Bobine**. Le nom de code `editor` reste dans le code (crates, binaires) tant
qu'aucune décision contraire n'est prise.

Ce brief fixe la marque et la DA de l'interface. Les valeurs vivent dans un seul fichier de
tokens (`ui/src/styles/tokens.css`, voir `04`, section « Design system ») : ce document dit
**quoi** et **pourquoi**, le fichier de tokens dit **combien**.

## Positionnement visuel

SaaS pro et moderne, **AI first**. Références d'esprit : outils pro sombres, denses et calmes,
où la couleur sert à signaler, pas à décorer.

- **Sombre et neutre par défaut.** L'image de l'utilisateur est la vedette : l'interface
  s'efface autour du Viewer. Gris strictement neutres (aucune teinte), pour ne pas fausser la
  perception des couleurs de la vidéo.
- **Le rouge est rare, donc fort.** Il marque ce qui compte maintenant : l'action principale,
  la sélection, la tête de lecture, le focus clavier. Ordre de grandeur : moins de 5 % de la
  surface d'un écran.
- **Le dégradé du logo est réservé à l'IA.** Tout ce qui vient de l'IA ou la déclenche (bouton
  de la palette en mode IA, badge « IA » dans l'Historique, barre de preview d'une transaction
  IA) porte le dégradé orange → rouge. L'utilisateur reconnaît une action IA d'un coup d'œil.
- **Profondeur par la luminosité, pas par l'ombre.** Un panneau surélevé est un gris plus clair.
  Ombres seulement pour ce qui flotte (menus, dialogs, palette, tooltips).

## Logo

Une bobine de film vue en perspective. Fichiers sources dans `knowledge/brand/` :

| Fichier | Usage |
| --- | --- |
| `bobine-logo-gradient.svg` | Version principale : écran d'accueil, à propos, site, icône d'app. Sur fond sombre. |
| `bobine-logo-flat.svg` | Monochrome (blanc dans le fichier) : petites tailles, barre de titre, favicon, fond rouge ou photo, impression une couleur. Peut être recolorée (`currentColor`), uniquement en blanc, `neutral-950` ou `bobine-500`. |

Règles :

- Zone de protection autour du logo : 1/4 de sa largeur, sans texte ni bord.
- Taille minimale : 24 px pour le dégradé (en dessous, les facettes se brouillent), 16 px pour
  le flat.
- Ne pas : déformer, pivoter, changer les couleurs du dégradé, ajouter une ombre ou un contour,
  poser le dégradé sur un fond rouge ou clair chargé (utiliser le flat).
- Logotype : « Bobine » en Inter SemiBold, à droite du symbole, hauteur de capitale ≈ 40 % de
  la hauteur du symbole. Jamais de logotype dans les icônes de l'app (règle « aucun texte dans
  les icônes » de `04`).
- Les icônes d'app (`crates/app/icons/`) sont générées depuis la version dégradé (`tauri icon`).

### Logo animé de lancement (V1)

- **SVG + CSS** en ligne dans `ui/index.html` (ni Lottie ni Rive pour un seul logo), sur fond
  noir (la surface du viewer l'est aussi : transition sans couture).
- Joué **pendant le vrai chargement**, interrompu par un fondu de 200 ms dès `ui:ready`. Jamais
  de délai artificiel ; budget de lancement de `01` (< 2 s) inchangé.
- Les six facettes de la bobine s'allument l'une après l'autre (opacité 0,3 → 1, échelle
  0,94 → 1, ease-out), de 300 à **800 ms au plus**. Si l'UI est prête avant 300 ms, ou avec
  `prefers-reduced-motion`, seul le fondu se voit.
- Pas de rotation : la règle « ne pas pivoter » vaut aussi pour l'animation.

## Couleurs

### Rouge de marque : `bobine`

| Token | oklch | Hex | Usage principal |
| --- | --- | --- | --- |
| `bobine-50` | 97.1% 0.013 13.6 | `#FEF2F3` | (thème clair futur) |
| `bobine-100` | 93.6% 0.032 14.0 | `#FFE2E3` | |
| `bobine-200` | 88.5% 0.061 14.6 | `#FFC9CC` | |
| `bobine-300` | 81.4% 0.106 15.8 | `#FFA6AB` | Texte rouge sur fond très sombre, petites tailles |
| `bobine-400` | 71.5% 0.179 18.5 | `#FF6C77` | Liens, texte d'accent, survol de l'accent |
| `bobine-500` | 64.8% 0.238 21.6 | `#FF2E48` | **Rouge principal** : tête de lecture, sélection, focus, icônes actives |
| `bobine-600` | 58.8% 0.238 23.6 | `#E9002E` | Fond des boutons primaires (texte blanc lisible) |
| `bobine-700` | 51.1% 0.206 23.8 | `#C10023` | Bouton primaire pressé |
| `bobine-800` | 44.4% 0.178 22.0 | `#9F0221` | Bordure de clip sélectionné sur fond sombre |
| `bobine-900` | 39.6% 0.153 21.6 | `#860A1E` | Fonds teintés (bannières, zones de preview) |
| `bobine-950` | 25.8% 0.092 22.0 | `#46070D` | Fond teinté discret (ligne sélectionnée dans une liste) |

```css
@theme {
  --color-bobine-50:  oklch(97.1% 0.013 13.6);
  --color-bobine-100: oklch(93.6% 0.032 14.0);
  --color-bobine-200: oklch(88.5% 0.061 14.6);
  --color-bobine-300: oklch(81.4% 0.106 15.8);
  --color-bobine-400: oklch(71.5% 0.179 18.5);
  --color-bobine-500: oklch(64.8% 0.238 21.6);
  --color-bobine-600: oklch(58.8% 0.238 23.6);
  --color-bobine-700: oklch(51.1% 0.206 23.8);
  --color-bobine-800: oklch(44.4% 0.178 22.0);
  --color-bobine-900: oklch(39.6% 0.153 21.6);
  --color-bobine-950: oklch(25.8% 0.092 22.0);
}
```

### Neutres : gris légèrement chauds (V0)

Depuis V0, les `neutral-*` sont **générés en OKLCH** depuis deux variables (`--gray-hue: 60`,
`--gray-chroma: 0.004`), à la manière de Linear : gris légèrement chauds, très peu saturés, mêmes
luminosités que les neutres de Tailwind. Changer ces deux variables re-teinte toute l'UI. Le
chrome reste atténué, le contenu domine ; autour de l'image, le viewer reste strictement noir.

**Surfaces : 3 niveaux** (`bg` < `surface` < `surface-raised`). L'élévation se marque par une
surface plus claire, pas par une ombre. Liseré intérieur de 1 px à 7 % de blanc
(`--shadow-inset`) pour les surfaces surélevées ; ombres larges et douces (`--shadow-float`)
pour les éléments flottants seulement (menus, palette, barre contextuelle, tiroir).

### Dégradé IA

Repris du logo : `linear-gradient(135deg, #FF6A3D, #FF2E48 55%, #FF1A50)`. Token
`--gradient-ai`. Jamais en fond de grande surface : boutons, badges, bordures, icônes, barre
de progression d'une tâche IA. **Réservé à l'IA** (V0) : bouton agent, proposition,
« réflexion… », curseur de l'agent. Jamais décoratif.

### Tokens sémantiques (thème sombre)

Les composants n'utilisent **que** ces tokens, jamais `bobine-*` ou `neutral-*` directement,
pour qu'un thème clair ou un changement de marque ne touche qu'un fichier.

| Token | Valeur | Rôle |
| --- | --- | --- |
| `bg` | `neutral-950` | Fond de l'app, derrière les panneaux |
| `surface` | `neutral-900` | Panneaux |
| `surface-raised` | `neutral-800` | Champs, cartes, menus, éléments survolés |
| `border` | `neutral-800` | Séparations de 1 px |
| `border-strong` | `neutral-700` | Bordure de champ, séparateurs redimensionnables au survol |
| `fg` | `neutral-100` | Texte principal |
| `fg-muted` | `neutral-400` | Libellés, unités, texte secondaire |
| `fg-subtle` | `neutral-500` | Désactivé, placeholders (pas pour du texte à lire) |
| `accent` | `bobine-500` | Sélection, tête de lecture, focus, état actif |
| `accent-hover` | `bobine-400` | Survol d'un élément d'accent |
| `accent-solid` | `bobine-600` | Fond du bouton primaire |
| `accent-solid-pressed` | `bobine-700` | Bouton primaire pressé |
| `accent-fg` | blanc | Texte sur `accent-solid` |
| `accent-subtle` | `bobine-950` | Fond de ligne sélectionnée |
| `danger` | `bobine-500` | Erreurs et actions destructives (voir ci-dessous) |
| `warning` | `amber-400` | Avertissements (décodage logiciel, proxy manquant) |
| `ok` | `emerald-400` | Succès, export terminé |
| `info` | `sky-400` | Information neutre, tâches en cours |

**Rouge = marque = danger.** C'est assumé, mais il faut lever l'ambiguïté : une erreur ou une
action destructive porte **toujours** une icône (triangle, corbeille) et un libellé explicite.
La couleur seule ne porte jamais de sens (accessibilité daltonisme, voir plus bas).

### Contrastes vérifiés (WCAG 2.1)

| Couple | Ratio | Verdict |
| --- | --- | --- |
| blanc sur `bobine-600` | ≈ 4.7:1 | AA texte normal : fond des boutons primaires |
| blanc sur `bobine-500` | ≈ 3.7:1 | AA grand texte et éléments d'UI seulement : pas de texte courant sur ce fond |
| `bobine-500` sur `neutral-950` | ≈ 5.4:1 | AA : texte d'accent possible |
| `bobine-400` sur `neutral-900` | ≈ 6.5:1 | AA |
| `neutral-400` sur `neutral-900` | ≈ 7:1 | AA (texte secondaire) |
| `neutral-500` sur `neutral-900` | ≈ 3.8:1 | Insuffisant pour du texte : désactivé et placeholders seulement |

## Typographie

- **Satoshi** (Indian Type Foundry, refonte UI du 2026-11-18, décision de l'utilisateur) à la
  place d'Inter : fichier variable officiel (300-900) embarqué tel quel dans
  `ui/src/assets/fonts/`, avec sa licence (ITF FFL 2.0). La licence permet l'usage dans une app
  de bureau, mais interdit de modifier ou sous-ensembler le fichier et de la proposer comme
  police des textes de l'utilisateur : elle sert à l'interface SEULEMENT (les polices du panneau
  Texte restent les polices OFL de `editor-graphics`). Graisse de base 460, 500 pour les
  libellés, 600-700 pour les titres. Le logotype reste en Inter SemiBold (fichiers de marque).
- Chiffres tabulaires (`font-variant-numeric: tabular-nums`) pour timecodes, valeurs
  numériques et mesures : les chiffres ne doivent pas danser pendant la lecture.
- Échelle compacte d'outil pro : 11 px (badges, règle), **13 px (base de l'UI)**, 15 px (titres
  de panneaux, dialogs), 20 px et plus réservés aux écrans d'accueil et vides.
- Mono (`--font-mono`) uniquement pour les détails techniques (codec, chemins, logs).

## Formes, espacement, mouvement

- Grille de 4 px (`--spacing`). Espacements (V0) : 4 / 8 / 12 / 16 / 24 / 32 / 48 px ; marge
  intérieure des panneaux 16 px (`--spacing-panel`).
- Cibles (V0) : 28 px (contrôle standard, `target-sm`), 32 px (actions fréquentes, `target`),
  36-40 px (action principale, `target-lg`). Layout Montage : colonne d'icônes et rail agent de
  48 px (`rail`), Inspector 300 px (`inspector`), sidebar agent 360 px (`sidebar`).
- Rayons (refonte du 2026-11-18) : 4 px (clips, cases), 7 px (boutons, champs, éléments de
  menu), 10 px (cartes de panneau), 12 px (menus, popovers), 16 px (dialogs, palette). Pas de
  forme « pilule » sauf badges.
- Panneaux en **cartes** (refonte du 2026-11-18) : la barre du haut, la colonne d'icônes et les
  gouttières de 6 px sont sur le fond de fenêtre (`bg`), chaque panneau est une carte `surface`
  arrondie avec un liseré intérieur à 6 % de blanc (`.panel-card`). Les angles sont dessinés par
  un masque au-dessus du contenu, pour marcher aussi sur le viewer transparent.
- Pas de bordure autour des contrôles : champs remplis d'un voile blanc (`field`), boutons
  secondaires surélevés (liseré + reflet du haut, `--shadow-control`), survol et pressé par voiles
  (`--color-hover`, `--color-pressed`). Onglets et segmentés : pastille sur le voile, pas de trait
  rouge. Libellés de section en casse de phrase, jamais en capitales.
- Éléments flottants (menus, palette, toasts) : verre sombre (`neutral-850` à 95 % + flou), ombre
  teintée vers le rouge, jamais noir pur. Toasts en bas au centre.
- Focus clavier : anneau de 2 px `accent` avec 2 px de décalage, toujours visible au clavier.
- Icônes (V0, décision de l'utilisateur) : **Heroicons Solid** (`@heroicons/react`, licence
  MIT), formes pleines. Variante **micro** (16 px) dans l'UI dense (timeline, têtes de piste,
  Inspector), **mini** (20 px) dans la colonne d'icônes, la barre du haut et les boutons. Celles
  qui manquent pour la vidéo (aimant, lame, keyframe, waveform, piste, bobine…) sont dessinées à
  la main dans le même style, rangées dans `ui/src/components/ui/icons`. Les composants
  n'importent jamais Heroicons directement : tout passe par ce dossier.
- Mouvement (V0, remplace « 150 ms max ») : tokens `--dur-instant` (0), `--dur-fast` (120 ms),
  `--dur-base` (200 ms), `--dur-slow` (280 ms), courbe `--ease-out`
  (`cubic-bezier(0.23, 1, 0.32, 1)`), jamais d'ease-in. Ressorts sans rebond, sauf le dépôt d'un
  clip (rebond ≤ 0,2). Animer seulement `transform` et `opacity`. `prefers-reduced-motion` ne
  garde que les fondus d'opacité. Usage de chaque durée : `04`, « Design system ». Le dégradé IA
  peut s'animer (balayage lent) pendant une tâche IA en cours, et seulement à ce moment-là.

## Application aux zones clés

- **Timeline** : clips en `neutral-700`/`neutral-800`, waveforms en `neutral-400`. Clip
  sélectionné : bordure `accent` de 1,5 px. Tête de lecture : `accent`, pleine hauteur.
  Marqueurs : `amber-400` (pour ne pas les confondre avec la tête de lecture).
- **Surimpression de preview IA** (`04`) : zones supprimées en hachures `bobine-900` à 60 % +
  bord `accent` ; ajouts et modifications en `sky-400` à 25 %. Barre « Appliquer / Annuler /
  Ajuster » bordée du dégradé IA, bouton « Appliquer » en `accent-solid`.
- **Palette de commandes** : `surface-raised`, ombre, rayon 10 px ; quand la requête part vers
  l'IA, l'icône et la bordure passent au dégradé.
- **Historique** : icône utilisateur en `fg-muted`, icône IA au dégradé.
- **Viewer** : fond strictement noir (`#000`) autour de l'image, aucune couleur de marque à
  l'intérieur du cadre.

## Accessibilité

- Aucune information portée par la couleur seule (icône, forme ou texte en plus), en
  particulier rouge/vert pour les daltoniens.
- Contrastes AA minimum pour tout texte lisible (tableau ci-dessus).
- Focus clavier toujours visible (parcours 100 % clavier exigé par `04`).

## Hors périmètre du POC

Thème clair (les teintes `bobine-50` à `200` sont prévues pour lui), site web et supports
marketing. (Le logo animé de lancement est arrivé en V1, voir « Logo ».)
