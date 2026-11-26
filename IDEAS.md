# Idées hors périmètre

Toute idée qui sort des briefs (`knowledge/`) atterrit ici au lieu d'entrer dans le code.
Format : date, idée, contexte. On les revoit après le POC.

- 2026-11-17 : zero-copy D3D11 → wgpu (DX12) pour supprimer le transfert GPU → CPU du décodage matériel, qui plafonne aujourd'hui le décodage 4K à ~88 fps sur la machine Windows (le décodage logiciel fait 206 fps). Hors POC selon knowledge/03, à reconsidérer si la 4K60 multi-pistes ne tient pas au M2.
- 2026-11-17 : décodage des originaux à résolution réduite pour les niveaux 1/2 et 1/4 (aujourd'hui ils lisent les proxys et réduisent la composition), utile pour les sources sans proxy sur une machine modeste. Et « Auto » qui passe en 1/2 quand des frames sont perdues.
- 2026-11-17 : lecture arrière et vitesses variables sur J/K/L (J ×-1, ×-2… ; L ×2, ×4), comme dans Premiere. Aujourd'hui J recule d'une seconde.
- 2026-11-18 : repris de FilmCraft (réimplémentation de Premiere en Rust, MIT/Apache), hors briefs :
  - moniteur source avec points d'entrée et de sortie (vrai montage trois points), patch des pistes source ;
  - moniteur de trim (les deux côtés de la coupe) et trim dynamique pendant la lecture (J/K/L) ;
  - « sync locks » par piste, extension de la coupe à la tête (E), suppression d'un trou ;
  - séquences imbriquées, multicam, étirement de la vitesse (rate stretch) ;
  - échange EDL, FCP XML, FCPXML, OTIO ;
  - export des marqueurs en CSV, marqueurs à durée créés au glisser ;
  - éditeur de raccourcis avec clavier dessiné, détection des conflits, préréglages Premiere / Final Cut / Avid ;
  - un identifiant d'automatisation par widget, pour qu'un agent pilote l'UI (leur `app.auto`).
- 2026-11-18 : déplacer un clip vers une place occupée en l'insérant (la suite recule) au lieu de refuser. Jamais d'écrasement (décision de l'utilisateur).
- 2026-11-18 : conversion RGB → YUV sur le GPU à l'export (relire du NV12 au lieu du RGBA : 2,7 fois moins de données, plus de swscale sur le CPU), et zero-copy vers NVENC.
- 2026-11-18 : file d'attente d'exports, « Afficher dans le dossier » à la fin d'un export, export de tous les formats d'un coup (knowledge/08).
- 2026-11-18 : agent : réponses en streaming (voir l'agent « travailler »), conversation suivie (« et aussi baisse la voix » sur la proposition en cours), prix par million de tokens saisissables pour les modèles OpenAI et autres.
- 2026-11-18 : MCP : notifications (SSE) quand l'utilisateur applique ou annule, ressources MCP (transcripts, captures du viewer) en plus des outils.
- 2026-11-18 (V1) : supprimer une composition (onglet) ; réordonner les onglets ; couleur de fond de la composition (« Avancé » du nouveau projet : demande une couleur de fond dans le rendu) ; fréquence d'échantillonnage autre que 48 kHz par composition.
- 2026-11-18 (V1) : prévisualiser un changement de format directement dans le viewer avant « Appliquer » (aujourd'hui : compte des clips et des coupes, clips surlignés sur la timeline).
- 2026-11-18 (V1) : vignette des projets récents mise à jour à la sauvegarde automatique ; aperçu animé (quelques images) au survol d'une carte.
- 2026-11-18 (V1) : dérush : plusieurs plages I/O par média (sous-clips nommés), notes sur les favoris, tri des médias par nombre de favoris, raccourci pour passer au média suivant.
- 2026-11-18 : mises à jour : proposer d'installer automatiquement à la fin de l'export en cours, au lieu de refuser ; canal `beta`.
- 2026-11-18 (V2) : raccourci global `Ctrl+<` hors de Bobine : `global-hotkey` 0.8 (sous `tauri-plugin-global-shortcut`) ne sait pas enregistrer `IntlBackslash` sous Windows (`VK_OEM_102` absent) ; à faire avec un appel `RegisterHotKey` direct ou un correctif amont, puis une option dans les réglages (désactivée par défaut).
- 2026-11-18 (V2) : streaming du texte de l'agent token par token (SSE de l'API Messages) ; aujourd'hui le texte et les étapes arrivent à chaque appel du modèle.
- 2026-11-18 (V2) : mentions `@` dans la fenêtre détachée (la liste est calculée dans la fenêtre principale) ; mentions de médias et de keyframes.
- 2026-11-18 (V2) : préréglages d'animation de V3 et V5 en suggestions de l'action rapide « Animer » (aujourd'hui des phrases génériques).
- 2026-11-18 (V2) : « Demander à l'agent » au clic droit dans le viewer et l'Inspector (aujourd'hui : timeline, têtes de piste, médias ; le mode sélection couvre le viewer et l'Inspector).
- 2026-11-18 (V3) : texte des SVG (resvg avec polices) et import SVG en calques séparés (knowledge/10) ; aujourd'hui un SVG est rastérisé en une image, sans son texte.
- 2026-11-18 (V3) : Vello GPU (même description de scène que Vello CPU) si beaucoup de textes animés en 4K ne tiennent plus en preview ; cache des glyphes (atlas expérimental de glifo).
- 2026-11-18 (V3) : poignées du viewer orientées avec le calque (aujourd'hui boîte englobante droite), poignées de largeur max d'un texte, magnétisme sur le centre et les zones sûres.
- 2026-11-18 (V3) : bibliothèque de stickers (GIF animés, Lottie) et recherche d'emoji par nom ; italiques embarquées des polices OFL.
- 2026-11-18 (V3) : éditer le texte dans le viewer avec le vrai rendu (curseur dans le texte dessiné) au lieu d'un champ par-dessus.
- 2026-11-18 (V3) : mot agrandi (mot actif, mot-clé) qui écarte ses voisins (aujourd'hui l'échelle d'une unité ne refait pas la mise en page : il chevauche un peu les mots voisins).
- 2026-11-18 (V3) : vrai bip (son généré) pour le filtre de grossièretés, aujourd'hui le son est coupé ; listes de mots par langue modifiables.
- 2026-11-18 (V3) : temps des mots affinés par les bornes de parole de la VAD (aujourd'hui : horodatage Whisper, pages coupées aux silences ≥ 0,35 s entre mots).
- 2026-11-18 (V3) : vue « transcript brut » d'un média dans le panneau Sous-titres (l'ancien panneau Transcription de M5) ; édition multi-pages comme un document texte.
- 2026-11-18 (V4) : transition « Flou » (prévue par knowledge/12, arrive avec le flou gaussien de V6) ; vignettes du panneau Transitions rendues avec les vraies images du projet ; alignement d'une transition au début ou à la fin de la coupe (aujourd'hui toujours centrée) ; bord adouci du balayage.
- 2026-11-18 (V4) : interpolation optique des images au ralenti (hors V1) ; option « garder la hauteur » désactivable (voix de dessin animé) ; correction de dérive du son sur les rampes de vitesse longues (aujourd'hui `atempo` suit la vitesse sans recalage, quelques ms de dérive possible).
- 2026-11-18 (V4) : lecture inverse d'un original sans proxy plus économe (cache de GOP partagé avec le cache de frames, ou proxy généré à la demande quand on inverse un clip 4K).
- 2026-11-18 (V4) : ligne de volume : glisser un keyframe seul, courbes entre keyframes, poser plusieurs keyframes d'un geste (dessin) ; même chose pour la ligne d'opacité (aujourd'hui affichage + glisser toute la ligne).
- 2026-11-18 (V4) : poignées de recadrage orientées avec un calque tourné ; ombre portée dans le repère de la séquence (aujourd'hui son décalage tourne avec le calque) ; bordure et ombre mises à l'échelle avec un changement de format.
- 2026-11-18 (V4) : éditeur de points d'une rampe de vitesse (courbe sous le clip, comme les keyframes de V5) ; aujourd'hui préréglages ou points envoyés par l'agent.
- 2026-11-18 (V5) : couper un clip au milieu d'un segment easé sans changer la courbe (sous-courbe de Bézier de chaque côté, ressort décalé) ; aujourd'hui la valeur à la coupe est gardée mais la courbe recommence.
- 2026-11-18 (V5) : graphe de valeur multi-keyframes (hors V1 selon knowledge/12) ; poignées d'influence par keyframe.
- 2026-11-18 (V5) : saisir et glisser une keyframe directement sur le résumé du clip (aujourd'hui dans les lignes dépliées seulement) ; magnétisme sur les mots du transcript.
- 2026-11-18 (V5) : importer une bibliothèque d'easings JSON (l'export existe) ; partage des préréglages (marketplace).
- 2026-11-18 (V6) : vignettes du panneau Effets rendues sur l'image courante du clip (rendu hors écran à petite taille) ; aujourd'hui animations CSS, le vrai rendu se voit au survol d'un préréglage.
- 2026-11-18 (V6) : mettre à l'échelle les distances des effets (rayons, décalages en px) quand on change le format d'une composition ; ombre portée des textes et des formes calculée avec le flou gaussien des effets.
- 2026-11-18 (V6) : keyframes de volume et de balance par piste (automation de la table de mixage) ; loudness affichée en continu pendant la lecture (court terme, momentanée) en plus de la mesure intégrée à la demande.
- 2026-11-18 (V6) : réduction de bruit rééchantillonnée à 48 kHz quand la carte son tourne à une autre fréquence ; réglage de l'égaliseur sans rouvrir le lecteur du clip pendant la lecture.
- 2026-11-18 (V6) : glisser le séparateur avant / après directement dans le viewer ; scopes RGB parade.
- 2026-11-18 (V7) : vraie 3D (calques 2,5D, caméra à point d'intérêt avec orbite, profondeur de champ, gizmo 3D, `SetLayer3D` / `SetCamera3D`) : retirée de V7 par l'utilisateur (trop lourde), pour une version suivante. Le renderer garde des matrices 4×4 pour l'accueillir.
- 2026-11-18 (V7) : `SetParent` qui garde la place à l'écran (compensation de la position, de l'échelle et de la rotation, comme After Effects) ; trajectoires de position courbes (poignées de Bézier spatiales) ; parent qui suit la moitié droite d'un clip coupé.
- 2026-11-18 (demande utilisateur, motion design) : SVG « complet ». Fait : texte, images incrustées, .svgz. Reste, par
  ordre de valeur : (1) import d'un SVG en calques séparés (un clip par groupe de premier niveau, parenté à un pivot V7)
  pour animer logo et mascotte pièce par pièce ; (2) rendu net à tout zoom (re-rastériser à l'échelle affichée au lieu
  de 2048 px fixes) ; (3) SVG animés (SMIL, CSS) et Lottie (`velato`) ; (4) tracé de chemin (trim path) et morphing.
- 2026-11-18 (recherche UX keyframes : Flow, Ease and Wizz, Jitter, Figma Motion, Apple Motion). Fait : courbe
  d'easing dessinée dans chaque segment des lignes de keyframes. Reste : poignées de bord pour étirer un bloc de
  keyframes ; indicateur d'auto-key visible ; recettes appliquées à plusieurs clips avec cascade (stagger) ; aperçu
  animé au survol d'une vignette d'easing ; points de timing sur la trajectoire du viewer ; bascule valeur / vitesse
  dans l'éditeur de courbe ; pelure d'oignon.
- 2026-11-19 (refonte UI, décision de l'utilisateur : milestone à part après la refonte) : composants, formats déclinés et
  charte de marque à la Figma (`docs/ux-refonte/research/research-2-motion.md` §2). Trois couches : charte du projet
  (couleurs, polices, durées et courbes nommées, logos, styles de texte et de sous-titres), composants (arbre de clips en
  auto layout, 5 à 8 propriétés exposées, variantes, entrée / maintien élastique / sortie, réglages par format) et
  instances dans la timeline (écarts seulement). Exemples : titre, lower third qui suit la longueur du nom, styles de
  sous-titres en composants. Format décliné : une séquence maîtresse + des modes 16:9 / 9:16 / 1:1 / 4:5 avec point focal
  par plan, « Exporter tous les formats ». Modèle : `ClipSource::Component`, composants aplatis en clips AVANT lecteur et
  export (aucun nouveau chemin de rendu), `format_version` 3.
- 2026-11-19 (refonte UI, « réinventer le montage », `docs/ux-refonte/research/research-1-montage.md` §3) :
  - brief persistant : le but du montage en une phrase, toujours visible, contre lequel l'agent juge chaque proposition ;
  - relecteur IA : l'agent regarde le montage et annote la timeline (« le rythme tombe », « la musique couvre la voix »),
    chaque note avec « corriger » ;
  - journal du « pourquoi » : chaque proposition appliquée garde sa raison dans l'Historique, annulation sélective ;
  - variantes par plan : plusieurs prises ou plans de coupe par emplacement, parcourus aux flèches, classés par l'agent ;
  - agent en branche de séquence : il travaille sur une copie, comparaison A/B, fusion clip par clip (Command API, MCP).
- 2026-11-24 (audit Bob, accueil, compte, `docs/audit/2026-11-24/07-bob-accueil-compte.md`) :
  - fondu court entre « Avant » et « Après » dans le viewer : l'image est dessinée par wgpu, un fondu demande deux
    textures et un mélange côté rendu (aujourd'hui le changement est immédiat) ;
  - sortie animée de la barre de proposition et de la section de Bob (les composants lisent la proposition, qui
    disparaît du store avant la fin de l'animation : il faudrait en garder une copie le temps de la sortie) ;
  - invite à la découverte aussi pour un clip sans piste son séparée (vidéo avec son lié lu dans le média).


## Texte et sous-titres (audit 2026-11-24)
- Aperçu réel du style au survol dans le viewer (P2-2) : demande un rendu Rust de la page courante avec le style survolé.
- Sous-titres activables en piste séparée dans le MP4 (P2-5) : l'export incruste seulement ; demande un muxage mov_text côté Rust.
- Le tiroir de la bibliothèque ne se replie pas après un dépôt de texte (WorkspaceShell écoute seulement médias et transitions).

- 2026-11-24 (audit, lot suivi, P1-6) : détection automatique de visage pour « Flouter un visage ». Aujourd'hui l'utilisateur déplace un cadre de départ proposé (rectangle debout au tiers haut, `faceStartBox`) puis le suivi pose le flou. Analyse : un détecteur local sans modèle lourd ni licence douteuse n'existe pas dans la pile actuelle. Pistes : (1) UltraFace / BlazeFace en ONNX (~1 Mo, licences MIT / Apache 2.0) via `ort` ou `tract`, sur la première image du clip, un cadre par visage, l'utilisateur choisit ; (2) Vision (macOS) et Windows.AI.MachineLearning par plateforme, sans modèle livré mais deux chemins à maintenir. À trancher : taille du binaire, `ort` demande une bibliothèque native. Choix de modèle à valider avec l'utilisateur avant tout code.


## Coquille et navigation (audit du 2026-11-24, restes)
- R-9 : fusionner l'onglet Fichiers dans Médias (sélecteur « Ce projet / Dossiers ») et ranger les plugins dans un menu « + » ; seuls Effets et Transitions sont réunis pour l'instant.
- R-10 : feuille d'export modale à droite du moniteur, montage visible dessous ; en attendant, le bouton Exporter devient « Retour au montage » dans l'espace Export.
- R-8 : « keyframe » reste dans les libellés du panneau Courbes, de la timeline et de l'Inspector (seuls le menu et le nom de l'espace de travail disent « images clés »).
- Raccourcis : préréglages Premiere Pro et Final Cut Pro écrits de mémoire (non vérifiés sur les pages officielles) ; export JSON par le presse-papiers (pas de commande d'écriture de fichier libre).
- Fondu croisé au changement d'espace de travail : écarté pour l'instant (la zone transparente du moniteur ne doit pas avoir de parent animé).


## Dérush et viewer (audit du 2026-11-24, lot derush)

- Tri des médias mémorisé par projet (aujourd'hui : réglage global + choix gardé pour la session).
- 2026-11-24 (0.3) : vrais dossiers (chutiers) éditables dans le panneau Médias : créer, renommer, déplacer des médias, gardés dans le projet (champ `folder` de `MediaAsset` et migration `format_version`) ; aujourd'hui « Regrouper par dossier » est dérivé du chemin, sans rien changer au modèle.
- Plein écran du viewer = panneau agrandi dans la fenêtre (`toggleMaximized`) ; un vrai plein écran du système (fenêtre
  seule, sans panneaux) demande la permission `core:window:allow-set-fullscreen` et un viewer sans habillage.
- Graduations des scopes flottants et poignée de rotation du viewer (points 13 et 18) : non revérifiées à l'écran.
- Plusieurs plages sélectionnées à la fois dans la barre du média (Cmd+clic) : une seule plage est sélectionnable.


## Animation (audit du 2026-11-24, lot animation)

- Éditeur valeur / temps : vue vitesse (dérivée), plusieurs propriétés superposées, sélection au rectangle et
  déplacement de plusieurs keyframes, zoom à la molette ancré sous le curseur (aujourd'hui le cadre s'ajuste seul).
- Bouton « Lier à… » aussi dans la barre contextuelle de la timeline (action `motion.linkTo` déjà au registre).
- Aperçu au survol par une vraie lecture en boucle de la plage (aujourd'hui des seeks toutes les 160 ms).

- 2026-11-24 (audit 06, couleur et son, restes) :
  - normalisation du niveau par clip ou par piste (mesure de loudness par clip, aujourd’hui seulement le mixage entier) ;
  - roues : une force par roue (les ombres et les hautes lumières partagent `split_amount`, `fs_color` n’a plus de case libre dans les 16 valeurs) ;
  - aperçu sonore de 5 s du ducking et écoute A / B de « Nettoyer la voix » (il faut un rendu audio hors lecture) ;
  - courbes de couleur, isolation de la voix par modèle ML, mesure true peak sur les vumètres ;
  - correction automatique mesurée sur le clip seul (aujourd’hui sur l’image composée à la tête de lecture).


## Timeline (audit UX du 2026-11-24, lot timeline)

- Navette : son à 2x par `atempo` en direct (aujourd'hui coupé hors de 1x) ; lecture arrière continue décodée
  (aujourd'hui par sauts d'image) ; K maintenu + glisser la souris pour un scrub fin.
- « Insérer à la coupe la plus proche » (Smart Insert de Resolve, F9) pour `,`.
- Petit « + » au survol d'une coupe sans transition, qui ouvre le choix des transitions.
- Aperçu en direct de la suite qui recule pendant une insertion pour un clip coupé en deux (seuls les clips qui
  commencent après le point d'insertion sont montrés décalés).

## Studio et autres logiciels (2026-11-24, idée de l'utilisateur)

- Nom de studio au-dessus de Bobine, avec un domaine commun (pistes : focale.app, travelling.app) : `api.`, `compte.`,
  `mail.` (expéditeur Resend) partagés par tous les logiciels, une seule validation Paddle, un compte unique. La vitrine
  de chaque produit reste sur son propre domaine ou sous un chemin (`studio.app/bobine`), pas en sous-domaine.
- Launcher façon Creative Cloud, précisé par l'utilisateur : installer, mettre à jour et lancer les apps ; parcourir
  ses fichiers en ligne ; gérer compte, quotas et abonnements ; marketplace commune. À construire à partir du 2e
  logiciel ; doit rester léger (pas de service résident lourd), et chaque app doit rester utilisable sans lui.
- Abonnement « One » qui regroupe tous les logiciels du studio (en plus des abonnements par logiciel). Le jeton de
  droits porte alors des droits par app (`bobine:pro`…) et « One » les accorde tous ; quotas IA à mettre en commun ou non.
- Utilitaire image et vidéo (2026-11-24, idée de l'utilisateur) : visionneuse rapide, conversion par lot, amélioration
  (agrandissement, débruitage, ralenti par images intermédiaires). Même moteur que le plugin Scaline (knowledge/14),
  dans une crate sans Tauri ni modèle de Bobine, servie à l'app autonome ET au plugin. Porte d'entrée gratuite
  (visionneuse, conversion), amélioration payante avec le compte et les crédits du studio. ATTENDRE le plugin Scaline
  (0.3) pour tester les algos avant de lancer l'app. Points à trancher : pas de x264/x265 (LGPL), HEIC / AVIF / RAW
  hors FFmpeg (libheif, libraw).
