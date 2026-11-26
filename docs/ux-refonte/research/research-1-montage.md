# Recherche UX 1 : logiciels de montage (pour la refonte de Bobine)

Date : 2026-11-19. Méthode : recherche web (résultats parfois sous forme de blogs comparatifs et d'avis agrégés, donc partiels) complétée par la connaissance de l'auteur des produits. Chaque affirmation est marquée **[source]** quand elle vient du web, **[connu]** quand elle vient de connaissances antérieures non revérifiées. Les avis Reddit n'ont pas pu être lus directement (la recherche renvoie Trustpilot, forums éditeurs, blogs) : les frustrations sont donc à confirmer par un balayage manuel de r/VideoEditing, r/finalcutpro, r/davinciresolve avant de trancher.

## 0. Ce que l'état de l'art 2026 dit en une page

- **Final Cut Pro 12** (janvier 2026, intégré à Apple Creator Studio) : Transcript Search et Visual Search en langage naturel (Apple silicon, anglais US au départ), détection de beat avec grille ; **12.3 (30 juin 2026)** : Generate Captions, Auto Mask, Match Color. Accueil mitigé : « la recherche ne réinvente pas mon workflow ». [newsshooter](https://www.newsshooter.com/2026/01/28/final-cut-pro-12-0/), [fcp.cafe](https://fcp.cafe/news/20260129/), [Larry Jordan 12.3](https://larryjordan.com/articles/new-features-in-apple-final-cut-pro-12-3/), [ProVideo Coalition](https://www.provideocoalition.com/whats-new-in-final-cut-pro-12-and-more/)
- **Adobe Premiere (ex-Premiere Pro, renommé « Premiere 26 » en janvier 2026)** : AI Object Mask (survol + clic, masque suivi dans le plan), Generative Extend étendu (360p à 4K, tous formats), Media Intelligence (recherche visuelle, transcript, métadonnées), masques de forme redessinés. Je n'ai pas trouvé de source décrivant une vraie refonte globale de l'UI. Une régression 2026 de l'outil Ripple a mis en colère les éditeurs expérimentés. [PetaPixel](https://petapixel.com/2026/01/20/rebranded-adobe-premiere-26-arrives-with-one-click-object-tracking), [Digital Production](https://digitalproduction.com/2026/01/22/premiere-drops-the-pro-and-picks-up-some-serious-ai/), [ProVideo Coalition](https://www.provideocoalition.com/new-ai-and-masking-tools-in-premiere-plus-major-upgrade-to-after-e%EF%AC%80ects/), [fil Adobe sur Ripple](https://community.adobe.com/questions-729/how-do-i-revert-the-ripple-edit-tool-back-to-how-it-worked-before-the-recent-2026-updates-1550681)
- **DaVinci Resolve 20** (avril 2025) : IntelliScript (timeline générée depuis un script), AI Audio Assistant (mixage automatique), IntelliCut (suppression de silences, découpe par locuteur), Dialogue Matcher, Music Editor (durée cible), Magic Mask v2. Page Cut : palette voix off avec marqueurs de cue et téléprompteur, mixeur audio complet, ripple audio, « safe trimming » qui empêche d'écraser des coupes. Studio 295 $ une fois, version standard gratuite. [Blackmagic](https://www.blackmagicdesign.com/media/partial/release/20250404-02), [CineD](https://cined.com/davinci-resolve-20-released-with-handful-of-ai-assisted-features), [No Film School](https://nofilmschool.com/davinci-resolve-20-update), [ProVideo Coalition](https://www.provideocoalition.com/davinci-resolve-20-released/)
- **Descript** : montage par le texte reste la référence ; Underlord (agent) critiqué pour lenteur, résultats inégaux et crédits imprévisibles. [Canny Descript](https://descript.canny.io/feature-requests/p/problems-with-new-underlord-ai-features), [eesel](https://www.eesel.ai/blog/descript-reviews), [Trustpilot](https://www.trustpilot.com/review/descript.com?page=9)
- **CapCut desktop** : champion du time-to-first-edit et des effets tendance, mais 900 des 2 881 avis négatifs analysés citent Pro, paywall ou abonnement ; un seul effet « Pro » bloque l'export. [unstar](https://unstar.app/blog/capcut-everything-is-pro-now-cant-export-reviews-2026), [Trustpilot](https://ca.trustpilot.com/review/www.capcut.com?page=4), [CostBench](https://costbench.com/software/video-editing/capcut/reviews/)
- **Screen Studio** : zooms automatiques sur les clics, curseur lissé, keyframes en losanges sur la timeline, bascule auto/manuel. Faiblesse : suit mal les interactions rapides. [daveswift](https://daveswift.com/screen-studio/), [dev.to](https://dev.to/pickuma/screen-studio-review-the-macos-screen-recorder-that-makes-every-recording-look-produced-3a02), [Product Hunt](https://www.producthunt.com/products/screen-studio/reviews?page=2)
- **Submagic / Opus Clip** : Submagic = 35+ styles de sous-titres animés (mot par mot, mise en avant de mots-clés), Opus = extraction de clips avec « score ». Reproches : plans et crédits, clips choisis pas toujours les meilleurs. [Submagic vs Opus](https://www.submagic.co/blog/opus-clip-vs-submagic), [Blotato](https://www.blotato.com/blog/submagic-alternatives), [Zemith](https://www.zemith.com/en/learn/submagic-review) (sources partisanes)
- **Riverside** (montage par le texte, Magic Clips : « utilisable, pas brillant »), **Kapwing** (collaboratif navigateur, vidéo générée depuis un prompt, IA inégale), **Clipchamp** (meilleur gratuit : 1080p sans filigrane, sous-titres IA, silences). [Riverside](https://riverside.com/blog/best-ai-video-editor), [Massive](https://massive.io/gear-guides/the-best-ai-video-editor/), [Beebom](https://beebom.com/best-ai-video-editors/amp/)
- **iMovie** : timeline magnétique simplifiée, le point d'entrée Apple. [Movavi](https://www.movavi.com/learning-portal/final-cut-pro-vs-imovie.html), [TechRadar](https://www.techradar.com/versus/imovie-vs-fcp-x-which-is-best)
- **Autres références notables** [connu] : **Gling** (YouTubeurs : coupe silences et faux départs, mise en page en un passage), **LosslessCut** (zéro friction, 1 geste), **Cap / Cursorful** (concurrents Screen Studio), **Captions.ai/Mirage** (retouche du regard, dubbing), **Runway / Luma Modify** (édition générative par prompt), **Frame.io C2C / Adobe Firefly Video** (pour la revue). À revérifier : ces cinq-là ne sont pas passés par la recherche web.

---

## 1. Patterns à voler (22)

Légende : **Source** / **Pourquoi ça marche** / **Pour Bobine**. Bobine a déjà : panneaux dockables, layouts de travail, Inspector par intention, agent avec propositions Appliquer/Annuler, sous-titres, keyframes, caméra 2D, dérush, tour de découverte. Les adaptations tiennent compte de ça.

1. **Transcript = timeline parallèle, sélection de texte = sélection de clip**
   - Source : Descript, Riverside, FCP 12 Transcript Search.
   - Pourquoi : la parole est la façon la plus rapide de repérer où couper ; supprimer un mot est un geste que tout le monde connaît.
   - Bobine : le panneau Sous-titres/transcript devient un vrai mode d'édition : sélectionner une phrase surligne la plage sur la timeline, Suppr fait un ripple delete (via `Command` annulable), glisser une phrase la déplace. Une ligne de texte barrée = coupe en prévisualisation, validée en un geste.

2. **Recherche en langage naturel dans le dérush, résultats posés sur la timeline des médias**
   - Source : FCP 12 (Transcript/Visual Search), Premiere Media Intelligence.
   - Pourquoi : retrouver « le plan où elle rit » remplace le scroll de 300 clips.
   - Bobine : la recherche de transcript existe (V1) ; ajouter la recherche visuelle locale (embeddings d'images échantillonnées) et rendre chaque résultat **glissable avec sa plage In/Out déjà posée**, pas seulement le média entier.

3. **Premier montage en moins de 60 s : « dépose, ça coupe »**
   - Source : CapCut, Clipchamp, iMovie (glisser un fichier = timeline prête).
   - Pourquoi : le temps jusqu'à la première coupe décide de la rétention. CapCut place le média, ouvre l'Inspector et propose les sous-titres sans question.
   - Bobine : déjà la zone de dépôt à l'accueil. Mesurer le time-to-first-edit comme KPI (cible 30 s : dépôt, lecture, première coupe `S`/`C`) et supprimer toute boîte de dialogue entre dépôt et lecture (la transcription part en tâche de fond, jamais bloquante).

4. **Timeline magnétique sans piste visible par défaut, pistes révélées à la demande**
   - Source : Final Cut Pro, iMovie.
   - Pourquoi : l'histoire principale (le « primary storyline ») est un ruban unique qui se referme tout seul ; les clips connectés (B-roll, musique) s'y accrochent. Moins de charge mentale que le ciblage de pistes de Premiere (cf. plaintes sur le track targeting).
   - Bobine : un mode « Ruban » (défaut pour novices) : piste principale magnétique + clips connectés ; le mode « Pistes » (actuel) reste à un raccourci. Même modèle de données, deux habillages, le basculement ne touche jamais la sélection (règle déjà en place pour les layouts).

5. **Safe trimming / rogner sans détruire**
   - Source : DaVinci Resolve Cut page.
   - Pourquoi : un trim qui n'écrase jamais le voisin supprime la peur d'abîmer le montage.
   - Bobine : `TrimClip` s'arrête déjà au média ; faire pareil avec les voisins (le glisser se bloque avec un petit « ressort » visuel et une infobulle « Maj pour écraser »).

6. **Chaque geste a un résultat visible dans la seconde (feedback de l'outil)**
   - Source : Resolve Cut (aperçu au survol de la timeline source), FCP (skimming).
   - Pourquoi : le skimming (survol = lecture sans clic) donne le contrôle sans mode.
   - Bobine : skimming sur tous les médias du dérush et sur la timeline avec un son optionnel, décodage via le pool vidéo existant (seeks numérotés déjà là).

7. **Zooms automatiques = keyframes visibles et éditables, bascule auto/manuel**
   - Source : Screen Studio.
   - Pourquoi : l'IA propose, l'utilisateur voit des losanges sur la timeline et les déplace. Rien n'est une boîte noire.
   - Bobine : toute génération IA (zooms, caméra 2D, coupes) produit des objets natifs (keyframes V5, clips caméra V7), jamais des effets opaques. Un badge « Auto » sur ces objets, qui devient « Manuel » dès qu'on y touche.

8. **Cursor smoothing / lissage de mouvement pour captures d'écran**
   - Source : Screen Studio, Cap.
   - Pourquoi : transforme une capture banale en tutoriel soigné, effet « waouh » en 10 s.
   - Bobine : un preset « Enregistrement d'écran » : import d'une capture, détection des clics (si métadonnées) ou du mouvement, zoom caméra 2D sur l'activité, fond et coins arrondis. S'appuie sur V7 (caméra 2D, préréglages) sans nouvelle architecture.

9. **Sous-titres : galerie de styles qui se prévisualisent en direct sur MA vidéo**
   - Source : Submagic, CapCut.
   - Pourquoi : on choisit à l'œil, pas à la liste de paramètres ; le style Hormozi (mot actif coloré, emoji) est devenu une norme.
   - Bobine : V3 a 8 styles JSON. Ajouter : vignettes animées sur un vrai extrait de l'utilisateur (pas du texte factice), survol = aperçu dans le viewer, mise en avant automatique de mots-clés proposée par l'agent, emoji suggérés en option.

10. **Un seul panneau contextuel qui s'adapte à la sélection (Inspector par intention)**
    - Source : FCP Inspector, CapCut panneau droit, Premiere Essential Properties.
    - Pourquoi : on ne cherche pas où est le réglage, il vient à nous.
    - Bobine : déjà en V0. Pousser : trois niveaux explicites **Essentiel / Avancé / Expert** par groupe, mémorisés par type de clip, avec la touche Alt pour tout ouvrir temporairement. Le champ numérique reste toujours atteignable (« au pixel près »).

11. **Divulgation progressive par la molette et le zoom (densité variable)**
    - Source : Resolve (hauteur de piste), Logic/GarageBand, FCP (apparence des clips).
    - Pourquoi : un même clip affiche nom seul, puis vignettes, puis waveform et keyframes selon le zoom vertical.
    - Bobine : niveaux de détail du clip pilotés par la hauteur de piste (`draw.ts`) : à 24 px couleur et nom, 48 px vignette, 96 px waveform + lignes de propriétés. Pas de réglage, juste le geste de zoom.

12. **Couleur sémantique constante par type de contenu**
    - Source : FCP (rôles : dialogue bleu, musique vert, titres violet), Resolve.
    - Pourquoi : on lit la structure d'un montage sans lire un seul nom.
    - Bobine : déjà couleurs par type de clip. Ajouter les **rôles** audio (Voix, Musique, Effets) assignés automatiquement par l'IA locale (parole détectée par la VAD) et utilisés par la table de mixage et le ducking.

13. **Palette de commandes unique, d'abord langage naturel, puis commandes**
    - Source : Raycast/Linear (hors montage), Premiere (recherche d'effets), Resolve (Ctrl+/ ).
    - Pourquoi : un seul point d'entrée pour tout ; l'expert tape « vit 200 », le novice écrit « accélère ce plan ».
    - Bobine : la palette IA existe. Unifier : un seul champ, résultats groupés « Actions » (déterministes, instantanées, annulables) puis « Demander à l'agent » en dernière ligne. Montrer le raccourci à côté de chaque action : la palette enseigne le clavier.

14. **Proposition IA = prévisualisation « fantôme » sur la timeline, Entrée applique, Échap annule**
    - Source : Cursor/Copilot (diff inline), Descript (aperçu du texte barré), Resolve IntelliCut.
    - Pourquoi : on valide un résultat concret, pas un texte descriptif ; le coût d'erreur est nul.
    - Bobine : `proposal.ts` fait déjà cela. Renforcer : coupes proposées en rouge translucide sur la timeline, lecture « avec/sans » (A/B) d'une touche, et **application partielle** (clic sur une coupe pour l'exclure avant de valider).

15. **Mixage audio automatique en un bouton, avec explication**
    - Source : Resolve 20 AI Audio Assistant, Dialogue Matcher, Clipchamp (réduction du bruit).
    - Pourquoi : le son est le premier signe d'amateurisme et le plus difficile pour un novice.
    - Bobine : « Nettoyer le son » (réduction de bruit nnnoiseless, normalisation de loudness, ducking déjà là) en un bouton avec le **avant/après d'une touche** et un résumé d'une ligne (« voix −3 dB, bruit réduit, musique baissée sous la voix »).

16. **Suppression de silences et de faux départs avec seuil réglable et aperçu**
    - Source : Gling, Descript, Clipchamp, Resolve IntelliCut.
    - Pourquoi : le gain de temps immédiat le plus vendeur ; fonctionne parce que le curseur de sensibilité montre le résultat.
    - Bobine : M5 existe (VAD). Ajouter : détection des répétitions et mots de remplissage (« euh », reprises) via transcript, curseur de « respiration » conservée (80 à 300 ms), et marquer visuellement les coupes sur la forme d'onde.

17. **Voix off intégrée (palette + téléprompteur + cues)**
    - Source : Resolve 20 Cut page.
    - Pourquoi : on enregistre sans quitter le montage, la piste se place toute seule.
    - Bobine : bouton micro qui enregistre en place sous la tête de lecture, avec décompte et ducking de la musique pendant la prise ; téléprompteur alimenté par le script (cf. idée IntelliScript §3).

18. **Retour sonore et haptique discret ; animations d'état qui racontent ce qui se passe**
    - Source : FCP (snap), macOS natif, Linear.
    - Pourquoi : une coupe qui « aimante » avec un micro-mouvement de 80 ms et un léger clic haptique (trackpad) donne la sensation de matière.
    - Bobine : snap de la tête de lecture et des bords avec `--dur-*` courts, haptique du trackpad macOS via Tauri (plugin natif), son optionnel de coupe. Tout en transform/opacity, respect de `prefers-reduced-motion`.

19. **Aperçu instantané des presets au survol (effets, transitions, easing)**
    - Source : FCP (survol d'un effet = aperçu sur le plan), CapCut.
    - Pourquoi : on décide en 1 s au lieu de 10 clics essai-annulation.
    - Bobine : survol d'une vignette de transition ou d'effet = rendu temporaire dans le viewer sur le clip sélectionné (sans entrer dans l'historique), clic = application via `run()`.

20. **Accueil orienté reprise et modèle, pas page blanche**
    - Source : CapCut (modèles), Clipchamp, FCP (bibliothèques récentes).
    - Pourquoi : « Nouveau projet » vide produit de l'anxiété.
    - Bobine : déjà zone de dépôt + exemple. Ajouter des **recettes** : « Réseaux verticaux », « Interview », « Tutoriel d'écran », « Diaporama musical » qui posent format, sous-titres et layout, et proposent la première étape à l'agent.

21. **Export en un écran avec un seul choix évident, détails repliés**
    - Source : iMovie (partager), Clipchamp (1080p par défaut), Resolve page Deliver (trop dense : contre-exemple).
    - Pourquoi : 90 % des utilisateurs veulent « pour YouTube » ou « pour TikTok ».
    - Bobine : layout Export existe ; choisir la destination (pas le codec) en premier, estimation taille/durée visible, avancé replié, et notification macOS native à la fin avec « Afficher dans le Finder ».

22. **Tour de découverte « par événement » plus aide contextuelle en trace**
    - Source : Linear, Figma (hors montage), CapCut (astuces).
    - Pourquoi : on apprend en faisant. Bobine a déjà cela (V9). À voler en plus : un **journal d'astuces vues** et la suggestion de raccourci après trois usages à la souris du même geste (« Tu coupes souvent : essaie S »).

---

## 2. Anti-patterns (10)

1. **Paywall au moment de l'export** (CapCut : un effet ou une police Pro bloque l'export final). C'est la plainte n°1, 900 avis sur 2 881. Contrer : badge « Pro » visible AVANT d'ajouter l'élément, jamais de blocage en fin de parcours. [unstar](https://unstar.app/blog/capcut-everything-is-pro-now-cant-export-reviews-2026)
2. **Crédits IA imprévisibles** (Descript, Submagic). Les utilisateurs détestent ne pas savoir ce que coûte une demande. Contrer : coût affiché avant l'exécution, ou calcul local gratuit par défaut (c'est l'atout de Bobine). [eesel](https://www.eesel.ai/blog/descript-reviews)
3. **Agent lent et bavard sans retour intermédiaire** (Underlord). Une demande qui prend 30 s sans progression donne l'impression d'un plantage. Contrer : état en direct (« je cherche les silences… »), annulation immédiate, résultat partiel streamé. [Canny](https://descript.canny.io/feature-requests/p/problems-with-new-underlord-ai-features)
4. **Changer un comportement de base sans option de retour** (Premiere, ripple 2026). Les experts vivent sur leurs muscles. Contrer : chaque comportement d'édition derrière un réglage, ancien comportement documenté dans les notes de version. [fil Adobe](https://community.adobe.com/questions-729/how-do-i-revert-the-ripple-edit-tool-back-to-how-it-worked-before-the-recent-2026-updates-1550681)
5. **Ciblage de pistes qui oblige à faire des allers-retours souris** (Premiere). Contrer : la cible suit la sélection ou le clic (demande déjà ouverte chez Adobe). [fil Adobe](https://community.adobe.com/feature-requests-730/feature-request-smarter-video-track-targeting-based-on-selection-or-click-1328697)
6. **Snapping incohérent, clips qui sautent de piste** (Premiere, Olive). Si l'aimantation est imprévisible on la désactive, et on perd la précision. Contrer : snap visible (ligne de guide), toujours le même rayon en pixels, jamais de saut vertical sans intention. [fil Adobe](https://community.adobe.com/questions-729/premiere-pro-timeline-clips-jumping-between-channels-when-moving-1418356)
7. **En-têtes de pistes qui mangent la largeur** (Kdenlive et autres). Contrer : en-têtes compacts (déjà « noms visibles avec trait de couleur »), repliables, mode icônes seules. [KDE](https://discuss.kde.org/t/timeline-ux-ripple-performance/44174)
8. **Dix pages de Resolve : l'outil complet est une porte fermée pour le novice.** Sept « pages » = sept modèles mentaux. Contrer : un seul espace avec layouts, pas de pages (déjà la logique de Bobine).
9. **Transcript qui coupe des demi-mots** (Descript, plainte récurrente). Un montage par le texte qui produit des clics audio détruit la confiance. Contrer : micro-fondus de 3 ms (déjà V4), recalage sur la parole VAD (déjà), aperçu audio de chaque coupe. [Descript avis](https://www.eesel.ai/blog/descript-reviews)
10. **Sélection de « meilleurs clips » présentée avec un score de confiance trompeur** (Opus Clip : « pas toujours les meilleurs »). Un chiffre type 98/100 sans justification trompe. Contrer : raisons concrètes (« accroche forte à 0:12, question posée »), jamais de score nu. [Blotato](https://www.blotato.com/blog/submagic-alternatives)

Bonus à éviter : projets qui ralentissent au-delà de 30 min (Descript) : budget perf de Bobine à tester sur 2 h de rushes.

---

## 3. « Réinventer le montage » : où l'IA change le paradigme

Les idées ci-dessous cherchent un changement de modèle d'interaction, pas un bouton de plus. Elles s'appuient sur l'architecture existante (Command API unique, undo, propositions).

1. **Montage par intention avec un « brief » persistant.** L'utilisateur écrit en une phrase le but (« 60 s, ton sérieux, public débutant, vertical »). Ce brief reste visible et l'agent juge chaque proposition contre lui. Le montage devient une conversation avec un cahier des charges, pas des commandes isolées.
2. **Montage par le script (IntelliScript, en local).** Coller ou dicter un script, Bobine aligne les prises du dérush sur les phrases et construit une première timeline, plans alternatifs par phrase. Inspiration : [Resolve 20](https://www.blackmagicdesign.com/media/partial/release/20250404-02). Changement de paradigme : le script devient la source de vérité et la timeline un rendu.
3. **Timeline « à variantes » (alternatives par plan).** Chaque emplacement porte plusieurs prises/B-roll candidats ; l'utilisateur les parcourt avec les flèches comme un carrousel. Remplace l'essai-erreur par un choix guidé, et l'agent classe les variantes.
4. **Directeur de montage en temps réel (« relecture »).** Un mode où l'agent regarde le montage et annote la timeline : « ici le rythme tombe », « la musique couvre la voix », « ce plan est flou ». Des commentaires ancrés, comme un relecteur humain, chacun avec un bouton « corriger ».
5. **Rythme sur la musique et sur la parole.** Les coupes se calent sur les temps (détection de beat, [FCP 12](https://www.provideocoalition.com/whats-new-in-final-cut-pro-12-and-more/)) ET sur les respirations. Un curseur « énergie » compresse ou détend le montage entier (durée des plans, silences) en conservant le sens.
6. **Résumé et versions dérivées.** « Fais une version de 30 s » ou « une version verticale » : l'agent crée une NOUVELLE séquence liée (Bobine a déjà plusieurs séquences) avec cadrage intelligent suivant le sujet. Le master reste la source, les versions se mettent à jour quand il change.
7. **Dérush assisté par questions.** Au lieu de trier des médias : « Montre-moi tous les passages où elle parle de prix ». L'agent crée un bac intelligent (dynamique) avec extraits avec plage, utilisable comme source du montage. Les bacs deviennent des requêtes.
8. **Édition par geste vocal ou démonstration.** Dictée locale déjà là : « coupe ici, enlève le plan précédent, mets un fondu ». La parole pilote la tête de lecture en direct, comme un monteur à côté d'un assistant. Le geste manuel sert de démonstration : après trois coupes similaires, l'agent propose de répéter sur le reste (« applique à tous les plans »).
9. **Journal du « pourquoi » consultable.** Chaque proposition appliquée garde sa raison (« coupé car silence de 1,8 s ») dans l'historique. L'Historique devient un récit lisible et l'annulation peut être sélective (annuler cette décision-là, pas tout ce qui suit).
10. **Mémoire de style du créateur.** L'agent apprend sur les montages précédents (durée moyenne des plans, style de sous-titres, loudness cible, fondus favoris) et les propose en défaut. Stocké localement, exportable, effaçable. L'identité du créateur devient un « préréglage vivant ».
11. **Correction générative ciblée, hors-ligne en option.** Prolonger un plan trop court (Generative Extend, [Adobe](https://petapixel.com/2026/01/20/rebranded-adobe-premiere-26-arrives-with-one-click-object-tracking)), masquer un sujet (Object Mask, Auto Mask FCP 12.3). À traiter comme des « calques d'IA » éditables et réversibles, jamais des pixels cuits.
12. **Collaboration agent/humain sur la même timeline.** L'agent travaille sur une copie « branche » de la séquence (comme git), l'utilisateur compare visuellement les deux (A/B côte à côte) et fusionne clip par clip. S'appuie sur la Command API (transactions rejouables) et le serveur MCP déjà présent.

### Priorisation suggérée (impact novice × coût Bobine)
- **Court terme** : patterns 3, 5, 7, 9, 14 (application partielle), 16, 20, 22 ; idées IA 4 (relecture) et 9 (journal du pourquoi).
- **Moyen terme** : patterns 1, 2, 4 (mode Ruban), 11, 13 ; idées IA 1, 2, 7, 8.
- **Long terme / paris** : idées 3, 6, 10, 12.

### Limites de cette recherche
- Peu d'avis Reddit directement lus ; beaucoup de sources sont des blogs concurrents (Submagic, Riverside, Filmora, VEED).
- Statut exact du filigrane CapCut desktop contradictoire entre sources ; pas de source sur une refonte d'UI de Premiere 2026 ; FCP 12 : détails de l'UI (au-delà des fonctions IA) non vérifiés.
- Les patterns 4, 5, 6, 12, 18, 19 s'appuient surtout sur la connaissance antérieure des produits (**[connu]**), pas sur une source web de 2026.
