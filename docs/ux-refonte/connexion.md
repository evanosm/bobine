# Connexion dans l'app : étude et parcours refait (2026-11-20)

## Ce qui n'allait pas

- Le compte était caché dans « … » > « Compte et mesure d'usage… » : aucune trace de l'offre ni de
  la personne connectée dans l'interface.
- Lien e-mail seul : il revient sur `127.0.0.1:<port>` (PKCE), donc **ne marche que sur la machine
  qui l'a demandé**. Lu sur un téléphone (cas courant), il mène à une page qui ne fait rien.
- L'e-mail venait avant Google et Apple, alors qu'un fournisseur se fait en un clic.
- Attente du navigateur sans issue : pas de « rouvrir », seulement « Annuler ».

## Ce que font les apps de bureau

| Constat | Source |
| --- | --- |
| Connexion dans le navigateur du système, retour sur `127.0.0.1` à port libre + PKCE : la voie recommandée pour une app native (pas de vue web intégrée, Google la refuse). | RFC 8252, guide « Desktop native sign-in » |
| Les échecs les plus signalés : l'app reste « en attente » après que le navigateur a fini (navigateur par défaut différent, invite bloquée, retour perdu). Il faut une issue visible : rouvrir, revenir, autre méthode. | Forums Cursor, Agiled, DeskTime |
| Repli courant : un **code à usage unique** tapé dans l'app, lisible sur n'importe quel appareil. | DeskTime, guides Supabase |
| Les antivirus de messagerie d'entreprise ouvrent les liens et « consomment » le lien magique ; un code n'a pas ce défaut. | Guides Supabase OTP |
| Supabase met le code dans l'e-mail par `{{ .Token }}` ; sa longueur va de **6 à 10 chiffres** selon le projet (8 par défaut sur les projets récents) : ne pas figer 6. Vérification : `POST /auth/v1/verify` `{type: "email", email, token}`. | Doc Supabase « Passwordless email », retour d'expérience dev.to |

Habitudes courantes des apps grand public (Figma, Linear, Notion, Canva, Descript) : fournisseurs en
premier, puis l'e-mail ; repère « Dernière fois » sur la méthode déjà utilisée ; identité et offre en
haut à droite, un menu pour l'abonnement et la déconnexion.

## Parcours retenu

1. **Barre du haut, à droite** (`components/account/AccountMenu.tsx`) :
   - non connecté : bouton discret « Se connecter » ;
   - connecté (refait le 2026-11-20) : pastille prénom + offre (ou « Essai : N jours », point orange en période de grâce)
     + avatar au dégradé du logo (anneau qui tourne au survol). Le menu s'ouvre sur un billet de pellicule (« Bonjour Evan »,
     adresse, offre avec point rouge qui pulse), puis les compteurs du mois (relus à l'ouverture),
     puis « Voir les offres » ou « Changer d'offre », « Acheter un pack », « Abonnement et factures »
     et « Inviter un ami » (site), « Compte et mesure d'usage… », « Se déconnecter » ;
   - sans services de compte (build sans `.env.app`) : rien.
2. **Fenêtre de connexion** (`SignInFlow.tsx`), étroite, une décision par écran. **En 0.2, e-mail
   seulement** (décision du 2026-11-20) : Google arrive en 0.3 (la commande Rust
   `sign_in_with_provider` est gardée pour lui ; l'UI à reprendre : bouton en premier, écran
   « Continue dans ton navigateur » avec « Rouvrir le navigateur » et « Revenir », repère
   « Dernière fois »). Apple est retiré sans date.
   - adresse : un champ et « Recevoir un code par e-mail » ;
   - code : champ unique (`one-time-code`, chiffres seuls, 6 à 10), un code collé part tout seul,
     « Renvoyer le code » après 30 s, « Changer d'adresse ». Le lien de l'e-mail marche toujours sur
     cet ordinateur : le premier des deux qui aboutit connecte, l'autre s'arrête ;
   - prénom (2026-11-20) : si le compte n'en a pas, dernière étape facultative « Comment tu t'appelles ? », proposé
     d'après l'adresse (`evan.osmont@…` → Evan), « Plus tard » possible ; modifiable dans la fenêtre du compte ;
   - chaque écran s'ouvre sur un billet sombre (étapes, titre, pellicule de la marque, reflet) ;
   - réussite : la fenêtre se ferme, « Bienvenue, Evan. », la barre montre la pastille.
3. Le dépassement du délai du lien (15 min) ne renvoie pas au début : le code reste valable.
4. **Accueil** : « Bonjour Evan » (« Bonsoir » après 18 h) ; **logo de lancement** : « Bon retour, Evan » + offre,
   lus dans `localStorage` (dernier lancement), rien si déconnecté.

## À faire hors du code

- **Modèle d'e-mail du projet hébergé** : recopier `supabase/templates/magic_link.html` dans
  Authentication > Emails > Magic link (sujet « Ton code Bobine »). Sans `{{ .Token }}` dans l'e-mail,
  l'écran du code attend un code qui n'arrive jamais (le lien, lui, marche toujours).
- Vérifier la longueur du code (Authentication > Providers > Email) : tout entre 6 et 10 passe.
- Tester à la main : Google, Apple, code lu sur téléphone, lien sur la même machine, renvoi, mauvais
  code, fermeture pendant l'attente.

## Sources

- [RFC 8252, OAuth 2.0 for Native Apps](https://datatracker.ietf.org/doc/html/rfc8252)
- [Desktop native sign-in (RFC 8252)](https://hermes-agent.nousresearch.com/docs/guides/desktop-native-signin)
- [Supabase, Passwordless email sign-in](https://supabase.com/docs/guides/auth/auth-email-passwordless)
- [Your OTP regex assumes six digits](https://dev.to/incultnitollc/your-otp-regex-assumes-six-digits-supabase-magic-links-dont-33i1)
- [Supabase OTP et liens expirés par les scanners](https://www.guardlayer.io/blog/supabase-otp-expired-email-link)
- [DeskTime, connexion à l'app de bureau](https://help.desktime.com/hc/en-us/articles/25137221687581-Logging-in-to-the-desktop-application)
- [Agiled, connexion à l'app de bureau](https://docs.agiled.app/docs/mobile-desktop/desktop-sign-in)
- [Cursor, app bloquée après la connexion web](https://forum.cursor.com/t/windows-desktop-app-stuck-on-log-in-after-browser-shows-all-set-cursor-callback-fires-but-session-never-completes/172499)
