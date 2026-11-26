# Recherche de marché : le socle minimal d'un éditeur vidéo (Bobine v1)

Date : 2026-11-24. Complète `docs/ux-refonte/research/research-1-montage.md` (UX, 2026-11-19), sans la refaire.

Méthode et limites. Recherche web en mode standard, quelques pages lues en entier. Reddit n'est pas accessible à l'outil de lecture (échec de la lecture directe de r/VideoEditing) : aucun fil Reddit n'a été lu, seulement des synthèses de tiers. Les avis Trustpilot sont cités via les extraits de recherche. La plupart des comparatifs sont des blogs d'éditeurs concurrents ou d'affiliation : à lire comme des indices, pas comme des mesures. Aucun chiffre n'est inventé : quand un pourcentage manque, c'est écrit. Les marques [connu] viennent de ma mémoire, non revérifiée.

## 1. Synthèse en 10 lignes

1. Il n'existe pas d'étude publique qui classe les fonctions d'un éditeur par taux d'usage. Le meilleur chiffre : les sous-titres et la transcription sont l'usage d'IA n°1 en production vidéo (66 %, enquête Kapwing, déc. 2023). [Kapwing](https://kapwing.com/resources/future-of-video-and-ai)
2. Le « montage » en général (couper, assembler) concerne 58 % des créateurs qui utilisent l'IA (Adobe Express, 384 créateurs américains, déc. 2025), loin devant transitions et effets (42 %), miniatures, musique (37 %) et voix off (36 %). [Adobe Express](https://www.adobe.com/express/learn/blog/ai-video-tools)
3. Le prix est le frein n°1 à l'adoption d'outils IA : 35,4 % des répondants (n=240), le double de tout autre frein ; vie privée ou confiance 17,1 % ; complexité 16,3 %. [VIDIO](https://www.vidio.ai/en-AU/blog/article/ai-video-editing-adoption-sentiment-early-2026-vidio-user-survey)
4. Premier motif de colère : les paywalls et crédits opaques (CapCut, Descript, Opus). Deuxième : la stabilité de Premiere. Troisième : les conditions d'utilisation (CapCut, juin 2025).
5. Le socle « parlé face caméra » est : import, découpe, suppression des silences et des ratés, sous-titres animés, 9:16, nettoyage audio, export. Le montage par le texte est le meilleur différenciateur, mais pas un critère d'achat prouvé.
6. Les outils IA spécialisés (Gling, Recut, TimeBolt) se vendent sur UNE promesse : couper les silences en minutes. Gling à environ 10 à 15 $/mois, Recut à partir de 99 $ une fois, TimeBolt environ 247 $ une fois (prix contradictoires selon les sources).
7. Les utilisateurs veulent relire avant coupe : même les outils de silences conseillent une vérification humaine ; Descript déconseille de supprimer tous les fillers (voix robotique).
8. Seuls 6 % des créateurs publient des vidéos IA sans retouche manuelle ; 74 % trouvent les outils de vidéo générative en dessous des attentes. Un agent qui propose et fait valider colle à l'attente. [Kapwing](https://kapwing.com/resources/future-of-video-and-ai)
9. Trou de marché probable : un outil local, hors ligne, sans compte pour les silences, les sous-titres et le 9:16 francophones, à prix fixe, avec une timeline éditable. Plusieurs concurrents vivent d'abonnements à crédits ou de cloud.
10. Recommandation : v1 = flux « importer, nettoyer, sous-titrer, recadrer, exporter » avec Bob qui propose les coupes. Tout le reste est bonus.

## 2. Fonctions : force du besoin, preuve, verdict

Légende : « Fort » = preuve chiffrée ou convergence de plusieurs sources ; « Moyen » = indices ; « Faible » = peu de preuve.

| Fonction | % ou force du besoin | Preuve | Verdict |
|---|---|---|---|
| Couper, assembler, montage de base | 58 % (montage, parmi les créateurs utilisant l'IA) ; considéré comme acquis par Movavi | [Adobe Express](https://www.adobe.com/express/learn/blog/ai-video-tools), [Movavi](https://www.movavi.com/news/us-video-creators-embrace-ai-tools-earlier-than-europeans-and-favor-horizontal-formats) | Must-have |
| Sous-titres automatiques | 66 % (usage IA n°1) ; parmi les fonctions IA les plus utilisées de CapCut (sans pourcentage) | [Kapwing](https://kapwing.com/resources/future-of-video-and-ai), [CapCut](https://www.capcut.com/newsroom/revealing-the-creative-trends-on-capcut-in-2025) | Must-have |
| Sous-titres animés mot par mot | Fort (Submagic vit de cela : 35+ styles) mais pas de pourcentage | [Submagic vs Opus](https://www.submagic.co/blog/opus-clip-vs-submagic) (source partisane) | Must-have pour le public créateur court format ; style simple en v1 |
| Suppression des silences et faux départs | Fort en usage (Gling, Recut, TimeBolt, AutoCut, Resolve 20 IntelliCut en font leur promesse), sans pourcentage public | [Gling](https://gling.ai/save-time), [Resolve 20](https://cined.com/davinci-resolve-20-released-with-handful-of-ai-assisted-features) | Must-have (cœur de la cible) |
| Retrait des mots parasites (euh) | Moyen : offert partout (Descript, Gling), mais Descript dit lui-même qu'il ne faut pas tout retirer | [Descript](https://www.descript.com/blog/article/how-to-remove-filler-words-but-know-which-to-keep) | Bonus de v1, à proposer avec validation |
| Montage par le texte | Moyen : référence de Descript, repris par Riverside, FCP 12 (recherche par transcription) ; aucune part d'usage trouvée | [Riverside](https://riverside.com/blog/best-ai-video-editor), [newsshooter](https://www.newsshooter.com/2026/01/28/final-cut-pro-12-0/) | Bonus fort (différenciant), pas un critère d'achat prouvé |
| Recadrage vertical 9:16 | Moyen à fort : 14 % demandent « édition instantanée par plateforme », 19 % le réemploi automatique de contenu | [Adobe Express](https://www.adobe.com/express/learn/blog/ai-video-tools) | Must-have pour la cible (shorts) |
| Export par plateforme | 14 % (voir ci-dessus) | idem | Must-have, mais simple : des préréglages |
| Nettoyage audio (bruit, voix) | Moyen : Descript Studio Sound, Resolve 20 Audio Assistant ; pas de pourcentage. Audio = souvent plus important que l'image [connu] | [Sonix](https://sonix.ai/resources/descript-review-pricing/) | Must-have léger (un bouton) |
| Musique et ducking | 37 % (choix de musique) ; ducking auto offert par Resolve et Premiere [connu] | [Adobe Express](https://www.adobe.com/express/learn/blog/ai-video-tools) | Bonus |
| Transitions et effets | 42 % | [Adobe Express](https://www.adobe.com/express/learn/blog/ai-video-tools) | Bonus (quelques-unes) |
| Animation, ralenti | 26 % et 18 % parmi les utilisateurs de fonctions avancées (Movavi) | [Movavi](https://www.movavi.com/news/us-video-creators-embrace-ai-tools-earlier-than-europeans-and-favor-horizontal-formats) | Bonus |
| Voix off, miniatures | 36 %, 37 % | [Adobe Express](https://www.adobe.com/express/learn/blog/ai-video-tools) | Hors périmètre v1 |
| Étalonnage, masques, 3D, vidéo générative | Besoin de semi-pros ; 74 % jugent la vidéo générative décevante | [Kapwing](https://kapwing.com/resources/future-of-video-and-ai) | Hors périmètre v1 |

Attention aux biais : les échantillons sont petits (384 ; 245), américains ou issus de vendeurs. Le chiffre Kapwing date de fin 2023.

## 3. Frustrations classées

Classement par récurrence et gravité (jugement de l'auteur sur des sources partielles).

1. **Paywall et prix imprévisibles.** CapCut : 900 des 2 881 avis négatifs analysés citent Pro, paywall ou abonnement ; un seul effet « Pro » peut bloquer l'export ([unstar](https://unstar.app/blog/capcut-everything-is-pro-now-cant-export-reviews-2026), repris de la recherche 1). Hausse du Pro annuel de 77 à 180 $ rapportée par un blog d'éditeur concurrent, à confirmer. [async](https://async.com/blog/capcut-terms-of-service/). Le prix est le frein n°1 chez VIDIO (35,4 %).
2. **Crédits opaques.** Descript : avis Trustpilot disant qu'une édition de 15 minutes a vidé les crédits, que retirer les mots parasites coûte désormais des points, plan Creator à 24 $/mois avec 800 crédits qui ne se reportent pas. [Trustpilot](https://www.trustpilot.com/review/descript.com?page=3), [Sonix](https://sonix.ai/resources/descript-review-pricing/). Opus Clip : crédits décomptés à la minute de source, non remboursés si on supprime le projet. [castmagic](https://www.castmagic.io/blog/opus-clip-pricing) (source concurrente).
3. **Instabilité.** Premiere : crashs, projets corrompus, fuites de mémoire, récurrents selon les guides 2026 ; un créateur a quitté Premiere après deux mois de crashs. Resolve n'est pas exempt (un auteur Fstoppers l'a trouvé « buggy et lent »). [digitalproduction](https://digitalproduction.com/2025/09/01/goodbye-adobe-premiere/), [Fstoppers](https://fstoppers.com/review/goodbye-adobe-premiere-hello-da-vinci-resolve-466649)
4. **Conditions d'utilisation et propriété du contenu.** CapCut, juin 2025 : licence « perpétuelle et mondiale » jugée abusive par la presse ; CapCut conteste cette lecture. 41,7 % des répondants VIDIO s'inquiètent de la propriété du contenu. [Digital Camera World](https://www.digitalcameraworld.com/tech/social-media/capcuts-new-terms-of-service-are-angering-the-internet-and-so-confusing-that-video-editors-are-asking-chatgpt-to-decipher-them), [TechRadar](https://www.techradar.com/pro/popular-video-editing-app-capcut-wants-to-use-any-content-you-produce-for-free-forever-heres-what-you-should-know), [VIDIO](https://www.vidio.ai/en-AU/blog/article/ai-video-editing-adoption-sentiment-early-2026-vidio-user-survey)
5. **Courbe d'apprentissage.** Resolve demande des semaines ; 16,3 % citent la complexité comme frein ; 15,8 % un décalage avec leur façon de travailler. [Digital Production](https://digitalproduction.com/2026/03/18/getting-your-bearings-switching-from-premiere-pro-to-davinci-resolve/)
6. **Qualité inégale de l'IA.** Underlord : boucles de dialogue, sorties abîmées ; Opus Clip : clips pas toujours les meilleurs ; premiers 74 % de déception pour la vidéo générative. [Trustpilot](https://www.trustpilot.com/review/descript.com?page=3), [Kapwing](https://kapwing.com/resources/future-of-video-and-ai)
7. **Régressions sur des outils appris par cœur.** Outil Ripple de Premiere modifié en 2026. [fil Adobe](https://community.adobe.com/questions-729/how-do-i-revert-the-ripple-edit-tool-back-to-how-it-worked-before-the-recent-2026-updates-1550681)
8. **Cloud obligatoire.** Plus rare dans les chiffres (17,1 % de frein vie privée) mais fréquent dans les synthèses de discussions Reddit. [Discury](https://discury.io/report/best-ai-video-editors-2025-reddit) (dix posts seulement).

Les « interdiction aux États-Unis » de CapCut et les avis de Filmora, iMovie et Clipchamp n'ont pas été recherchés à fond ici : voir la recherche 1 [connu].

## 4. Concurrents IA

Prix de blogs et d'agrégateurs, souvent contradictoires : à revérifier sur les pages officielles avant tout usage.

| Outil | Prix rapporté | Promesse | Loué | Reproché |
|---|---|---|---|---|
| Descript | Hobbyist 16 $, Creator 24 $/mois (annuel), crédits IA 800/mois non reportés | Montage par le texte, Underlord (agent) | Référence du montage par le texte ; mots parasites en 4 modes (supprimer, laisser un blanc, barrer, retirer du script) | Crédits qui fondent, facturation passée de heures à minutes en sept. 2025, lenteur et résultats inégaux d'Underlord ([Sonix](https://sonix.ai/resources/descript-review-pricing/), [hackceleration](https://hackceleration.com/labs/review/descript)) |
| Gling | Environ 10 à 15 $/mois ; gratuit limité à une vidéo d'une heure | Coupe silences, faux départs, mots parasites pour YouTubeurs ; export de timeline éditable | « Bouée de sauvetage » pour le face caméra (un avis G2) | Il faut relire : confond parfois intros et bonnes prises (source concurrente) ; peu d'avis indépendants trouvés ([nemovideo](https://www.nemovideo.com/th/alternative/gling), [G2](https://www.g2.com/products/gling/reviews)) |
| TimeBolt | Environ 247 $ une fois (un blog) ; autre source : prix non public | Silences, zoom sur le locuteur, multipiste | Plus complet des outils desktop de silences | Interface datée [connu] ; prix flou ([blitzcut](https://blitzcutai.com/blog/timebolt-pricing-2026)) |
| Recut | Packs à partir de 99 $ sans abonnement, Mac seulement | Silences uniquement | Prix fixe, simple | Pas de zoom ni de multipiste ([toolradar](https://toolradar.com/compare/recut-vs-timebolt)) |
| AutoCut (plugin Premiere et Resolve) | Environ 9,9 à 19,8 $/mois (source ancienne) | Silences, sous-titres animés, multicaméra, zooms | Intégré à l'éditeur déjà utilisé | Dépend de Premiere ou Resolve ; données de prix périmées possibles ([autocut](https://www.autocut.com/en/blogs/timebolt-alternative/), page de l'éditeur) |
| Submagic | Starter 19 $/mois (12 $ en annuel) pour 15 vidéos | 35+ styles de sous-titres animés | Rendu « prêt à poster » | Quotas par vidéo ; clips non choisis (source partisane) ([Submagic](https://www.submagic.co/blog/opus-clip-vs-submagic)) |
| Opus Clip | Starter 15 $, Pro 29 $/mois | Extraction de clips scorés depuis une longue vidéo | Gain de temps pour le réemploi | Crédits par minute de source, non remboursés ; environ 20 % d'avis un étoile sur Trustpilot (chiffre d'un blog, non confirmé) ([eesel](https://eesel.ai/blog/opusclip-pricing), [dev.to](https://dev.to/futurestackreviews/opusclip-review-most-people-buy-the-wrong-plan-1lp5)) |
| Vizard | 14,50 et 19,50 $ (page citée au 9 nov. 2026) | Clips courts | Alternative à Opus | Crédits à la durée de la source ; édition seulement sur le web ([techpresso](https://academy.techpresso.co/reviews/is-vizard-worth-it)) |
| CapCut (auto-sous-titres) | Gratuit puis Pro | Sous-titres, AutoCut, effets tendance | Premier montage le plus rapide | Paywall, CGU, ban américain ([unstar](https://unstar.app/blog/capcut-everything-is-pro-now-cant-export-reviews-2026)) |
| Riverside Magic Clips | Abonnement [connu] | Clips depuis enregistrements | Intégré à l'enregistrement | « Utilisable, pas brillant » ([Riverside](https://riverside.com/blog/best-ai-video-editor)) |
| Premiere 26, Resolve 20, FCP 12 | Abonnement Adobe ; Resolve gratuit / Studio 295 $ une fois ; FCP via Apple Creator Studio | IA intégrée : silences (Resolve IntelliCut), recherche par transcription (FCP), masques | Outils complets | Courbe d'apprentissage, lourdeur, IA encore partielle |

Reste mal servi (voir section 7) : le français, le « tout dans un seul outil local », le contrôle de ce que l'IA a changé.

## 5. Attentes vis-à-vis d'un agent IA

Preuves directes rares. Ce qui est établi :

- **Relire avant d'appliquer.** Seuls 6 % publient sans retouche manuelle ; la qualité et la justesse sont la première inquiétude (63 % des petites structures). [Kapwing](https://kapwing.com/resources/future-of-video-and-ai) Gling décrit lui-même sa sortie comme une proposition à relire. [Gling](https://gling.ai/save-time) Les outils de mots parasites offrent le « barré » plutôt que la suppression sèche pour garder la main. [Descript aide](https://help.descript.com/script-editing/filler-words)
- **Pas de décision seule.** 18,4 % pensent que l'IA limite leur créativité ; 24 % sont indécis ; 33,2 % y voient une source d'idées. [VIDIO](https://www.vidio.ai/en-AU/blog/article/ai-video-editing-adoption-sentiment-early-2026-vidio-user-survey)
- **Coûts lisibles.** Les crédits opaques (Descript, Opus) sont la plainte la plus nette sur l'IA. Un coût annoncé avant chaque action manque à tous.
- **Données.** 41,7 % craignent pour la propriété du contenu ; 17,1 % voient la vie privée comme un frein. Les discussions Reddit synthétisées parlent de refus du cloud obligatoire, mais c'est un échantillon de dix posts. [Discury](https://discury.io/report/best-ai-video-editors-2025-reddit)
- **Gain de temps réel.** 56 % économisent plus de 30 minutes par vidéo (Adobe Express). Chez VIDIO, 41,5 % gagnent moins d'une heure par semaine : l'IA rapporte, mais modestement. [Adobe Express](https://www.adobe.com/express/learn/blog/ai-video-tools)
- **Ce qui est le plus demandé** : réemploi automatique (19 %), éditions par plateforme (14 %), aide pendant le tournage (14 %). 50 % ressentent la pression d'adopter l'IA. [Adobe Express](https://www.adobe.com/express/learn/blog/ai-video-tools)
- **Public.** 31 % des audiences remarquent l'IA sans s'en soucier ; 2 % réagissent mal : pas un frein pour des coupes et des sous-titres. [Adobe Express](https://www.adobe.com/express/learn/blog/ai-video-tools)

Conséquences pour Bob : proposer sous forme de liste de coupes annulables, montrer ce qui change, annoncer le coût s'il y en a, rien d'envoyé sans accord, et tout rester éditable sur la timeline. Ce sont des déductions de l'auteur à partir des chiffres ci-dessus, non des attentes mesurées.

## 6. Exigences non fonctionnelles

Données directes quasi absentes : tout ce qui suit est surtout qualitatif.

- **Stabilité.** Critère récurrent contre Premiere (crashs, corruption de projet) ; un guide 2026 l'appelle « thème récurrent depuis des années ». Pas de taux de crash publié. Exigence : sauvegarde automatique et reprise après crash, à tester. [digitalproduction](https://digitalproduction.com/2025/09/01/goodbye-adobe-premiere/)
- **Vitesse d'export.** Un témoignage rapporte 30 secondes sous Resolve contre 20 minutes sous Premiere sur un même projet (cas isolé, forum Adobe). [Adobe community](https://community.adobe.com/t5/video-lounge-discussions/are-there-any-and-what-are-the-advantages-of-premiere-over-davinci-resolve/m-p/13638299/highlight/true)
- **Fluidité de lecture.** Resolve s'appuie sur le GPU ; les éditeurs légers (LosslessCut, CapCut) servent de réponse à la lourdeur [connu].
- **Prix.** Frein n°1 à 35,4 % ; 50 % prévoient d'augmenter leur budget, 33 % le gardent ; paiement unique (Recut, TimeBolt, Resolve Studio) comme argument de vente. [VIDIO](https://www.vidio.ai/en-AU/blog/article/ai-video-editing-adoption-sentiment-early-2026-vidio-user-survey), [Adobe Express](https://www.adobe.com/express/learn/blog/ai-video-tools). Une étude MIDiA indique que tous les créateurs ne veulent pas payer leurs outils (titre seulement lu). [MIDiA](https://www.midiaresearch.com/blog/the-video-creator-economys-challenge-not-all-creators-want-to-pay-for-editing-tools)
- **Hors ligne et compte obligatoire.** Pas de chiffre trouvé ; signal qualitatif via la synthèse Reddit ci-dessus et via le positionnement des outils locaux. À confirmer par des entretiens.
- **Poids et démarrage.** Pas de donnée ; avantage du Tauri et du Rust à vérifier dans `bench/RESULTS.md`.

## 7. Trous de marché

Hypothèses à valider, déduites des sections précédentes.

1. **Silences + sous-titres animés + 9:16 + export dans UN outil local à prix fixe.** Aujourd'hui il faut combiner Gling ou Recut, Submagic et un éditeur, soit trois abonnements.
2. **Transparence des coûts de l'IA.** Les crédits sont la plainte nette ; un modèle sans crédit ou à coût annoncé avant l'action est différenciant.
3. **Contrôle visible.** Une liste de propositions annulables, où l'on voit ce que l'IA a coupé et pourquoi, plutôt qu'un rendu opaque.
4. **Français et créateurs francophones.** Les outils populaires sont anglophones, la détection de mots parasites ne couvre que cinq langues chez Descript (dont le français). Aucune étude de marché francophone trouvée ; AutoCut est français mais lié à Premiere.
5. **Local et hors ligne**, sans compte pour l'usage de base : peu d'outils IA de ce type, d'après les pages lues ; à vérifier.

## 8. Classement des fonctions pour la v1

Must-have, par ordre :
1. Import et lecture fluide, découpe, assemblage (58 %).
2. Suppression des silences et faux départs, avec relecture (promesse de tout un segment d'outils).
3. Sous-titres automatiques, puis animés (66 %).
4. Recadrage 9:16 centré sur le visage.
5. Export par plateforme (préréglages), fiable et rapide.
6. Nettoyage audio en un bouton.
7. Stabilité : sauvegarde automatique, annulation.

Bonus : montage par le texte, retrait des mots parasites avec choix, musique et ducking, transitions, réemploi automatique de clips.
Hors périmètre : étalonnage avancé, masques, vidéo générative, voix off IA, miniatures.

## 9. Sources

- [Adobe Express, créateurs et IA (déc. 2025, n=384)](https://www.adobe.com/express/learn/blog/ai-video-tools)
- [VIDIO, enquête janvier-février 2026 (n=245)](https://www.vidio.ai/en-AU/blog/article/ai-video-editing-adoption-sentiment-early-2026-vidio-user-survey)
- [Kapwing, futur de la vidéo et de l'IA (daté du 12 déc. 2023)](https://kapwing.com/resources/future-of-video-and-ai)
- [Movavi, 70 millions d'utilisateurs](https://www.movavi.com/news/us-video-creators-embrace-ai-tools-earlier-than-europeans-and-favor-horizontal-formats)
- [CapCut, tendances 2025](https://www.capcut.com/newsroom/revealing-the-creative-trends-on-capcut-in-2025)
- [MIDiA, créateurs et outils payants](https://www.midiaresearch.com/blog/the-video-creator-economys-challenge-not-all-creators-want-to-pay-for-editing-tools)
- [Digital Camera World, CGU CapCut](https://www.digitalcameraworld.com/tech/social-media/capcuts-new-terms-of-service-are-angering-the-internet-and-so-confusing-that-video-editors-are-asking-chatgpt-to-decipher-them)
- [TechRadar, CGU CapCut](https://www.techradar.com/pro/popular-video-editing-app-capcut-wants-to-use-any-content-you-produce-for-free-forever-heres-what-you-should-know)
- [async, CGU et prix CapCut (blog concurrent)](https://async.com/blog/capcut-terms-of-service/)
- [unstar, CapCut Pro](https://unstar.app/blog/capcut-everything-is-pro-now-cant-export-reviews-2026)
- [Trustpilot, Descript](https://www.trustpilot.com/review/descript.com?page=3)
- [Sonix, Descript 2026](https://sonix.ai/resources/descript-review-pricing/)
- [hackceleration, Descript](https://hackceleration.com/labs/review/descript)
- [Descript, aide mots parasites](https://help.descript.com/script-editing/filler-words)
- [Descript, blog mots parasites](https://www.descript.com/blog/article/how-to-remove-filler-words-but-know-which-to-keep)
- [Gling](https://gling.ai/save-time), [G2 Gling](https://www.g2.com/products/gling/reviews), [nemovideo](https://www.nemovideo.com/th/alternative/gling)
- [blitzcut, TimeBolt](https://blitzcutai.com/blog/timebolt-pricing-2026), [toolradar, Recut vs TimeBolt](https://toolradar.com/compare/recut-vs-timebolt), [AutoCut](https://www.autocut.com/en/blogs/timebolt-alternative/)
- [castmagic, Opus Clip](https://www.castmagic.io/blog/opus-clip-pricing), [eesel, Opus Clip](https://eesel.ai/blog/opusclip-pricing), [dev.to, Opus Clip](https://dev.to/futurestackreviews/opusclip-review-most-people-buy-the-wrong-plan-1lp5), [techpresso, Vizard](https://academy.techpresso.co/reviews/is-vizard-worth-it), [Submagic vs Opus](https://www.submagic.co/blog/opus-clip-vs-submagic)
- [Riverside, meilleurs éditeurs IA](https://riverside.com/blog/best-ai-video-editor)
- [Digital Production, quitter Premiere](https://digitalproduction.com/2025/09/01/goodbye-adobe-premiere/), [Fstoppers](https://fstoppers.com/review/goodbye-adobe-premiere-hello-da-vinci-resolve-466649), [Digital Production, passer à Resolve](https://digitalproduction.com/2026/03/18/getting-your-bearings-switching-from-premiere-pro-to-davinci-resolve/), [Adobe community, Resolve vs Premiere](https://community.adobe.com/t5/video-lounge-discussions/are-there-any-and-what-are-the-advantages-of-premiere-over-davinci-resolve/m-p/13638299/highlight/true), [fil Adobe sur Ripple](https://community.adobe.com/questions-729/how-do-i-revert-the-ripple-edit-tool-back-to-how-it-worked-before-the-recent-2026-updates-1550681)
- [CineD, Resolve 20](https://cined.com/davinci-resolve-20-released-with-handful-of-ai-assisted-features), [newsshooter, FCP 12](https://www.newsshooter.com/2026/01/28/final-cut-pro-12-0/)
- [Discury, synthèse Reddit (10 posts)](https://discury.io/report/best-ai-video-editors-2025-reddit)
- Reddit : lecture directe impossible depuis l'outil (accès refusé).
