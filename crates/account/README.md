# editor-account

**Rôle** : offres (Gratuit, Starter, Pro, Entreprise, Fondateur), crédits du mois par défaut (15, 400, 1 500, 2 500 par siège, Fondateur 600) et vérification hors ligne du jeton de droits signé par l'API Bobine (JWT EdDSA, Ed25519), avec 7 jours de grâce sans réseau. Requêtes du compte (connexion, consommation du mois en crédits, parrainage, achat d'un pack modulable de 5 à 1 000 €) construites ici, envoyées par l'app. Briefs : [knowledge/13-business.md](../../knowledge/13-business.md) (§2 et §8), [docs/compte/credits.md](../../docs/compte/credits.md).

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
| `gpu.rs` | rendu cloud des plugins (`docs/plugins/cloud-gpu.md` §5 et §7 : `min_credits`, `retry_after`, `daily_budget`, `consent_required`, `queued_since`) : `check_op` (params de la table §5.1, champs inconnus retirés), plafonds (`local_limit`), requêtes `/gpu/estimate`, `/gpu/jobs`, `/gpu/jobs/:id/uploaded`, `GET`/`DELETE /gpu/jobs/:id`, lecture des réponses, `refusal` (402 `no_credits`, 409 `busy`, 413 `too_long`/`too_large`, 401 `signed_out`) |
| `consent.rs` | consentements du compte (`docs/compte/consentements.md`) : `GET` / `PUT /v1/me/consents` (`Consents`, `usage: null` = jamais demandé), `is_consent_required` (`403 consent_required`), `consent_page_url` (`<origine>/accord?next=/app/connecte`) |
| `share.rs` | stockage cloud des exports (`docs/compte/partage.md` §4) : requêtes `/share/files` (ouvrir avec `fps`, `/parts` par lots de 100, `/complete`, `DELETE …/upload`) et `POST /share/links` aux réglages proposés (30 jours, ni mot de passe ni adresses, sans téléchargement, filigrane), `GET /share/files/:id` (état `ShareWebState` de la version web), `GET /share/files` lu pour ses compteurs (`ShareSpace`) et `refusal_before` (offre, taille par offre, stockage, liens : refus prévu avant un rendu à partager), ids et URL bornés, `refusal` (403 `plan`, 413 `too_large` avec `limit`, 507 `quota` avec `used`/`limit`, 409 `links_limit`). La gestion des liens vit sur le site |
| `pkce.rs` | PKCE, jetons aléatoires, `random_uuid` (identifiant d'une demande à Bob) |
