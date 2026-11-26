# 0.3 · Plugins maison (Scaline, Trackine, Figine), compositions imbriquées, motion design

Proposition du 2026-11-23, à valider par l'utilisateur avant d'entrer dans `knowledge/`. Rien ne se code avant la
clôture de la 0.2.1. Lancement public = V1.0, pas la 0.3 (décision du 2026-11-23).

## Les trois plugins maison (noms choisis par l'utilisateur, 2026-11-23)

| Plugin | Rôle | Section |
|---|---|---|
| **Scaline** | Post-traitement « à la Topaz » : agrandissement, ralenti par images intermédiaires, débruitage, restauration | `knowledge/14` |
| **Trackine** | Suivi de mouvement 2D, suivi 3D de la caméra, stabilisation simple | §1 à §3 |
| **Figine** | Copier dans Figma, coller dans Bobine : calque par calque, à l'identique, prêt à animer | §6 |

Ils s'installent depuis la marketplace, qui reste en 0.3 pour trouver, installer, mettre à jour et désinstaller les
plugins (§7). VST3, CLAP et OpenFX sont repoussés après la 0.3 (décision du 2026-11-23).

Briques existantes réutilisées : keyframes et lignes de propriétés (V5), parentage, pivots `Null` et caméra 2D (V7),
effets et `behavior` calculés sur le CPU comme le shake (V6), proxys (M2), tâches de fond, découverte à bulles (V9),
propositions de Bob (`proposal.ts`).

## Principes d'UX communs

Le suivi fait peur parce que l'utilisateur ne voit pas ce que la machine fait ni pourquoi elle se trompe. On s'en
tient à quatre règles :

1. **Un seul verbe de départ** : « Suivre », « Stabiliser », « Analyser la caméra ». Clic droit sur un clip, onglet
   Suivi de l'Inspector, palette, ou demande à Bob (« floute la plaque de la voiture »).
2. **On voit le calcul se faire** : les points avancent dans le viewer et une barre se remplit sous le clip, image
   par image. Jamais de sablier muet.
3. **La confiance est affichée en trois mots** : *fiable* (vert), *douteux* (orange), *perdu* (rouge), sur la barre
   sous le clip et dans le viewer. Pas de score technique sauf dans « Détails ».
4. **Le résultat est des keyframes ordinaires** : visibles sur la ligne de propriétés, corrigeables à la main,
   annulables. Rien de caché dans une boîte noire.

Chaque outil a une petite animation en boucle dans son panneau (« ce que ça fait ») et une bulle de découverte la
première fois (`data-tour`, franchie par un événement, comme en V9).

## 1. Trackine · suivi de mouvement (2D)

### Parcours

1. **Choisir** : « Suivre un élément » sur un clip vidéo. Le viewer passe en mode suivi : image légèrement assombrie,
   consigne en haut « Dessine un cadre autour de ce que tu veux suivre ».
2. **Cadrer** : un glisser dessine le cadre. Le cadre intérieur = le motif suivi ; un second cadre en pointillés,
   plus grand, = la zone de recherche (affichée au survol, réglable dans « Détails »). Conseil sous le cadre si la
   zone est trop unie : « Choisis un endroit contrasté (un coin, un logo, une lettre). »
3. **Choisir ce qu'on suit** (trois choix, illustrés) :
   - *Position* (par défaut) ;
   - *Position, taille et rotation* (deux points suivis ensemble) ;
   - *Surface plane* (quatre coins : un écran, une affiche, un mur). Débloque « Remplacer l'écran ».
4. **Lancer** : trois boutons sous le viewer, « ◀ Suivre en arrière », « Suivre ▶ », « Tout le clip ». Espace arrête.
   Pendant le calcul, la traînée des points s'affiche dans le viewer et la barre sous le clip se colore.
5. **Corriger** : quand le suivi se perd, il s'arrête sur l'image fautive avec « Perdu ici : replace le cadre, puis
   reprends ». Déplacer le cadre pose une keyframe de correction, « Reprendre » repart de là. Les passages douteux se
   parcourent avec « Douteux suivant ».
6. **Utiliser** : un panneau « Que faire de ce suivi ? » avec quatre grandes cartes illustrées :
   - **Flouter ou pixeliser** (visage, plaque) : crée un masque qui suit, avec flou ou mosaïque ;
   - **Attacher un calque** : un texte, un sticker, une flèche ou un calque existant suit l'élément (avec décalage) ;
   - **Masquer ou révéler** : le masque suivi sert à n'importe quel effet (étalonner seulement un visage) ;
   - **Remplacer l'écran** (surface plane) : on dépose une image ou une vidéo, elle épouse les quatre coins.

### Modèle

- Un suivi est un clip `Null` (V7) enfant du clip suivi, dont les keyframes de position, échelle, rotation (et quatre
  coins pour le plan) viennent du calcul. Attacher un calque = le parenter à ce `Null` : aucun mécanisme neuf.
- Le résultat du calcul est en cache par empreinte de média et plage source (comme les waveforms) ; les corrections
  de l'utilisateur sont des keyframes dans le projet, donc dans l'historique.
- Nouvelle brique nécessaire : les **masques** (rectangle, ellipse, tracé, contour progressif, inversion), prévus
  par Motion 2 dans `knowledge/10`, avancés ici.

### Technique

Lucas-Kanade pyramidal sur le CPU, calculé sur les proxys (rapide, indépendant du codec), affiné à pleine résolution
autour des keyframes. Surface plane : points caractéristiques (FAST) dans le cadre, homographie par RANSAC. Crates
envisagés : `imageproc` (MIT), `nalgebra` (Apache-2.0). Pas d'IA, pas d'OpenCV.

## 2. Trackine · stabilisation simple

### Parcours

1. « Stabiliser » sur un clip. L'analyse part en tâche de fond (barre sous le clip, le montage reste utilisable).
2. Un seul curseur, **Lissage**, de « Léger » à « Fort », et deux modes :
   - *Fluide* : garde le mouvement voulu, enlève les tremblements ;
   - *Fixe* : comme sur un trépied (pour un plan censé être immobile).
3. **Recadrage automatique** : la stabilisation zoome juste assez pour cacher les bords noirs ; le zoom appliqué est
   affiché (« zoom 108 % »). Si le lissage demande plus de 120 %, un avertissement propose un lissage plus léger.
4. **Avant / après** : maintenir une touche (celle d'avant / après de V6) montre l'original avec le cadre stabilisé
   dessiné par-dessus, pour comprendre ce qui a été retiré.
5. Option « Stabiliser sur un point » depuis un suivi existant : le point suivi reste immobile à l'écran.

### Modèle et technique

Effet `stabilize` de catégorie `behavior` (comme le shake, calculé sur le CPU dans `playback`, même chemin pour
l'export). Mouvement global estimé par le même suivi de points que le §1 (homographie ou similitude par image),
trajectoire lissée (gaussienne pour Fluide, constante pour Fixe), correction par image en cache par empreinte. Pas de
correction du rolling shutter dans cette version. vidstab exclu (GPL).

## 3. Trackine · suivi 3D (caméra)

Dépend de la caméra 3D et des calques 3D (§5) : il se livre après eux.

### Parcours

1. « Analyser la caméra » sur un clip filmé en mouvement. Tâche de fond, quelques minutes, avec estimation.
2. Le viewer affiche le résultat : un nuage de petites croix posées sur le décor, colorées de près (chaud) à loin
   (froid). En lecture, elles doivent « coller » au décor : c'est la vérification visuelle, sans chiffre.
3. **Définir le sol** : consigne « Clique trois croix posées sur le sol ». Une grille apparaît en perspective ; si
   elle glisse en lecture, le suivi est mauvais.
4. **Poser quelque chose** : cliquer sur la grille propose « Texte 3D », « Image », « Objet 3D (.glb) », « Ombre
   portée seule ». L'élément reste ancré au décor.
5. Qualité en un mot (*excellente*, *correcte*, *faible*) ; le chiffre (erreur en pixels) dans « Détails ».

### Échecs expliqués

- La caméra tourne sur place : « Pas de profondeur à mesurer quand la caméra pivote sans se déplacer. Utilise le
  suivi de surface plane. »
- Plan trop court, flou de bouge, décor uni : un message par cas, avec ce qu'il faut filmer la prochaine fois.

### Modèle et technique

Résultat = un clip caméra 3D (§5) avec keyframes par image, plus un groupe de calques 3D. Résolution du mouvement par
structure à partir du mouvement : suivi de points (§1), estimation initiale, ajustement de faisceaux. C'est le morceau
le plus risqué de la 0.3 : **spike d'abord** (libmv, licence MIT à vérifier, ou Ceres Solver BSD-3 par FFI, ou
implémentation Rust), mesuré sur cinq plans réels avant de s'engager.

## 4. L'outil obligatoire : compositions imbriquées

Tous les logiciels de montage l'ont (Imbriquer chez Premiere, Clip composé chez Final Cut, Resolve aussi) et Bobine
ne l'a pas.

- **Geste** : sélectionner des clips puis « Imbriquer » (Ctrl+G). Ils deviennent un seul clip sur la timeline, avec
  une icône de pile. Double-clic = ouvrir l'intérieur dans un onglet de composition (V1) ; un fil d'Ariane en haut
  (« Séquence 1 › Titre animé ») ramène au niveau supérieur. « Désimbriquer » remet les clips à plat.
- **Usages** : appliquer un effet, une vitesse, une transition ou un suivi à un groupe ; réutiliser un générique
  dans plusieurs séquences (modifier l'original met à jour toutes les copies) ; base des précomps du motion design
  et des composants de `knowledge/08`.
- **Calque de réglage** dans la foulée (petit) : un clip vide dont les effets s'appliquent à tout ce qui est en
  dessous. Aussi présent partout, demandé pour l'étalonnage d'une scène entière.
- **Modèle** : `ClipSource::Sequence { id }` ; boucle interdite (une séquence ne peut pas se contenir) vérifiée par
  `invariants::check`. Rendu = la séquence rendue dans une texture intermédiaire puis composée comme un calque.
  Lecteur et export par le même chemin.

## 5. Motion design en 0.3

La vraie 3D, retirée de V7 (`IDEAS.md`), revient en 0.3. Ordre proposé, chaque lot utilisable seul :

1. **Compositions imbriquées et masques** (§4, §1) : la base de tout le reste.
2. **Texte** : animateurs par lettre, mot ou ligne à plages (décalage, opacité, échelle, rotation, flou, couleur,
   avec cascade et easing), texte sur un tracé, contour et ombre multiples, préréglages de titres animés.
3. **Outils vectoriels** : plume (Bézier, édition de points et de poignées), polygone, étoile, opérations
   booléennes, tracé animé (dessin progressif), morphing entre deux formes, import SVG en calques séparés (au lieu
   d'une image).
4. **3D** : calques 2,5D (position Z et rotation 3D pour vidéo, texte, forme), caméra 3D (point d'intérêt, orbite,
   focale, profondeur de champ, préréglages de mouvement), gizmo 3D dans le viewer, lumières simples. Les matrices
   4×4 du renderer l'attendent déjà.
5. **3D, objets** : import glTF / GLB, texte et SVG extrudés avec biseau, éclairage HDRI, mockups avec texture vidéo.
6. **Suivi 3D** (§3), qui s'appuie sur 4 et 5.

## 6. Figine · de Figma à Bobine

Le designer prépare son titre, son bas de vignette ou son écran dans Figma, le copie, le colle dans Bobine. Chaque
calque Figma devient un clip Bobine, au même endroit, avec le même nom, prêt à recevoir des keyframes.

### Parcours

1. Dans Figma, sélectionner un cadre ou des calques, puis copier.
2. Dans Bobine, Ctrl+V sur la timeline ou le viewer. Une fenêtre courte montre l'aperçu et l'arbre des calques :
   « 12 calques : 3 textes, 7 formes, 2 images ». Deux choix : **Coller comme composition** (par défaut : le cadre
   Figma devient une composition imbriquée, §4, un calque par piste) ou **Coller à plat** (une seule image).
3. Le résultat s'ouvre dans l'onglet de la composition. Les noms des calques Figma sont repris, l'ordre aussi.
   Sélectionner un calque et choisir un préréglage d'entrée suffit à l'animer.
4. **Recoller pour mettre à jour** : coller à nouveau le même cadre propose « Mettre à jour la composition » ; la
   géométrie et le style changent, les keyframes déjà posées restent (correspondance par identifiant de calque Figma).

### Correspondance 1:1

| Figma | Bobine |
|---|---|
| Cadre, groupe | Composition imbriquée ou pivot `Null` parent (V7) |
| Texte | Clip texte modifiable (police, taille, interlignage, interlettrage, couleur, alignement) ; police absente = avertissement et police de remplacement proposée |
| Rectangle, ellipse, vecteur, booléen | Forme vectorielle (tracés de §5.3) avec remplissage, contour, dégradé, coins arrondis |
| Image | Média importé dans le projet |
| Ombre, flou de calque | Effets d'ombre et de flou (V6) |
| Opacité, mode de fusion, masque | Propriétés et masques du calque |
| Mise en page automatique | Figée en positions absolues (pas recalculée dans Bobine) |

### Technique

- **Voie principale : un plugin Figma « Bobine »** (API officielle des plugins Figma) qui lit l'arbre des calques et
  met sur le presse-papiers un format Bobine documenté (JSON + images). Fidèle : le texte reste du texte, les noms
  et identifiants sont conservés.
- **Formes natives et images, pas du SVG (décision de l'utilisateur, 2026-11-24)** : Figine ne repose PAS sur l'import
  SVG. Le plugin envoie les nœuds Figma tels quels (rectangle et ses rayons par coin, ellipse et arc, polygone, étoile,
  ligne, vecteur, booléen, texte, cadre avec découpe), positions, tailles et rotations exactes au pixel, remplissages
  multiples (uni, dégradés, IMAGE avec son mode d'ajustement et sa transformation), contours (alignement, pointillés),
  ombres, flous, opacité, mode de fusion, masques. Les images sont exportées par le plugin et importées comme médias.
  Tout passe par un arbre de nœuds intermédiaire commun (`arbre → transaction de clips`) ; l'import SVG n'en est qu'un
  autre producteur. Ce que Bobine ne rend pas encore est gardé et listé « non pris en charge », jamais perdu en silence.
- **Voie sans plugin** (secours) : « Copier en SVG » de Figma, collé dans Bobine, découpé en calques par l'import SVG en
  calques séparés (§5.3). Moins fidèle (textes parfois vectorisés), mais sans rien installer.
- Le format natif du presse-papiers de Figma (binaire non documenté) n'est PAS lu : fragile et non autorisé.
- Ce qui est collé est hostile (règles de sécurité de la 0.2.1) : tailles plafonnées, images ramenées à 8192 px.
- Dépend des compositions imbriquées (§4) et des outils vectoriels (§5.3).

## 7. Marketplace (0.3)

Rôle en 0.3 : **trouver et gérer** les plugins, pas encore vendre ceux de tiers.

- Une entrée « Plugins » (menu et palette) ouvre le catalogue : Scaline, Trackine, Figine, skills de Bob, effets en
  shaders. Chaque fiche montre ce que fait le plugin en une animation, sa taille, ses permissions.
- Installer, mettre à jour, désactiver, désinstaller ; les modèles lourds (Scaline) se téléchargent à l'installation,
  pas avec Bobine. Manifeste signé, version de l'API de plugin (`knowledge/14`, « Isolation et sécurité »).
- Une fonction qui demande un plugin absent propose de l'installer sur place (« Stabiliser » sans Trackine).
- Catalogue servi par l'API existante (Worker + Supabase), pas de nouveau service.

## 8. Accès rapides : panneaux de dossiers (demande de l'utilisateur, 2026-11-23)

Le monteur garde ses bruitages, musiques, rushs de tournage sur des dossiers, des clés USB, des disques externes.
Il veut les avoir sous la main dans Bobine, comme un panneau, sans passer par l'import du système.

### Parcours

1. **Ajouter un accès rapide** : bouton « Ajouter un dossier » (dialog natif) ou glisser un dossier du Finder /
   de l'Explorateur sur le panneau. On lui donne un nom (« Bruitages ») et une couleur ; proposé d'après le nom du dossier.
2. **Emplacements** : la colonne de gauche du panneau liste les accès rapides épinglés, puis les **disques
   externes et clés USB** détectés automatiquement (apparition et retrait à chaud), puis Bureau, Téléchargements,
   Musique, Vidéos. Un disque débranché garde ses accès rapides, grisés « Débranché », qui reviennent seuls au
   rebranchement (reconnu par l'identifiant du volume, pas seulement la lettre ou le point de montage).
3. **Panneaux personnalisés** : « Ouvrir dans un panneau » fait d'un accès rapide un panneau à part entière,
   dockable comme les autres, avec son nom et sa couleur dans l'onglet (« SFX » à côté de la timeline). Plusieurs
   panneaux de ce type peuvent coexister ; ils sont gardés dans le layout de l'utilisateur.
4. **Parcourir** : fil d'Ariane, dossiers en tête, vue **liste** (colonnes) ou **grille** (vignettes), taille des
   vignettes réglable.
5. **Trier et filtrer** (obligatoire, complet) :
   - tri par nom (ordre naturel : « sfx 2 » avant « sfx 10 »), type, durée, taille, date de modification, date
     d'ajout ; croissant / décroissant ; clic sur l'en-tête de colonne en vue liste ;
   - filtres par type : Vidéo, Audio, Image, Autre ; filtre de durée (« moins de 2 s » pour les bruitages) ;
   - recherche instantanée dans le dossier, option « inclure les sous-dossiers » ;
   - **favoris** (étoile) et étiquettes de couleur sur les fichiers, filtrables ;
   - tri, filtres et vue mémorisés par accès rapide.
6. **Prévisualiser** :
   - audio : clic = lecture, survol de la forme d'onde = écoute à partir de là, Espace = lecture / arrêt du fichier
     sélectionné, flèches haut / bas = fichier suivant qui se joue tout de suite (pour passer des bruitages en
     revue vite) ; volume de prévisualisation séparé ;
   - vidéo : vignette qui défile au survol (« scrub ») ; image : vignette ;
   - colonne d'infos : durée, format, taille, fréquence, canaux, résolution.
7. **Utiliser** : glisser un ou plusieurs fichiers sur la timeline (dépôt existant, non destructif) ou dans le
   panneau Médias ; double-clic = ouvrir dans le moniteur source (V1) ; menu « Importer dans le projet »,
   « Afficher dans le Finder / l'Explorateur ». Le fichier n'est importé qu'à l'utilisation.

### Technique et règles

- Listage des dossiers par une commande Rust (pas d'accès libre du WebView au disque) ; seuls les dossiers choisis
  par l'utilisateur, les volumes détectés et les dossiers standards sont listables. Liens symboliques non suivis hors
  de la racine. Un dossier énorme se liste par pages, sans bloquer l'UI.
- Métadonnées (durée, format) par `probe` existant (`open_input`, fichiers hostiles), en tâche de fond, en cache par
  chemin + taille + date ; vignettes et formes d'onde en cache (réutiliser les waveforms et vignettes existantes).
- Volumes : `/Volumes` (macOS), lettres de lecteur amovibles (Windows), `/media` et `/run/media` (Linux), avec
  surveillance à chaud.
- Accès rapides, favoris, étiquettes et réglages de vue dans la config de l'utilisateur (`paths.rs`,
  `EDITOR_CONFIG_DIR` respecté), PAS dans le projet.
- Glisser en événements pointer (pas de HTML5, piège Windows) ; dépôt sur la timeline par `placeMediaBatch`.

### État (2026-11-24)

Implémenté sous macOS, à valider à la main : onglet « Fichiers » de la bibliothèque (colonne d'emplacements dès 560 px
de large, menu en dessous), panneaux d'accès rapide `browser:<id>` (nom et couleur dans l'onglet, gardés dans le
layout, panneau « Accès rapide supprimé » sans plantage), ajout par dialog natif ou dossier déposé, tri et filtres
complets mémorisés par emplacement, liste virtualisée à colonnes triables et grille à vignettes réglables, préécoute
(clic, survol de la forme d'onde, Espace, flèches qui jouent le suivant, volume séparé), scrub vidéo, colonne d'infos
dès 860 px, favoris et étiquettes, glisser vers la timeline et les Médias, double-clic vers le moniteur source.

Choix : préécoute côté Rust (FFmpeg + 2e sortie cpal : tous les formats importables, aucun accès disque pour la
WebView) ; disques par `sysinfo` sondé toutes les 2 s (pas de code natif) ; « date d'ajout » = date de création du
fichier (sa copie ou son téléchargement). Limites : favoris et étiquettes notés par chemin (un disque remonté
ailleurs les perd, l'accès rapide, lui, suit son volume) ; Windows et Linux non essayés (détection des disques écrite
d'après la documentation).

## Décisions (2026-11-23)

- Plugins maison **inclus dans Pro** (Pro, Fondateur, Entreprise). Les admins y ont accès pour tester ; en build de
  debug, accès sans compte pour développer.
- Suivi 3D **en 0.3** : on implémente ce qui est possible, la décision finale se prend sur le résultat.
