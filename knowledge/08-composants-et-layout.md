# 08. Composants, layout et formats (après le POC)

Statut : vision et pré-spécification. Rien n'est implémenté dans le POC, mais `02` décrit ce que le modèle doit déjà anticiper.

## Objectif

Appliquer à la vidéo les principes qui ont rendu le design web rapide et cohérent : composants réutilisables, variants, auto layout, contraintes, breakpoints, tokens. Un seul montage doit pouvoir produire tous les formats, et une modification de marque doit se propager partout en un geste.

## Correspondances

| Principe web / Framer | Équivalent vidéo | Exemple |
| --- | --- | --- |
| Composant + instances | Élément graphique animé réutilisable | Un lower third utilisé 12 fois dans une interview |
| Props | Champs éditables par instance | Nom, fonction, couleur d'accent, logo |
| Overrides | Surcharge locale d'une instance | Une instance avec un fond rouge au lieu du fond par défaut |
| Variants | Déclinaisons d'un composant | Clair / sombre, compact / large |
| States | Phases d'animation | Entrée, maintien, sortie |
| Auto layout | Cadre qui s'adapte au contenu | Le fond du titre s'élargit avec le nom |
| Contraintes | Ancrage aux bords de la zone de sécurité | Logo toujours à 40 px du coin haut droit |
| Breakpoints | Formats de sortie | 16:9, 9:16, 1:1, 4:5 |
| Tokens / variables | Brand kit | Couleurs, polices, tailles, durées et courbes d'animation |

## Composants

- Un composant est une mini-composition : ses propres calques (texte, formes, images, médias), ses animations, sa durée de référence.
- Une instance est un clip de la timeline dont la source est `ClipSource::ComponentInstance { component, variant, overrides }`.
- Props typées : texte, couleur, nombre, booléen, choix dans une liste, média (emplacement d'image ou de vidéo).
- Modifier le composant principal met à jour toutes ses instances, sauf les props surchargées.
- Actions : créer un composant depuis une sélection, éditer le principal, réinitialiser les surcharges, détacher une instance.
- Bibliothèque de composants par projet, puis partagée (marketplace).

## Variants et states

- Un variant est une combinaison de valeurs de props de type choix (Style = Sombre, Taille = Compact).
- Chaque composant a trois states d'animation : Entrée, Maintien, Sortie. Durées réglables par instance.
- Allonger une instance sur la timeline allonge le Maintien, jamais l'Entrée ni la Sortie.

## Auto layout

- Cadres avec direction (horizontale, verticale), gap, padding, alignement, et dimensionnement « hug / fill / fixe ».
- Le texte mesure sa taille réelle, et le cadre s'y adapte.
- Moteur de layout envisagé : `taffy` (flexbox et grid en Rust). Mise en forme du texte : `cosmic-text` ou `parley`. À valider par un spike.
- Le layout est recalculé à chaque frame si une propriété animée l'affecte.

## Contraintes et formats

- Une séquence peut avoir plusieurs formats. L'un est le format de base, les autres reçoivent des surcharges, comme les breakpoints d'un site.
- Chaque calque a des contraintes par rapport à la zone de sécurité du format : épinglé à gauche, droite, haut, bas, centré, ou mis à l'échelle.
- Pour les vidéos, le cadrage (position et échelle) peut être surchargé par format, et animé. Le reframe IA remplit ces surcharges automatiquement en suivant le sujet.
- Le viewer bascule d'un format à l'autre en un clic, et un aperçu multi-format montre les trois côte à côte.
- Export : un clic exporte tous les formats avec leurs préréglages respectifs.

## Tokens (brand kit)

- Variables : couleurs, polices, tailles de texte, espacements, rayons, durées et courbes d'animation.
- Modes (clair, sombre) comme dans les variables Figma.
- Les composants référencent des tokens plutôt que des valeurs. Changer un token met à jour tout le projet.
- Un brand kit se partage entre projets, puis avec les autres logiciels de la suite.

## Commandes à prévoir

`CreateComponent`, `UpdateComponent`, `SetInstanceProp`, `ResetInstanceOverrides`, `DetachInstance`, `SetVariant`, `AddFormat`, `SetFormatOverride`, `SetConstraints`, `SetToken`. Toutes passent par `dispatch`, donc l'agent IA peut les utiliser (« mets tous les lower thirds en variante sombre »).

## Questions ouvertes

- Éditer un composant : dans une timeline dédiée, ou directement dans le viewer comme un canvas Figma ?
- Import depuis Figma ou Framer (composants, variables) : faisable et utile dès la v1 ?
- ~~Jusqu'où aller dans le motion design avant que ce soit le rôle de la future app de motion de la suite ?~~ Tranché : le motion design et la 3D sont intégrés à cette app (`10-motion-design-et-3d.md`).
