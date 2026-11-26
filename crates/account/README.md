# editor-account

**Rôle** : offres (Gratuit, Starter, Pro, Entreprise, Fondateur), quotas par défaut et vérification hors ligne du jeton de droits signé par l'API Bobine (JWT EdDSA, Ed25519), avec 7 jours de grâce sans réseau. Brief : [knowledge/13-business.md](../../knowledge/13-business.md) (§2 et §8).

**Entrées** : le jeton (lu dans un fichier du dossier de données par l'app), la clé publique embarquée, l'heure.
**Sorties** : `Access` (offre effective, quota à afficher, raison d'un retour au Gratuit), types exportés vers TS.

**Ne doit pas** :
- faire un appel réseau ni lire un fichier : l'app s'en charge ;
- autoriser une dépense : le serveur décompte chaque demande, le jeton ne sert qu'à l'affichage et au hors-ligne ;
- accepter un autre algorithme qu'EdDSA (`none`, HMAC) ;
- bloquer un projet ou une fonction de montage : sans droit valide, l'app retombe sur le Gratuit.

## Modules

| Fichier | Contenu |
| --- | --- |
| `plan.rs` | `Plan`, `Quota`, quotas par défaut des offres |
| `entitlement.rs` | `Claims`, `verify` (signature, algorithme), `access` (actif, grâce, gratuit) — testé avec des clés générées |
