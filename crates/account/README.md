# editor-account

**Rôle** : offres et crédits du compte, et vérification hors ligne du jeton de droits signé par l'API Bobine (JWT EdDSA, Ed25519), avec une période de grâce sans réseau. Requêtes du compte (connexion, consommation du mois en crédits, parrainage, achat de crédits) construites ici, envoyées par l'app.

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
| `gpu.rs` | rendu cloud des extensions : `check_op` (paramètres autorisés, champs inconnus retirés), plafonds locaux, requêtes d'estimation, de création, de dépôt et d'annulation d'un rendu, lecture des réponses, `refusal` (crédits insuffisants, rendu déjà en cours, clip trop long ou trop gros, session fermée) |
| `consent.rs` | consentements du compte : `GET` / `PUT /v1/me/consents` (`Consents`, `usage: null` = jamais demandé), `is_consent_required` (`403 consent_required`), `consent_page_url` (`<origine>/accord?next=/app/connecte`) |
| `share.rs` | stockage cloud des exports : requêtes d'envoi par lots, création d'un lien aux réglages proposés (expiration, ni mot de passe ni adresses, sans téléchargement, filigrane), état de la version web, compteurs d'espace, refus prévu avant un rendu à partager (offre, taille, stockage, nombre de liens) |
| `brand.rs` | kits de marque (docs/compte/kit-de-marque.md) : routes `/v1/me/brand-kits`, logo en base64 jugé sur ses premiers octets (PNG, JPEG, WebP, 1 Mo), ids de kit sûrs ; le nombre de kits permis = `Claims.brand_kits`, sinon `Plan::default_brand_kits` |
| `media.rs` | médias libres pour Bob : requête `GET /media/search?q=&kind=&orientation=` (Bearer = session) ; la réponse est relue par `editor_ai::found` |
| `video.rs` | modèle vidéo de Bob (2026-12-01) : `POST /video/upload` (session d'envoi chez Google, URL HTTPS vérifiée), `POST /video/generate` (`x-bobine-demand-id`), lecture de l'URI du fichier, du JSON et du coût, `refusal` (accord vidéo manquant, fichier en traitement ou effacé, crédits) |
| `pkce.rs` | PKCE, jetons aléatoires, `random_uuid` (identifiant d'une demande à Bob) |
