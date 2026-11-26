# Bobine v1 : user stories du socle (à relire)

Date : 2026-11-24. Statut : **en relecture**. Décisions de l'utilisateur intégrées le 2026-11-24 : sous-titres et
déclinaison automatique en vertical retirés de la v1 ; transitions de base réglables, texte animé avancé et Linux
(Ubuntu LTS) gardés en P0, keyframes et easing gardés en P1 ; « fini » = vu sous macOS, Windows et Linux ; pas de
cible humaine pour l'instant (le produit vise un usage : un montage rapide, léger, presque une tâche de fond) ; couper
par le texte en P1 ; ce qui sort de la v1 est **supprimé**, pas masqué ; entretiens utilisateurs reportés.

Sources, dans ce dossier :
- [research-marche.md](research-marche.md) : ce que les gens attendent au minimum d'un logiciel de montage, concurrents IA, frustrations.
- [research-cibles.md](research-cibles.md) : segments comparés, personas, jobs, hypothèses risquées.
- [inventaire.md](inventaire.md) : tout ce qui existe dans le code, son état réel, les fragilités.

## 0. Le cadre en une page

**Cible v1 : un usage, pas un profil** (décision du 2026-11-24). Faire du montage rapide et sans prise de tête, dans
un logiciel léger, au point que le montage devient presque une tâche de fond : on lance, Bob prépare, on valide. Pas
de persona ni de segment pour l'instant ; la recherche sur les cibles ([research-cibles.md](research-cibles.md)) reste
une référence pour plus tard.

**Le concept à valider** : « Je dépose mes rushes, je dis à Bob ce que je veux, je fais autre chose ; je reviens, je
valide les coupes, j'exporte. Le logiciel reste léger et ne plante pas. » Le scénario de référence (section 1) part de
20 minutes de rushes parlés, le cas où le dérush coûte le plus de temps.

Ce que le choix « léger » impose : chaque fonction gardée doit justifier son poids (taille de l'installation,
mémoire, temps de démarrage, surface d'interface). D'où la suppression, pas le masquage, de ce qui sort (section 4).

Sous-titres et déclinaison verticale sortent de la v1 alors que la recherche les place haut (66 % des usages d'IA pour
les sous-titres) : à revoir quand les entretiens auront lieu.

**Ce que dit la recherche** (détails et sources dans les rapports) :
- Les usages se concentrent sur peu de fonctions : couper et assembler, enlever silences et ratés, sous-titres (66 % des
  usages d'IA en vidéo), vertical, son propre, export par plateforme. Étalonnage, masques, effets avancés : minorité.
- Premières causes de fuite : prix et fonctions passées en payant (CapCut), crédits opaques (Descript, Opus Clip),
  plantages et pertes de projet, courbe d'apprentissage.
- Freins à l'IA : prix (35 %), confiance et vie privée (17 %), propriété du contenu (42 % inquiets). Seuls 6 % publient
  sans retouche manuelle. L'IA qui propose et qu'on corrige est attendue ; l'IA qui décide seule ne l'est pas.
- Le trou de marché : aujourd'hui il faut combiner Gling ou Recut (silences), Submagic (sous-titres) et un éditeur.
  Un seul outil local, en français, avec une IA au coût lisible, n'existe pas.

**L'existant** : 77 000 lignes de Rust, 68 000 lignes d'UI, environ 1 500 tests. Mais V3 à V7 et toute la 0.3 n'ont
jamais été validées à la main, aucun test de bout en bout, la fermeture de l'app ne protège pas le travail
(`crates/app/src/lib.rs`), chaque geste resérialise tout le projet. On a beaucoup de fonctions et peu de certitudes.

**Règle de cette v1** : moins de fonctions, chacune finie. Une story est **finie** seulement si :
1. elle a des tests automatiques nommés par comportement, dont au moins un sur un vrai média de test versionné ;
2. elle a été **vue et utilisée à l'écran** sous macOS, Windows et Linux (Ubuntu LTS), avec captures dans le milestone ;
3. elle tient ses budgets de performance (section 3) sur la machine de référence ;
4. Bob sait la faire (si c'est une action de montage) ;
5. la doc du milestone et `ETAT.md` sont à jour.

**Priorités** : **P0** = sans ça le concept n'est pas testable. **P1** = la v1 est meilleure avec, à faire si P0 est
fini et validé. **P2** = après la v1. La colonne « Existant » dit d'où on part : *à faire*, *à durcir* (code présent,
non validé), *ok* (validé à la main).

## 1. Le parcours principal

Toutes les stories P0 servent ce parcours, dans cet ordre. C'est aussi le test de bout en bout de la v1.

1. J'ouvre Bobine, sans compte. Je glisse mes rushes (téléphone ou appareil photo).
2. Bobine crée le projet au bon format, transcrit en local.
3. Je demande à Bob (ou je clique) : enlever silences, hésitations et prises ratées. Je vois les coupes proposées, j'en
   retire deux, j'applique.
4. Je retouche à la main : je coupe une phrase, je déplace un plan, j'ajoute une musique sous la voix.
5. Je pose deux transitions et je règle leur durée et leur direction.
6. J'ajoute un titre animé en ouverture, je le règle et je l'enregistre comme modèle.
7. J'exporte la version YouTube. Je publie.

Objectif de mesure (à confirmer quand les entretiens auront lieu) : une vidéo de 20 minutes de rushes traitée en moins de 30 minutes de
travail, sans aide, par quelqu'un qui découvre l'app.

## 2. Les stories

Format : *En tant qu'utilisateur, je veux… pour…* puis critères d'acceptation. « Bob » indique ce que l'agent doit savoir
faire sur la même fonction.

### E1. Ne jamais perdre mon travail (fiabilité)

Première cause de fuite après le prix. Tout le reste repose dessus.

**US-1.1 Sauvegarde continue** · P0 · à durcir (`recovery.rs` existe)
Je veux que mon projet soit sauvegardé sans y penser, pour ne jamais perdre plus de quelques secondes de travail.
- Chaque modification est écrite sur disque en moins de 5 s, sans geler l'interface.
- Une écriture interrompue (coupure, disque plein) ne corrompt jamais le dernier fichier valide (écriture atomique).
- Un indicateur discret dit « enregistré » ; aucune boîte de dialogue « Enregistrer ? » à la fermeture.

**US-1.2 Fermeture sûre** · P0 · fait en 0.3.0 (lot 2a), à valider à la main
Je veux pouvoir fermer la fenêtre ou quitter pendant un export ou une transcription sans rien casser.
- Quitter termine l'écriture en cours, puis demande confirmation seulement si un export ou une analyse tourne.
- Test automatique : fermeture pendant un dispatch, le projet rouvert est identique.

**US-1.3 Reprise après plantage** · P0 · à durcir
Je veux qu'après un plantage, Bobine rouvre mon projet là où j'étais et me dise ce qui s'est passé.
- Un plantage (y compris `panic` Rust) laisse un journal local lisible ; au relancement, proposition de reprise.
- Avec mon accord, le rapport de plantage part à l'équipe (sans média ni chemin de fichier).

**US-1.4 Tout s'annule** · P0 · ok côté cœur, à durcir côté UI
Je veux annuler et rétablir n'importe quelle action, y compris une proposition de Bob appliquée, pour oser essayer.
- Ctrl/Cmd+Z annule toute transaction en un geste, y compris une transaction de Bob de 200 coupes.
- L'historique survit à la fermeture du projet (P1).

**US-1.5 Médias déplacés** · P1 · à durcir
Je veux que Bobine retrouve mes rushes si je déplace le dossier, pour ne pas voir un projet vide.
- Média introuvable : écran clair, bouton « Rechercher dans un dossier » qui relie tous les fichiers manquants d'un coup.

### E2. Démarrer et importer

**US-2.1 S'ouvrir sans compte** · P0 · ok
Je veux monter sans créer de compte, pour essayer avant de m'engager.
- Tout le montage manuel, la transcription locale, les silences et l'export marchent sans compte et hors ligne.

**US-2.2 Projet au bon format, sans réglage** · P0 · à durcir
Je veux que le projet prenne le format de mon premier rush (résolution, cadence, orientation), pour ne rien régler.
- Glisser des fichiers sur l'accueil crée le projet et les place sur la timeline dans l'ordre de prise de vue.
- Un rush vertical de téléphone crée un projet vertical ; un rush 4K 25 i/s, un projet 4K 25 i/s.

**US-2.3 Les fichiers de téléphone marchent** · P0 · à durcir (M2 validé sous Windows)
Je veux importer les fichiers de mon téléphone ou appareil photo sans conversion, pour gagner du temps.
- Supportés et testés sur médias versionnés : H.264, HEVC, cadence variable, HDR iPhone (rendu correct en SDR),
  rotation, 10 bits, audio AAC et WAV.
- Un fichier non supporté donne un message qui dit quoi faire, jamais un plantage.

**US-2.4 Lecture fluide sans y penser** · P0 · à durcir
Je veux une lecture fluide même en 4K sur un ordinateur portable, pour juger mon montage en temps réel.
- Les proxys se créent en arrière-plan sans que j'aie à les demander ; la lecture bascule seule dès qu'ils existent.
- Budget section 3. L'export utilise toujours l'original.

**US-2.5 Reprendre un projet récent** · P0 · ok (V1, à valider)
Je veux retrouver mes derniers projets à l'ouverture, pour reprendre en un clic.

**US-2.6 Bobine sous Linux** · P0 · à faire (livré par la CI, jamais lancé)
Je veux installer et utiliser Bobine sous Linux comme sous macOS et Windows, pour ne pas changer d'ordinateur.
- Paquets AppImage et .deb ; seule distribution garantie en v1 : Ubuntu LTS (Wayland et X11), cartes AMD, Intel et NVIDIA.
- Rendu wgpu sur Vulkan, décodage matériel VA-API quand il existe, sinon logiciel sans plantage.
- Son, transcription, Bob, compte et mises à jour marchent comme sur les autres systèmes.

### E3. Monter à la main

Le minimum d'un éditeur. Bob ne remplace pas ces gestes ; il s'appuie dessus.

**US-3.1 Regarder et naviguer** · P0 · à durcir
Je veux lire, mettre en pause, avancer image par image, naviguer en J/K/L et cliquer dans la timeline, pour trouver
l'endroit à couper.
- Espace, J/K/L (navette), flèches image par image, Début/Fin. Le son suit pendant le glissement de la tête.

**US-3.2 Couper et supprimer en refermant** · P0 · à durcir (`ux-audit` fusionnée, jamais vu à l'écran)
Je veux couper à la tête de lecture et supprimer un morceau sans laisser de trou, pour enchaîner les coupes vite.
- Couper (B ou Cmd+K), Supprimer referme le trou ; une variante garde le trou. Vidéo et son liés restent synchrones.

**US-3.3 Ajuster et déplacer** · P0 · à durcir
Je veux allonger ou raccourcir un plan par ses bords et le déplacer, pour régler le rythme.
- Bords avec aimantation sur la tête de lecture et les autres coupes ; déplacement sans écraser par accident.

**US-3.4 Plan de coupe au-dessus** · P0 · à durcir
Je veux poser une image ou une vidéo au-dessus de ma prise face caméra, pour illustrer ce que je dis.
- Au moins 2 pistes vidéo et 2 pistes audio ; le plan du dessus masque celui du dessous.

**US-3.5 Zoomer dans la timeline** · P0 · à durcir
Je veux zoomer et défiler dans la timeline sans saut, pour passer de la vue d'ensemble à l'image près.
- Pincement, Cmd+molette, touches +/− ; le zoom garde le point sous le curseur.

**US-3.6 Animer avec des keyframes** · P1 · à durcir (V5, jamais validé à la main)
Je veux animer la position, l'échelle, la rotation, l'opacité et le volume d'un clip avec des keyframes, pour donner du
mouvement à mes plans.
- Poser une keyframe à la tête de lecture en un geste ; les keyframes se voient sous le clip, se déplacent, se
  copient et se suppriment ; tout est annulable.
- Un préréglage (« zoom avant », « entrée par la gauche ») crée des keyframes visibles et modifiables, jamais une boîte
  noire.
- Bob : « zoome quand j'insiste » propose des zooms en keyframes sur les phrases visées.

**US-3.7 Choisir et régler l'easing** · P1 · à durcir (V5)
Je veux choisir la courbe d'une animation parmi des vignettes, régler son intensité ou dessiner ma courbe, pour un
mouvement qui a du caractère.
- Vignettes avec aperçu au survol, intensité, ressort ; éditeur de courbe pour l'utilisateur avancé.
- Mes courbes s'enregistrent dans ma bibliothèque et servent d'un projet à l'autre.

**US-3.8 Transitions de base, réglables** · P0 · à durcir (V4 : 7 transitions + flou en V6)
Je veux un petit jeu de transitions courantes (fondu enchaîné, fondu au noir, glissement, poussée, zoom, flou) que je
peux régler, pour adoucir ou rythmer une coupe sans effet tape-à-l'œil.
- Aperçu au survol dans le viewer avant de poser ; durée réglable en glissant sur la timeline (fait le 2026-11-26 :
  un bord de la transition se glisse, aperçu et infobulle pendant le geste, une seule étape d'annulation, même
  commande que l'Inspector donc même resserrement des clips quand la matière manque).
- Réglages par transition : durée, easing parmi quelques vignettes (fait le 2026-11-26 : 4 courbes dessinées, bille au
  survol, clavier ; l'éditeur de courbe arrive avec US-3.7, P1),
  direction, couleur du fondu, position sur la coupe (avant, centrée, après).
- Une transition réglée s'enregistre comme préréglage personnel.
- Bob : « mets un fondu au noir à la fin » ; « même transition sur toutes les coupes de la partie 2 ».

**US-3.9 Le viewer sur un autre écran** · P0 · fait en 0.3.3 (décision de l'utilisateur du 2026-11-25), vu sous macOS seulement
Je veux détacher le viewer dans sa propre fenêtre et la poser sur un second écran, pour voir l'image en grand pendant
que je monte.
- « Détacher le viewer » (menu Fenêtre, palette, « … » du viewer) ; la fenêtre s'ouvre sur l'autre écran s'il y en a un.
  Double-clic ou F : plein écran, Échap en sort.
- La fenêtre principale garde lecture et timecode ; fermer la fenêtre du viewer ou « Rattacher » ramène l'image sans
  arrêter la lecture. Espace, J/K/L et les autres raccourcis marchent depuis la fenêtre du viewer.

### E4. Dérush assisté (le cœur)

C'est la promesse de Bobine. Chaque story existe en clic ET en demande à Bob.

**US-4.1 Transcription locale** · P0 · à durcir (M5, jamais écoutée sur vraie interview)
Je veux que Bobine écrive ce que je dis, sur mon ordinateur, pour chercher et couper par le texte.
- Lancée seule après l'import (réglable), modèle téléchargé au premier usage avec la taille annoncée.
- Français et anglais ; erreurs de mots sous 10 % sur notre jeu de test FR (à constituer : 5 rushes réels).
- Budget section 3. Aucun envoi réseau (testé).

**US-4.2 Enlever les silences, avec aperçu** · P0 · à durcir (M5)
Je veux voir toutes les coupes de silence proposées avant de les appliquer, pour garder la main.
- Les coupes s'affichent sur la timeline en fantôme, avec un compteur « −3 min 12 s sur 21 min ».
- Je retire une coupe d'un clic ; un seul réglage visible (« serré / normal / aéré »), le détail en Avancé.
- Aucune coupe au milieu d'un mot sur le jeu de test (écoute manuelle consignée).
- Bob : « enlève les blancs » produit la même proposition.

**US-4.3 Enlever hésitations et répétitions, au choix** · P0 · à durcir
Je veux enlever les « euh », « ben » et les mots répétés, en choisissant lesquels, pour un rendu naturel.
- Liste des hésitations trouvées, cochées par défaut, décochables une à une ou par mot.

**US-4.4 Enlever les prises ratées** · P0 · fait en 0.3.3, à valider sur rushes réels
Je veux que Bob repère quand je recommence une phrase et ne garde que la dernière prise, pour ne pas tout réécouter.
- Bob propose les faux départs détectés dans le transcript ; chacun montre la prise gardée et la prise retirée.
- Critère : sur le jeu de test, au moins 8 faux départs sur 10 trouvés, aucune bonne prise retirée sans le dire.

**US-4.5 Couper par le texte** · P1 · à durcir (recherche dans le transcript existe)
Je veux sélectionner une phrase dans le transcript et la supprimer, pour monter comme dans un traitement de texte.
- Supprimer du texte supprime le passage dans la timeline (transaction normale, annulable).
- La recherche montre la limite : critère d'achat non prouvé, d'où P1.

### E7. Son

**US-7.1 Une voix à bon niveau** · P0 · à durcir (normalisation à l'export existe)
Je veux que ma voix ait le bon volume pour chaque plateforme sans régler, pour ne pas être trop bas ou saturé.
- Normalisation de loudness selon la cible d'export (−14 LUFS par défaut), testée sur fichier mesuré.

**US-7.2 Nettoyer le son en un bouton** · P0 · à durcir (nnnoiseless, V6)
Je veux enlever le souffle et le bruit de fond d'un clic, pour un son propre sans connaissance technique.
- Un interrupteur « Nettoyer la voix » sur le clip, avant / après à l'écoute ; un seul réglage d'intensité.
  Avant / après fait le 2026-11-26 : « Comparer », maintenu (souris ou Entrée), joue le son sans le nettoyage, hors
  historique et sans toucher au projet ; contournement dans le mixeur de la lecture seulement (l'export reste nettoyé).

**US-7.3 Musique sous la voix** · P1 · à durcir (ducking en temps réel, décision du 2026-11-25)
Je veux poser une musique qui baisse quand je parle, pour un fond sonore sans masquer la voix.
- Réglage de la piste de musique (menu de l'en-tête : « Baisser sous la voix », baisse, descente, remontée), calculé en
  direct à la lecture et à l'export d'après les pistes de rôle Voix : déplacer, couper ou rallonger un clip ne demande
  rien de plus. Aucune keyframe écrite. Fondus d'entrée et de sortie du clip comme avant.

**US-7.4 Régler le volume d'un clip** · P0 · à durcir
Je veux monter ou baisser le volume d'un clip et faire un fondu sonore, pour corriger un passage.

### E8. Texte et titres animés

Gardé en entier dans la v1 par décision de l'utilisateur. Attention : le texte animé avancé date de la 0.3 et n'a
jamais été vu à l'écran (inventaire) ; c'est le domaine le moins éprouvé de la v1.

**US-8.1 Poser un texte** · P0 · à durcir (V3)
Je veux poser un texte à l'écran (titre, nom, mot clé) et l'éditer directement dans le viewer, pour annoncer une partie.
- Police (embarquées, système, importées), taille, couleur, alignement, zones sûres visibles.

**US-8.2 Animer le texte par lettre, mot ou ligne** · P0 · à durcir (0.3, rien vu à l'écran)
Je veux animer un texte lettre par lettre, mot par mot ou ligne par ligne, avec décalage et easing, pour des titres
vivants.
- Animateurs empilables (opacité, position, échelle, rotation, flou) avec décalage, ordre et easing par vignettes. Easing en
  vignettes fait le 2026-11-26 (6 courbes, même composant que les transitions et les keyframes).
- Contours et ombres multiples ; texte sur un tracé.
- Chaque réglage d'animation reste visible et modifiable, pas une boîte noire. Les keyframes libres (US-3.6, P1)
  viendront s'y ajouter sans casser les titres déjà faits.

**US-8.3 Partir d'un titre animé tout fait** · P0 · à durcir (11 titres animés en 0.3)
Je veux choisir un titre animé dans une galerie avec aperçu, puis changer le texte et les couleurs, pour aller vite.
- Aperçu au survol ; changer le texte garde l'animation.

**US-8.4 Mes modèles de titres** · P1 · à faire
Je veux enregistrer un titre réglé comme modèle et le retrouver dans mes autres projets, pour garder mon identité
visuelle d'une vidéo à l'autre (job 8 de la recherche cibles).

### E9. Export

**US-9.1 Exporter pour une plateforme** · P0 · ok sous Windows (M4), à durcir
Je veux choisir « YouTube », « Shorts / Reels / TikTok » ou « Fichier maître », pour obtenir le bon fichier sans
connaître les codecs.
- Le préréglage fixe format, débit, loudness. Rien d'autre visible par défaut.

**US-9.2 File d'export en arrière-plan** · P0 · fait en 0.3.3 (décision de l'utilisateur du 2026-11-25 : pas d'export
groupé, une file à la place)
Je veux ajouter des exports à une file et continuer à monter pendant qu'ils tournent, pour lancer et partir.
- Un préréglage à la fois ; « Exporter » démarre tout de suite, « Ajouter à la file » sinon. Chaque tâche fige la
  séquence, les réglages, la plage et le chemin au moment de l'ajout : monter ensuite ne la change pas.
- Les tâches passent une par une ; on retire une tâche en attente, on annule celle en cours (la suivante démarre).
- État de chacune : en attente, en cours (%), terminée (« Afficher dans le Finder / l'Explorateur »), échouée (raison),
  annulée. Indicateur dans la barre du haut, notice à la fin de chaque export.
- La file n'est pas gardée sur disque : quitter l'app l'abandonne, la confirmation dit combien d'exports sont perdus.

**US-9.3 Un export rapide et fiable** · P0 · à durcir
Je veux que l'export utilise l'accélération matérielle et ne rate jamais, pour ne pas perdre une soirée.
- Budget section 3. Un export interrompu se signale clairement et se relance.
- Le fichier exporté est identique (image de référence) à ce que montre le viewer.

### E10. Bob, l'agent

Le cœur produit. Les quatre règles de la marque s'appliquent ici au mot près.

**US-10.1 Demander en langage naturel** · P0 · à durcir (M6, V2 ; « 8 sur 10 » jamais mesuré)
Je veux écrire ou dicter une demande (« enlève les blancs et les ratés », « mets un titre animé sur l'intro »),
pour aller plus vite qu'à la main.
- Un seul point d'entrée visible (champ en haut + raccourci) ; dictée locale.
- Bob connaît le projet (pistes, transcript, sélection, tête de lecture) sans que je le décrive.
- Critère : 8 demandes sur 10 réussies sur un banc de 20 demandes du parcours principal, rejoué à chaque version.

**US-10.2 Voir avant d'appliquer** · P0 · à durcir (une seule barre Appliquer, avant / après dans le viewer)
Je veux voir la proposition de Bob sur la timeline et l'écouter avant de l'appliquer, pour garder la main.
- Une seule barre de proposition : résumé en une phrase, Appliquer (Entrée), Annuler (Échap), Ajuster.
- Je peux retirer une partie de la proposition (une coupe, un passage) avant d'appliquer.
- Après application : une seule entrée d'historique, annulable en un geste.

**US-10.3 Savoir ce que ça coûte** · P0 · à durcir
Je veux connaître le coût d'une demande avant de l'envoyer et voir mon quota restant, pour ne jamais être surpris.
- Estimation affichée avant envoi pour les demandes lourdes ; quota visible en un coup d'œil.
- Quota vide : Bob le dit, rien ne se bloque, tout reste faisable à la main (règle 3 de la marque).

**US-10.4 Bob explique et apprend de mes refus** · P1 · à faire
Je veux que Bob dise pourquoi il propose une coupe et tienne compte de ce que je retire, pour lui faire confiance.
- Chaque élément de proposition a une raison courte (« silence de 1,4 s », « reprise de la phrase précédente »).
- Les éléments que je retire servent de consigne pour la suite de la conversation.

**US-10.5 Bob fait tout ce que je fais** · P0 (règle technique, voir T5) · ok côté architecture
Je veux que tout geste de montage disponible dans l'app soit demandable à Bob, pour ne pas buter sur « je ne sais pas faire ».

**US-10.6 Brancher ma propre IA (MCP)** · P2 · à durcir
Je veux piloter Bobine depuis Claude Desktop ou un autre client, pour utiliser mon abonnement IA.
- Existe ; garder ou supprimer en 0.3 : à trancher (plan du refresh).

**US-10.7 Laisser Bob travailler en fond** · P0 · fait en 0.3.3 (notification système, deux cœurs laissés libres)
Je veux lancer une demande longue (« dérushe tout le dossier ») puis faire autre chose, pour que le montage devienne
une tâche de fond.
- Transcription, analyse, proposition de Bob et export tournent sans bloquer l'interface ni l'ordinateur (priorité
  basse, budget « au repos » de la section 3).
- Notification système quand une proposition ou un export est prêt ; un clic ramène à la proposition.
- Je peux fermer la fenêtre du projet : le travail continue et m'attend à la réouverture (P1).

### E11. Compte, offre, mises à jour

**US-11.1 Se connecter seulement pour Bob** · P0 · à durcir
Je veux créer un compte au moment où j'appelle Bob pour la première fois, en un écran, pour ne pas être freiné avant.

**US-11.2 Payer et gérer mon offre** · P0 · à durcir (sandbox Paddle à valider)
Je veux m'abonner, voir ce que j'ai et résilier sans écrire à personne.

**US-11.3 Mises à jour sans surprise** · P0 · à durcir (updater signé, jamais testé sur vraie release)
Je veux recevoir les mises à jour en un clic avec les nouveautés en clair, sans perdre mon projet ouvert.

**US-11.4 Mesure avec mon accord** · P0 · à durcir
Je veux décider si Bobine mesure mon usage, pour garder confiance. Sans accord, rien ne part.
- Événements du parcours principal seulement (import, silences appliqués, transitions, titre, export, demande Bob réussie
  ou refusée). C'est ce qui permettra de valider le concept.

**US-11.5 Découverte en 3 étapes** · P1 · à durcir (`tourSeen` jamais lu)
Je veux qu'à la première ouverture Bobine me montre les trois gestes du parcours, pour démarrer seul.

### E13. Plugins, thèmes et skills (ajouté le 2026-11-25)

Décision de l'utilisateur, plan détaillé dans [docs/plugins/plan-v1.md](../plugins/plan-v1.md). Règle commune : un
plugin est simple dans 80 % des cas, transparent (ce qu'il change se voit avant, où il calcule est dit) et
personnalisable (réglages déclarés, préréglages, demandable à Bob).

**US-13.1 Trouver un plugin** · P0 · fait (P3a, marketplace sur genez.app), non publié
Je veux parcourir la marketplace depuis Ctrl+K ou un menu Plugins, pour trouver un plugin, un thème ou un skill.
- Catalogue lisible sans compte ; fiche avec auteur, version, taille et permissions en clair.

**US-13.2 Installer et activer** · P0 · fait en P1 (depuis un fichier ou un dossier ; marketplace en P3)
Je veux installer, activer, désactiver et désinstaller un plugin en un clic, pour l'essayer sans risque.
- Permissions confirmées à l'installation ; un plugin isolé ne peut pas fermer Bobine ; paquet signé vérifié.

**US-13.3 L'utiliser dans mon montage** · P0 · fait (P2 : commandes, panneaux, menus, réglages), non publié
Je veux qu'un plugin ajoute ses actions, panneaux et réglages là où je travaille, pour ne pas changer d'outil.
- Tout ce qu'il change passe par la Command API : une étape d'historique à son nom, annulable.

**US-13.4 Mises à jour indépendantes** · P0 · fait côté app et marketplace (P3a) ; CI par plugin maison à faire avec Trackine et Scaline
Je veux que chaque plugin se mette à jour seul, sans attendre une nouvelle version de Bobine.
- Chaque plugin, même maison, a son dépôt, sa CI et ses versions ; une nouvelle permission est redemandée.

**US-13.5 Scaline et Trackine par défaut** · P0 · fait (Trackine et Scaline 1.0.0 publiés, installés au premier lancement), « Appliquer » non cliqué, Windows et Linux en CI seulement
Je veux agrandir un clip en 4K, le ralentir en douceur, suivre un point ou stabiliser un plan sans rien installer.
- Calcul sur la machine, en tâche de fond, durée annoncée ; résultat annulable ; désactivables.

**US-13.6 Développer et publier (développeurs)** · P0 · fait (P3b : SDK public, publication), SDK pas encore sur npm
En tant que développeur, je veux un SDK complet (types, CLI, mode développeur, documentation) et publier un plugin
gratuit sur la marketplace, pour étendre Bobine.

**US-13.7 Vendre un plugin** · P1 (v1.1) · à faire
En tant que développeur, je veux vendre un plugin ; Bobine prélève une commission. Paiement des développeurs à décider.

### E12. Socle technique (stories d'équipe)

Ce qui rend la base solide, extensible et modulable. Ces stories ne se voient pas, mais aucune P0 n'est finie sans elles.

**T0. Suppression propre de ce qui sort** · P0 · fait en 0.3.0 (phase 1)
En tant que développeur, je veux supprimer du code tout ce que liste la section 4 (Rust, UI, commandes, outils de Bob,
clés de traduction, tests, docs), pour alléger l'app, la compilation et la surface à maintenir.
- Le tag `avant-refresh` garde l'état complet : rien n'est perdu, tout se récupère par git.
- `format_version` 5 : `persist::migrate` retire d'un ancien projet les éléments supprimés et l'ouvre avec un message
  qui dit ce qui a été retiré ; jamais de plantage ni de refus d'ouvrir.
- `just schema` régénéré ; aucune clé de traduction orpheline (test) ; aucune dépendance Cargo ou npm devenue inutile.
- Mesures avant / après dans `bench/RESULTS.md` : lignes de code, taille de l'installation, temps de compilation,
  mémoire au repos.

**T1. Modules de fonctions** · P1 · à faire
En tant que développeur, je veux que chaque domaine gardé (transitions, texte animé, audio, Bob…) déclare au même
endroit ses commandes, actions, panneaux, onglets d'Inspector et outils de Bob, pour qu'une fonction qui revient
(sous-titres, effets…) s'ajoute comme un module, sans toucher au cœur.
- Ajouter ou retirer un module ne modifie ni `apply.rs` ni le registre central ; un test le vérifie sur un module témoin.
- Se fait au fil de T0 et des P0, pas comme une refonte à part.

**T2. Un geste coûte moins d'une image** · P0 · fait en 0.3.3 (cœur ≈ 1 ms, banc en CI)
En tant que développeur, je veux qu'un dispatch reste sous 16 ms sur un projet de 1 h et 500 clips, pour que l'app
reste fluide quand les projets grossissent.
- Fin de la double sérialisation par dispatch, store UI à sélecteurs fins, vérification des invariants ciblée.
- Banc automatique qui échoue en CI au-delà du budget.

**T3. Tests de bout en bout du parcours principal** · P0 · fait en 0.3.3 (sans transcription ni Bob)
En tant que développeur, je veux un test qui rejoue le parcours de la section 1 (sans l'UI, par la Command API) sur un
vrai média court versionné, sur macOS, Windows et Linux en CI, pour ne jamais casser la promesse.
- Médias de test minimaux dans le dépôt : plus aucun test qui « return » faute de média.

**T4. Images de référence du rendu** · P0 · fait en 0.3.3 (10 cas, tolérance Windows et Linux à confirmer)
En tant que développeur, je veux comparer viewer et export à des images de référence sur 10 cas types, pour que tous
les chemins de rendu (zéro-copie, CPU, proxy, cache) donnent la même image.

**T5. Bob suit la Command API** · P0 · ok, à garder
Toute commande d'un module actif devient un outil de Bob avec description et exemple, générée depuis
`schema/commands.json`. Le banc des « 8 sur 10 » fait partie de la CI de release.

**T6. Découpage des gros fichiers touchés** · P1 · à faire
`apply.rs`, `render_cache.rs`, `export.rs`, `draw.ts`, `useAppActions.ts` se découpent par module quand une story P0
les touche, pas avant (pas de refonte pour elle-même).

**T7. Concurrence et périphériques** · P0 · fait en 0.3.0 (lot 2a), changement de casque à valider à la main
Publication de l'état sous verrou (MCP et UI en parallèle), réouverture de la sortie audio quand on change de casque.

## 3. Budgets proposés (machines de référence : MacBook Air M1 8 Go, un PC Windows et un PC Ubuntu milieu de gamme)

À confirmer avec `bench/RESULTS.md` avant validation.

| Mesure | Budget |
| --- | --- |
| Ouverture de l'app jusqu'à l'accueil | < 2 s |
| Import de 10 rushes jusqu'à la première image | < 3 s |
| Lecture 1080p avec 2 pistes, transitions et un titre animé | 0 image perdue sur 1 min |
| Lecture 4K | fluide via proxy, proxy prêt en < 1× la durée |
| Geste dans la timeline | < 16 ms (T2) |
| Transcription de 20 min | < 4 min |
| Proposition de silences (analyse faite) | < 2 s pour 20 min |
| Réponse de Bob (proposition affichée) | < 15 s pour le parcours principal |
| Export 1080p de 10 min | < 2 min avec encodeur matériel |
| Mémoire en lecture | < 1,5 Go sur projet de 20 min |
| Mémoire au repos (projet ouvert, rien ne tourne) | < 400 Mo |
| Processeur au repos | < 2 % |
| Analyse ou export en tâche de fond | l'interface reste sous 16 ms par geste |
| Taille de l'installation (sans modèle whisper) | à mesurer avant T0, puis baisser |

## 4. Ce qui sort de la v1 (supprimé)

**Supprimé du code** (décision du 2026-11-24), récupérable par le tag `avant-refresh`. Chaque fonction pourra revenir
dans une version ultérieure, retravaillée, sous forme de module (T1). Le détail fichier par fichier est dans
[docs/milestones/0.3.md](../milestones/0.3.md).

- Sous-titres : piste, styles, génération, import et export SRT/VTT/ASS, filtre de grossièretés (décision du 2026-11-24).
- Déclinaison en vertical : création de formats 9:16 depuis un passage, recadrage automatique, recherche des
  meilleurs passages (décision du 2026-11-24). Un projet vertical créé depuis un rush vertical reste possible (US-2.2).
- Effets GPU, filtres, LUT, clé chroma, scopes, layout Colorimétrie.
- Mouvement 2D avancé : parentage, caméra 2D, comportements (les keyframes de base restent, US-3.6).
- Transitions hors du jeu de base d'US-3.8 ; vitesse au-delà de « accélérer / ralentir » simple ; rampes, lecture inverse.
- Égaliseur, table de mixage détaillée, vumètres par piste.
- Formes, SVG, GIF, stickers (le texte animé reste, E8).
- Compositions imbriquées et calque de réglage.
- Trackine, rendu en arrière-plan, catalogue de plugins, Scaline, Figine.
- Les 7 layouts spécialisés (un seul espace de travail en v1), mode démo.

## 5. Questions pour ta relecture

1. ~~Segment~~ : tranché le 2026-11-24, pas de cible humaine ; un usage (montage rapide, léger, en tâche de fond).
2. ~~Couper par le texte~~ : tranché, P1.
3. ~~Priorité de l'habillage~~ : tranché le 2026-11-24, keyframes et easing en P1, transitions et texte animé en P0.
4. ~~Linux~~ : tranché, Ubuntu LTS seulement en v1.
5. ~~Trois systèmes~~ : tranché, « fini » = vu sous macOS, Windows et Linux.
6. ~~Masquer ou supprimer~~ : tranché, supprimer pour alléger (T0), tag `avant-refresh` pour tout récupérer.
7. ~~Entretiens~~ : tranché, plus tard. Les questions de [research-cibles.md § 5](research-cibles.md) restent prêtes,
   avec une question en plus sur les sous-titres et le vertical.
8. ~~Message de la marque~~ : tranché, sous-titres et version verticale retirés du site et de `marque.md` le 2026-11-24.

## 6. Après validation

1. Reporter les décisions en une ligne datée dans les archives de décisions et dans `ETAT.md`.
2. Ordre : voir le plan du refresh dans [docs/milestones/0.3.md](../milestones/0.3.md).
