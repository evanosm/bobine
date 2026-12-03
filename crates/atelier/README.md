# editor-atelier

**Rôle** : Atelier, l'agent de montage à étages du document d'architecture (`docs/ia/atelier.md`), construit avec
les briques de Bob v2 pour lui être comparé au banc en duel (`crates/app/tests/duel`, `bench/duel/`).

**Entrées** : une demande, les skills cochés, un `AgentHost` (le même que Bob), un `LlmConfig` et un `Transport`.
**Sorties** : une `ValidProposal` (jamais appliquée ici), le message à l'utilisateur, la trace de chaque étage
(index, brief, plan, défauts) en JSON.

| Fichier | Étage |
| --- | --- |
| `index.rs` | PERCEVOIR : index d'événements datés (parole, réactions, actions, plans, musique, sons, parties) depuis transcript, dossier, signaux et sommaire |
| `decide.rs` | DÉCIDER : brief fixe, plan éditorial justifié, révision minimale après la critique |
| `act.rs` | EXÉCUTER : le plan traduit en commandes par les constructeurs de Bob (`assemble`, format court, micro-fondus, sous-titres, titre d'accroche) |
| `critic.rs` | ÉVALUER : contrôles du code (`review::report`) et critique du modèle vidéo sur l'export réel, défauts classés par gravité |
| `call.rs` | Un appel au modèle qui rend UN objet JSON par un outil unique, refus renvoyé au modèle |

**Ne doit pas** :
- être compilée dans l'app (gel de la v1) : seule la dépendance de test de `bobine` l'utilise ;
- écrire une commande à la main côté modèle : le modèle décide, Rust construit ;
- dupliquer un constructeur de Bob : tout passe par `editor_ai::agent` ;
- garder une conversation : chaque étage repart de ses entrées écrites.
