# Contribuer à Bobine

Merci de vouloir aider. Bobine est développé par une seule personne, à côté d'un autre travail : les contributions
sont ouvertes **sur invitation** pour l'instant, afin que le projet reste maintenable.

## Signaler un bug ou proposer une idée : bienvenu

Ouvrez une issue sur ce dépôt. Pour un bug, indiquez :

- la version de Bobine (menu À propos) et le système (macOS, Windows, Linux, avec la version) ;
- ce que vous avez fait, ce que vous attendiez, ce qui s'est passé ;
- si possible un média ou un projet minimal qui reproduit le problème (sans données privées).

Une faille de sécurité ne se signale pas dans une issue publique : utilisez « Report a vulnerability » dans l'onglet
Security du dépôt (signalement privé GitHub).

## Proposer du code : après discussion, et avec un CLA

- **Pas de pull request sans discussion préalable.** Ouvrez d'abord une issue qui décrit le changement ; une pull
  request non discutée sera fermée, quelle que soit sa qualité.
- **Un accord de contribution (CLA) sera demandé** avant d'accepter la moindre ligne de code extérieure. Vous restez
  propriétaire de votre contribution, mais vous accordez au projet une licence large sur elle (ce qui permet par
  exemple de publier Bobine dans les magasins d'applications ou sous une autre licence). **Ce CLA n'est pas encore
  en place** : tant qu'il ne l'est pas, aucune pull request extérieure ne peut être fusionnée.
- Les plugins n'ont besoin d'aucun accord : ils vivent dans leur propre dépôt, sous la licence de leur choix (voir
  [`LICENSE-EXCEPTION-PLUGINS.md`](LICENSE-EXCEPTION-PLUGINS.md) et `bobine-plugin-sdk`).

## Si une contribution est acceptée

- `just lint` et `just test` passent (la CI lance les mêmes vérifications).
- Le code suit les conventions du dépôt : Rust simple et lisible, `unsafe` seulement dans les modules de bindings,
  temps en `Flicks` (jamais de flottant), aucun texte affiché en dur (clés dans `ui/locales/*.json`), types TS générés
  par `just schema`.
- Messages de commit en français, format conventionnel (`feat(ui): …`, `fix(media): …`).

---

**In short (English):** bug reports and ideas are welcome as issues. Code contributions are by invitation: open an
issue to discuss first; a Contributor License Agreement (CLA) will be required, and it is not in place yet, so no
external pull request can be merged for now. Report security issues privately through the repository's Security tab.
