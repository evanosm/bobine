# editor-account

**Rôle** : offres (Gratuit, Starter, Pro, Entreprise, Fondateur), crédits du mois par défaut (15, 400, 1 500, 2 500 par siège, Fondateur 1 000) et vérification hors ligne du jeton de droits signé par l'API Bobine (JWT EdDSA, Ed25519), avec 7 jours de grâce sans réseau. Requêtes du compte (connexion, consommation du mois en crédits, parrainage, achat d'un pack modulable de 5 à 1 000 €) construites ici, envoyées par l'app. Briefs : [knowledge/13-business.md](../../knowledge/13-business.md) (§2 et §8), [docs/compte/credits.md](../../docs/compte/credits.md).

**Entrées** : le jeton (lu dans un fichier du dossier de données par l'app), la clé publique embarquée, l'heure, les réponses JSON de l'API.
**Sorties** : `Access` (offre effective, crédits du jeton, raison d'un retour au Gratuit), `MonthlyUsage` (crédits du mois et des packs), types exportés vers TS.

**Ne doit pas** :
- faire un appel réseau ni lire un fichier : l'app s'en charge ;
- autoriser une dépense ou calculer des crédits achetés : le serveur décompte chaque demande et calcule les crédits d'un pack, le jeton ne sert qu'à l'affichage et au hors-ligne ;
- accepter un autre algorithme qu'EdDSA (`none`, HMAC) ;
- refuser une réponse ou un jeton d'avant les crédits (`serde(default)` sur `credits`, `credits_left`) ;
- bloquer un projet ou une fonction de montage : sans droit valide, l'app retombe sur le Gratuit.

## Modules

| Fichier | Contenu |
| --- | --- |
| `plan.rs` | `Plan`, `Plan::default_credits`, `Quota` (ancienne unité, encore dans le jeton), `REFERRAL_CREDITS` |
| `entitlement.rs` | `Claims` (dont `credits`), `verify` (signature, algorithme), `access` (actif, grâce, gratuit) — testé avec des clés générées |
| `auth.rs` | connexion, `MonthlyUsage` / `CreditUsage`, `Referral`, `buy_credits` (`POST /v1/billing/credits`) |
| `pkce.rs` | PKCE, jetons aléatoires, `random_uuid` (identifiant d'une demande à Bob) |
