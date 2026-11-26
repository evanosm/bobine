# POC logiciel de montage : briefs de dev

Nom du produit : **Bobine** (identité visuelle dans `11-identite-visuelle.md`). Le nom de code `editor` reste utilisé dans le code.

## But du POC

Prouver trois choses, dans cet ordre :

1. On peut faire un éditeur vidéo cross-platform (macOS, Windows, Linux) réellement léger.
2. Une Command API unique peut être pilotée indifféremment par l'interface et par une IA, avec annulation.
3. L'IA « gain de temps » fait gagner un temps réel sur des cas concrets (suppression des silences, palette de commandes en langage naturel).

Si le point 1 échoue au milestone M0, on s'arrête et on revoit la stack avant d'écrire le reste.

Le POC de l'éditeur passe avant tout le reste, y compris l'offre Studio (`09-studio-cloud.md`).

## Principes produit (non négociables)

- **L'IA produit des décisions de montage, jamais des pixels.** Toute action IA se traduit en commandes normales, visibles en prévisualisation avant application, et annulables en un seul Ctrl+Z.
- **Simple par défaut, réglable au pixel près.** Chaque fonction arrive avec des réglages par défaut pertinents. Chaque réglage reste accessible (section « Avancé » repliée par défaut), jamais caché ni verrouillé. Ce principe vaut pour toute la suite, pas seulement pour ce logiciel.
- **Les principes du web appliqués à la vidéo.** Composants réutilisables, variants, auto layout, contraintes, formats traités comme des breakpoints, tokens de marque. Implémentés après le POC (`08-composants-et-layout.md`), mais le modèle de données les anticipe dès maintenant (`02`).
- **La légèreté se mesure.** Budgets chiffrés (voir `01-architecture.md`), vérifiés et reportés à chaque milestone.

## Index des briefs

| Fichier | Contenu | Quand |
| --- | --- | --- |
| `01-architecture.md` | Stack, découpage en crates, flux de données, budgets, i18n, licences | POC |
| `02-modele-et-command-api.md` | Modèle de projet, temps, commandes, transactions, undo, sauvegarde, ce qu'il faut anticiper | POC |
| `03-moteur-media.md` | Import, décodage matériel, proxys, cache, lecture, synchro A/V, cas difficiles (VFR, HDR) | POC |
| `04-interface.md` | Principes UI, layout, timeline, inspector, historique, raccourcis, FR/EN | POC |
| `05-export.md` | Préréglages (YouTube, Shorts, TikTok…) et personnalisation complète | POC |
| `06-ia.md` | Transcription locale, suppression des silences, palette de commandes avec agent BYOK | POC |
| `07-milestones.md` | Ordre de dev, critères go/no-go, démo de fin de POC, distribution aux testeurs | POC |
| `08-composants-et-layout.md` | Composants, variants, auto layout, contraintes, formats, tokens | Après le POC |
| `09-studio-cloud.md` | Offre Studio : review, versioning, cloud, collaboration | Après le POC |
| `10-motion-design-et-3d.md` | Texte, formes, animation, effets, import et intégration 3D : vers un outil tout-en-un | Après le POC (le compositing du POC l'anticipe) |
| `11-identite-visuelle.md` | Marque Bobine : logo, palette, tokens sémantiques, typo, DA de l'interface | POC |
| `12-milestones-v1.md` | Milestones V0 à V10 : refonte UI et vues, accueil et dérush, agent au premier plan (sidebar, sélection, voix, curseur), texte et sous-titres, fondus et transitions, keyframes, effets, couleur et audio, caméra 3D, abonnement et crédits, onboarding, early access | Après le POC, avant le reste de `07` |
| `13-business.md` | Modèle économique (gratuit en local, IA et cloud payants), offres et prix, coûts unitaires, scénarios sur 3 ans, risque solo, API Bobine, mesure, site et tableau de bord | Avant V8 et le site |
| `14-plugins-et-marketplace.md` | Version 0.3 : skills de Bob, post-traitement (agrandissement, ralenti, débruitage), import de plugins (VST3, CLAP, OpenFX, ISF), isolation, ordre de travail | Avant toute la 0.3 |
| `15-open-source-et-licence.md` | Code public en AGPL (expliqué pas à pas), exception des plugins, CLA, marque, revenus (cloud, commission, dons), liste avant publication | Avant le lancement public |

## Hors périmètre du POC

Marketplace et plugins, système de crédits, comptes utilisateurs, étalonnage, effets (hors transform et opacité), motion design et 3D (10), composants et layout (08), offre Studio (09), multicam, smart rendering. (Les mises à jour automatiques sont entrées dans le POC au M7, voir `07` ; les titres et le texte arrivent en V3, voir `12`.)

La Command API doit quand même être conçue pour que plugins, composants, versioning et collaboration puissent s'y brancher plus tard sans la refondre (voir la section « Anticiper l'après-POC » de `02`).

## Plateformes et machines de test

- **macOS Apple Silicon** : machine de dev principale.
- **Windows avec GPU NVIDIA** : seconde plateforme prioritaire, testée à chaque milestone.
- **Linux** : machine prêtée, tests ponctuels à M0, M2 et M7. Best effort : ça doit compiler et tourner, les budgets de performance peuvent être relâchés.

## Interface bilingue

Français et anglais dès le POC (détail dans `01` et `04`). Aucune chaîne affichée n'est écrite en dur dans le code.

## Conventions de dev

- Rust stable, `cargo fmt`, `cargo clippy -- -D warnings`.
- TypeScript en mode strict, pas de `any`.
- Les types partagés Rust → TypeScript sont générés automatiquement, jamais écrits à la main des deux côtés.
- Gestionnaire de paquets front : `pnpm`.
- Un `justfile` à la racine avec au minimum : `just dev` (lance l'app), `just test` (tous les tests Rust et TS), `just bench` (mesures de `01`), `just schema` (régénère schéma et types).
- Chaque milestone livre : le code, les tests, et une mise à jour de `bench/RESULTS.md`.
- Les médias de test ne sont pas versionnés (voir `03-moteur-media.md`).

## Note pour l'agent de code

Le développeur vient du web (TypeScript, React, Next.js) et a de solides bases en algorithmique, mais n'a jamais écrit de Rust. Il relit, teste et valide chaque étape. Le code Rust doit donc rester lisible pour lui :

- Préférer la simplicité à l'élégance : données possédées (`clone` assumé quand ce n'est pas un chemin critique), peu de lifetimes explicites, pas de génériques ni de macros maison sans nécessité réelle.
- `unsafe` uniquement dans les modules de bindings (FFmpeg, interop GPU), chaque bloc commenté avec la raison et l'invariant à respecter.
- Chaque crate a un `README.md` court : son rôle, ses entrées et sorties, ce qu'elle ne doit pas faire.
- Commenter les idiomes Rust non évidents la première fois qu'ils apparaissent (ownership, `Arc<Mutex<…>>`, canaux, `?`), en une ligne.
- Les tests servent de documentation : un test nommé clairement par comportement attendu.
- À la fin de chaque milestone, un court `docs/milestones/Mx.md` : ce qui a été fait, comment le tester à la main, ce qui reste fragile.
- Ne jamais élargir le périmètre : toute idée hors des briefs va dans `IDEAS.md`.
