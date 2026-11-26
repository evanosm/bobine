# Scaline : modèles ouverts, licences et exécution locale

Recherche du 2026-11-24. Pas une décision : à valider par l'utilisateur, puis à faire relire par un juriste avant la
vente. Contexte : `knowledge/14-plugins-et-marketplace.md` (« Post-traitement : technologies ») et
`docs/0.3/suivi-et-motion.md` §7.

## Ce qui est vérifié, ce qui ne l'est pas

- **Vérifié à la source** : le fichier `LICENSE` de chaque dépôt officiel a été lu le 2026-11-24 (liens en bas).
- **Vérifié partiellement** : la licence des poids. Quand le dépôt dit « les poids sont sous la même licence »
  (RIFE), c'est noté. Sinon, les poids sont réputés suivre le dépôt, ce qui n'est PAS une garantie.
- **Non vérifié** : la licence des jeux de données d'entraînement n'est jamais écrite dans les dépôts. Je signale
  ceux dont je connais les conditions. Le texte exact de la licence de chaque jeu reste à relire.
- **Mémoire, pas source** : tailles et vitesses des modèles sont des ordres de grandeur, à mesurer. Le fichier
  `LICENSE` de ONNX Runtime n'a pas pu être ouvert depuis cet environnement (page GitHub en 404) ; la licence MIT est
  confirmée par les métadonnées du paquet PyPI `onnxruntime` 1.32.0 (« MIT License »).

## Le problème des jeux de données (ce qui contamine vraiment)

Un code MIT ou Apache peut livrer des poids entraînés sur des images « recherche seulement ». Aucun texte de licence
ne tranche clairement si cela touche le modèle. Le risque est réel mais non jugé. Faits relevés :

- **DIV2K** : la page officielle dit « académique seulement ». **Flickr2K** : aucune licence propre, droits des
  auteurs des photos. Real-ESRGAN, SwinIR, SPAN, BSRGAN, SCUNet et HAT s'entraînent sur DF2K (DIV2K + Flickr2K) ou
  des mélanges proches. Presque tout l'agrandissement d'image ouvert est donc dans la même zone grise.
- **Vimeo-90K** (RIFE, IFRNet, FILM, EMA-VFI, VFIMamba) : le site officiel (toflow.csail.mit.edu) n'affiche AUCUNE
  licence. Même zone grise pour toute l'interpolation.
- **FFHQ** (GFPGAN, RestoreFormer, une partie de SCUNet) : jeu publié par NVIDIA en CC BY-NC-SA pour sa compilation
  (connu, à relire à la source). C'est le risque le plus net pour les modèles de visages.
- **Pratique du secteur** : de nombreux produits commerciaux embarquent Real-ESRGAN ou RIFE. Cela ne vaut pas
  autorisation. Décision à prendre en connaissance de cause, avec un avis juridique.
- **Parade solide, coûteuse** : entraîner nos propres poids (architecture permissive, données sous licence claire :
  vidéos libres, banques sous licence, nos propres rushs avec accord). À garder pour après la 0.3 si le juriste le
  demande.

## Agrandissement (upscale x2 / x4)

| Modèle | Licence du code | Poids | Usage commercial | Obligations | Taille (ordre de grandeur) | Vitesse | Qualité | Formats | Exécution depuis Rust |
|---|---|---|---|---|---|---|---|---|---|
| **Real-ESRGAN** (x4plus, x4plus_anime_6B) | BSD-3-Clause | Même dépôt, pas de licence séparée. Données DF2K + OST | Oui côté licence ; données grises | Copie de la licence et de l'avis de copyright, pas de nom des auteurs pour la promotion | x4plus ~65 Mo | Lent en vidéo (images lourdes) | Très bonne sur photo | PyTorch ; ncnn (dépôt MIT) ; ONNX par export | ONNX par `ort` : facile (convolutions seules) |
| **Real-ESRGAN general-x4v3 / animevideov3** (SRVGGNetCompact) | BSD-3-Clause | Idem | Oui côté licence ; données grises | Idem | 2 à 5 Mo | Rapide, adapté à la vidéo | Bonne, un peu moins détaillée | PyTorch ; ncnn ; ONNX | Très facile, meilleur candidat |
| **SPAN** (gagnant NTIRE ESR 2024, SPAN-F 2025) | Apache-2.0 | Dépôt : points de contrôle sur Google Drive, pas de licence séparée | Oui côté licence ; données grises | Copie de la licence, avis NOTICE, mention des changements | Très petit (< 5 Mo) | Très rapide | Bonne pour sa taille | PyTorch ; ONNX par export, souvent via chaiNNer | Très facile (convolutions et attention simple) |
| **Real-CUGAN** (anime) | MIT (`bilibili/ailab`, dossier Real-CUGAN) | Dans le dépôt (`weights_v3`), même licence MIT | Oui côté licence ; données : « un million d'images d'anime », origine non précisée | Copie de la licence | ~ 5 à 20 Mo | Rapide | Excellente sur anime, hors anime moyenne | PyTorch ; ncnn (MIT) ; ONNX | Facile |
| **SwinIR** (Real-world) | Apache-2.0 | Publiés en release du dépôt ; données DF2K | Oui côté licence ; données grises | Copie de la licence, NOTICE | ~ 60 Mo | Lent (transformeur) | Bonne, dépassée par HAT | PyTorch | Moyenne : attention à fenêtres, export ONNX capricieux |
| **HAT** | Apache-2.0 | Points de contrôle « ImageNet-pretrain » : ImageNet est un jeu de recherche | Code oui ; **poids préentraînés sur ImageNet : risque** | Idem Apache | ~ 160 Mo | Très lent | Haut de gamme image | PyTorch | Difficile et lent : à éviter en vidéo |
| **DAT** | Apache-2.0 | Données DF2K | Oui côté licence ; données grises | Idem | ~ 60 à 150 Mo | Lent | Haute | PyTorch | Difficile |
| **SeedVR2** (3B, 7B ; ByteDance, 2025) | Apache-2.0 | Apache-2.0 sur Hugging Face | Oui côté licence ; données d'entraînement non détaillées | Idem | Plusieurs Go | Très lent, beaucoup de VRAM | Très haute, restauration générative | PyTorch | Non réaliste en local pour le grand public |
| **FlashVSR** (diffusion en une étape, 2025-2026) | Apache-2.0 | Apache-2.0 sur Hugging Face | Oui côté licence ; données (VSR-120K à venir) | Idem | Plusieurs Go | Lent mais conçu pour le temps réel sur grosse carte | Très haute | PyTorch | Non réaliste en local (carte NVIDIA haut de gamme) |
| **BasicVSR++** | Apache-2.0 (MMEditing) | Poids OpenMMLab, entraînés sur REDS et Vimeo-90K | Oui côté licence ; données grises | Idem | ~ 30 Mo | Moyen (récurrent, mémoire) | Très bonne, cohérente d'une image à l'autre | PyTorch (MMEditing) | Difficile : opérateur de déformation `DCN`, récurrence |
| **RealBasicVSR** | Apache-2.0 | Poids du dépôt, entraînés sur REDS et données maison | Oui côté licence ; données grises | Idem | ~ 25 Mo | Lent | Bonne sur vidéo dégradée | PyTorch | Difficile (même cause) |
| NTU S-Lab : ResShift, Upscale-A-Video, GIMM-VFI | S-Lab 1.0 ou « autre » : **non commercial** | Idem | **Non** | | | | | | À exclure |

### Agrandissement : choix

- **Recommandé (sûr et réaliste)** : Real-ESRGAN `general-x4v3` et `animevideov3` (BSD-3) pour la vidéo, Real-ESRGAN
  `x4plus` pour la photo. Ajouter SPAN (Apache-2.0) comme mode « rapide ». Real-CUGAN (MIT) pour l'anime.
- **À éviter** : HAT et tout poids « ImageNet-pretrain » (ImageNet = recherche seulement), et tout modèle du
  laboratoire S-Lab (ResShift, Upscale-A-Video) : licence non commerciale.
- **Plus tard, pas en 0.3** : SeedVR2 et FlashVSR (Apache-2.0, très hautes qualités) quand le matériel et la taille
  des modèles le permettront ; ils demandent plusieurs Go de VRAM et un moteur PyTorch.

## Interpolation d'images (ralenti, 60 i/s)

| Modèle | Licence du code | Poids | Usage commercial | Obligations | Taille | Vitesse | Qualité | Formats | Exécution depuis Rust |
|---|---|---|---|---|---|---|---|---|---|
| **RIFE** (Practical-RIFE v4.x, 4.25 conseillé) | MIT | Le README dit : « le contenu de ces liens est sous la même licence MIT » | Oui côté licence ; données Vimeo-90K et autres, grises | Copie de la licence MIT | ~ 10 à 25 Mo (variantes lite plus petites) | Très rapide, temps réel en 1080p sur GPU moyen | Très bonne, le standard | PyTorch ; ncnn (`rife-ncnn-vulkan`, MIT) ; ONNX (conversions communautaires MIT, pas officielles) | Facile à moyen : `grid_sample` et warp, export ONNX à faire nous-mêmes ou à reprendre de `rife-ncnn-vulkan` |
| **IFRNet** | MIT | Dépôt, entraîné sur Vimeo-90K | Oui côté licence ; données grises | Copie MIT | ~ 5 à 20 Mo | Rapide | Bonne, un cran sous RIFE | PyTorch | Moyen |
| **FILM** (Google) | Apache-2.0 | Points de contrôle du dépôt, entraînés sur Vimeo-90K | Oui côté licence ; données grises | Copie de la licence | ~ 150 Mo | Lent | Excellente sur grands mouvements | TensorFlow SavedModel | Moyen à difficile : conversion TF vers ONNX |
| **EMA-VFI** | Apache-2.0 | Dépôt | Oui côté licence ; données grises | Idem | ~ 60 Mo | Moyen | Bonne | PyTorch | Moyen |
| **VFIMamba** | Apache-2.0 | Dépôt | Oui côté licence ; données grises | Idem | ~ 60 Mo | Moyen | Très bonne (2024) | PyTorch (Mamba) | Difficile : opérateur Mamba |
| **GMFSS Fortuna** (anime) | MIT (fork `98mxr/GMFSS_Fortuna`) | Dépôt ; mélange de GMFlow et GMFSS, entraîné sur des données d'anime | Oui côté licence ; données d'anime d'origine inconnue | Copie MIT | ~ 100 Mo | Lent | Très bonne sur anime | PyTorch | Difficile (GMFlow, softsplat) |
| **DAIN** | MIT (fichier `LICENSE`) | Dépôt | Code oui | | ~ 100 Mo | Très lent, dépassé | Dépassée | PyTorch avec compilation CUDA | **À éviter** : opérateurs CUDA sur mesure, obsolète |
| **AMT** | **CC BY-NC 4.0 (non commercial)**, contact `cmm[AT]nankai.edu.cn` pour une licence commerciale | Idem | **Non**, sauf accord écrit | | | | | | **Exclu** |
| **GIMM-VFI** | Licence « autre » (S-Lab, non commerciale) | Idem | **Non** | | | | | | **Exclu** |

### Interpolation : choix

- **Recommandé** : **RIFE (MIT)**, version 4.25 ou 4.26 (septembre 2024), car c'est le modèle le plus rapide à
  qualité égale et sa licence couvre les poids par écrit. Anime : même modèle (RIFE suffit en première version).
- **Repli** : IFRNet (MIT) si un problème apparaît sur les poids de RIFE.
- **À éviter** : AMT et GIMM-VFI (non commercial) ; DAIN (obsolète, CUDA sur mesure).
- Piège : « Practical-RIFE » est un dépôt personnel qui évolue ; les versions des poids ne sont pas stables
  (liens Google Drive et Baidu). Il faut **figer une version précise**, en garder une copie, et conserver la licence.

## Débruitage

| Modèle | Licence du code | Poids / données | Usage commercial | Taille | Vitesse | Qualité | Formats | Exécution depuis Rust |
|---|---|---|---|---|---|---|---|---|
| **NAFNet** | MIT (le détecteur GitHub dit « inconnu », le fichier est MIT) | Poids SIDD, GoPro, REDS : jeux de recherche, conditions à relire | Code oui ; données grises | 17 à 116 Mo selon la largeur | Rapide | Très bonne, image par image | PyTorch ; ONNX facile (convolutions, pas d'attention complexe) | Très facile |
| **Restormer** | MIT | Même famille de données (SIDD, DND) | Code oui ; données grises | ~ 100 Mo | Lent | Très bonne | PyTorch | Moyen |
| **SCUNet** | Apache-2.0 | Entraîné sur données **synthétiques** (jeux DIV2K, Flickr2K, WED, une partie de FFHQ) : pas de SIDD ni DND | Code oui ; DIV2K et FFHQ posent la même question | ~ 60 Mo | Moyen | Bonne, très robuste au bruit réel | PyTorch | Moyen |
| **FastDVDnet** | MIT (fichier du dépôt) | Entraîné sur DAVIS ; conditions du jeu à relire | Code oui ; données grises | Petit (< 10 Mo) | Rapide | Correcte, temporel (5 images) | PyTorch | Facile |

### Débruitage : choix

- **Recommandé** : **NAFNet (MIT)** en image par image pour la v1, plus FastDVDnet (MIT) pour la cohérence
  temporelle si le scintillement gêne. SCUNet (Apache-2.0) en alternative pour les bruits « réels » inconnus.
- **À éviter** : rien d'exclu par la licence du code. Vérifier les conditions de SIDD/GoPro/REDS avant de choisir
  la variante de poids NAFNet ; sinon préférer SCUNet (données synthétiques, donc sans SIDD).

## Restauration (visages, compression)

| Modèle | Licence du code | Poids / données | Usage commercial | Taille | Formats | Exécution depuis Rust |
|---|---|---|---|---|---|---|
| **GFPGAN** | Apache-2.0 (« released under Apache License Version 2.0 ») | Poids v1.3 / v1.4 (release du dépôt), entraînés sur **FFHQ** (NC pour sa compilation) ; GFPGAN s'appuie aussi sur `facexlib` (MIT) | Code oui ; **poids : risque FFHQ** | ~ 340 Mo | PyTorch ; ONNX par export | Moyen (détecteur de visages en plus) |
| **RestoreFormer** | Apache-2.0 | Entraîné sur **FFHQ** (dit dans le README) | Code oui ; poids : même risque | ~ 300 Mo | PyTorch | Moyen |
| **CodeFormer** | **S-Lab License 1.0 : « redistribution and use for non-commercial purpose »** | Même licence | **NON** | ~ 360 Mo | PyTorch | **Exclu** |
| **SwinIR** (artefacts JPEG) | Apache-2.0 | Poids JPEG du dépôt, DF2K | Code oui ; données grises | ~ 60 Mo | PyTorch | Moyen |
| **BSRGAN** | Apache-2.0 | DF2K, WED, FFHQ... | Code oui ; données grises | ~ 65 Mo | PyTorch | Facile |

### Restauration : choix

- **Compression / artefacts** : Real-ESRGAN `general-x4v3` (appliqué en x1 ou x2) traite déjà la compression
  vidéo ; SwinIR JPEG en secours. C'est la partie la plus sûre.
- **Visages** : **GFPGAN (Apache-2.0)**, mais en **option, désactivée par défaut**, avec un avis juridique sur FFHQ
  AVANT de le livrer. Pour la v1, ne pas le promettre.
- **À éviter** : **CodeFormer** (licence S-Lab, non commerciale, même pour les poids). Le contacter pour une licence
  commerciale est possible mais non prévu.

## Pile d'exécution recommandée

1. **`ort` (ONNX Runtime) en première intention.** Tous les modèles retenus sont des réseaux de convolutions
   exportables en ONNX (Real-ESRGAN compact, SPAN, Real-CUGAN, RIFE, NAFNet, FastDVDnet).
   - Licence : ONNX Runtime est MIT ; `ort` est MIT OU Apache-2.0 (fichiers `LICENSE-MIT` et `LICENSE-APACHE` lus).
     Avis de licence à embarquer dans l'app.
   - Maturité : `ort` est en **2.0.0-rc.15** (octobre 2026), toujours pas de 2.0 stable. Fixer la version exacte.
   - Taille (paquets PyPI 1.32.0, ordre de grandeur de la bibliothèque seule) : ~ 15 Mo Windows, ~ 21 Mo macOS
     (arm64), ~ 26 Mo Linux, sans GPU spécifique. La version CUDA fait 150 à 240 Mo et demande les bibliothèques
     NVIDIA : à ne PAS embarquer, la proposer en téléchargement avec le plugin.
   - Accélération : **CoreML** sous macOS (ANE et GPU, mais certains opérateurs retombent en CPU : mesurer) ;
     **DirectML** sous Windows : fonctionne sur toute carte DX12, mais Microsoft l'a mis en maintenance au profit de
     Windows ML (fournisseurs par carte, Windows 11 24H2 et plus). Prévoir DirectML d'abord, Windows ML plus tard ;
     **CUDA** si une carte NVIDIA et les bibliothèques sont présentes (optionnel). Repli CPU toujours disponible.
   - Les modèles sont **téléchargés à l'installation du plugin**, pas dans l'installeur (déjà décidé).
2. **ncnn + Vulkan** en alternative pour Linux et pour les cartes sans bon support ONNX. Licence BSD-3 (Tencent) ;
   `rife-ncnn-vulkan`, `realcugan-ncnn-vulkan` et `Real-ESRGAN-ncnn-vulkan` sont MIT. Il n'existe pas de liaison Rust
   mûre (le crate `ncnn-rs` est en 0.1.1) : il faudrait un binaire séparé lancé en processus, ce qui reste licite
   mais ajoute un exécutable à signer.
3. **`candle` / `burn` / `tract`** : possibles pour de petits modèles (SPAN, SRVGGNetCompact) mais moins de
   couverture d'opérateurs et pas de CoreML. Pas pour la v1. `candle-onnx` est en 0.11 : trop jeune pour RIFE
   (`grid_sample`).
4. **Shader wgpu maison** : seulement pour le modèle compact (deux à quatre couches de convolutions + pixel shuffle).
   Utile plus tard pour un aperçu en direct sans ONNX ; ne pas commencer par là.

Architecture : un plugin Scaline qui lit les images via le même chemin que l'export, traite par tuiles (cadre découpé
avec recouvrement) pour borner la mémoire, et rend en tâche de fond (déjà prévu, `render_cache`). La licence FFmpeg
LGPL n'est pas touchée : on ne lie rien de plus à FFmpeg.

## Obligations à respecter en tout cas

- Embarquer le **texte de chaque licence** (BSD-3 et Apache-2.0 l'exigent pour la redistribution de poids et de code)
  et le fichier `NOTICE` d'Apache quand il existe, dans un écran « Licences » du plugin et dans le dossier du modèle
  téléchargé. Les poids sont redistribués par NOTRE serveur : cela compte comme une redistribution.
- BSD-3 (Real-ESRGAN) : ne pas utiliser le nom des auteurs pour promouvoir Bobine.
- Apache-2.0 : indiquer les changements si on convertit le modèle (export ONNX, quantification), et garder la clause
  de brevets en tête (elle protège l'utilisateur, pas de clause de non-concurrence).
- Aucune des licences retenues n'impose de clause de non-concurrence. Les licences S-Lab et CC BY-NC l'excluent par
  l'usage commercial lui-même.
- Garder un registre : modèle, version, URL, empreinte SHA-256, licence, date de lecture. Vérifier la licence au
  moment d'ajouter chaque modèle (ils changent parfois : un dépôt peut passer sous licence non commerciale).

## Risques

1. **Données d'entraînement** : DIV2K, Flickr2K, Vimeo-90K, FFHQ, SIDD ne portent pas de licence commerciale claire.
   Risque faible en pratique (pas de contentieux connu, usage répandu), mais non nul. Avis juridique avant la vente.
2. **Dépôts personnels** (Practical-RIFE, SPAN, Real-ESRGAN dernier commit en août 2024) : liens de poids sur
   Google Drive, pas de versions figées. Faire une copie des poids sur notre stockage, avec leur licence.
3. **ONNX Runtime et pilotes** : CoreML et DirectML refusent certains opérateurs et retombent en CPU. Prévoir une
   mesure sur Mac, sur Windows (AMD, Intel, NVIDIA) avant de promettre une vitesse.
4. **`ort` en candidat de version** : changements d'API possibles entre deux rc.
5. **Poids de visages** : GFPGAN dépend de FFHQ ; ne pas l'activer par défaut.
6. **Marques** : ne jamais écrire « comme Topaz » ni nommer Topaz dans l'app ou le site.

## À confirmer

- Avis juridique sur l'usage commercial de poids entraînés sur DIV2K, Flickr2K, Vimeo-90K, FFHQ. Relire les
  textes exacts de ces jeux.
- Poser la question aux auteurs de Practical-RIFE et de Real-ESRGAN (dépôt GitHub, issue ou courriel) : « poids
  utilisables dans un produit commercial ? ». Une réponse écrite vaut mieux que le fichier `LICENSE`.
- Écrire à `cmm[AT]nankai.edu.cn` seulement si AMT devient indispensable (non prévu).
- Conditions de SIDD, GoPro, REDS et DAVIS (NAFNet, FastDVDnet).
- Lire le `LICENSE` de ONNX Runtime sur GitHub depuis un poste normal (non ouvert ici) et les licences tierces
  embarquées dans ses binaires.
- Mesurer sur nos 3 systèmes : vitesse, mémoire et opérateurs refusés (RIFE 4.25 et Real-ESRGAN compact en ONNX).
- Vérifier la redistribution de DirectML (bibliothèque Microsoft) dans notre installeur.
- Surveiller 2026 : FlashVSR, FlashVSR+ (octobre 2026), SeedVR2 et NanoVSR (ECCV 2026, licence non vue) pour une
  version « haute qualité » après la 0.3.

## Sources

- Real-ESRGAN (BSD-3) : https://github.com/xinntao/Real-ESRGAN/blob/master/LICENSE ; ncnn : https://github.com/xinntao/Real-ESRGAN-ncnn-vulkan/blob/master/LICENSE
- SwinIR (Apache-2.0) : https://github.com/JingyunLiang/SwinIR/blob/master/LICENSE
- HAT (Apache-2.0) : https://github.com/XPixelGroup/HAT/blob/master/LICENSE
- SPAN (Apache-2.0) : https://github.com/hongyuanyu/SPAN/blob/master/LICENSE.txt
- DAT (Apache-2.0, API GitHub) : https://github.com/zhengchen1999/DAT
- Real-CUGAN (MIT) : https://github.com/bilibili/ailab/blob/main/Real-CUGAN/LICENSE ; ncnn : https://github.com/nihui/realcugan-ncnn-vulkan/blob/master/LICENSE
- BasicVSR++ (Apache-2.0) : https://github.com/ckkelvinchan/BasicVSR_PlusPlus/blob/master/LICENSE
- RealBasicVSR (Apache-2.0) : https://github.com/ckkelvinchan/RealBasicVSR/blob/master/LICENSE
- Practical-RIFE (MIT, poids « même licence ») : https://github.com/hzwer/Practical-RIFE/blob/main/LICENSE ; https://github.com/hzwer/Practical-RIFE#trained-model ; ECCV2022-RIFE : https://github.com/hzwer/ECCV2022-RIFE/blob/master/LICENSE ; rife-ncnn-vulkan : https://github.com/nihui/rife-ncnn-vulkan/blob/master/LICENSE
- FILM (Apache-2.0) : https://github.com/google-research/frame-interpolation/blob/main/LICENSE
- IFRNet (MIT) : https://github.com/ltkong218/IFRNet/blob/master/LICENSE
- AMT (CC BY-NC 4.0, README section License) : https://github.com/MCG-NKU/AMT/blob/main/LICENSE et README
- GMFSS Fortuna (MIT) : https://github.com/98mxr/GMFSS_Fortuna
- DAIN (MIT) : https://github.com/baowenbo/DAIN/blob/master/LICENSE
- EMA-VFI, VFIMamba (Apache-2.0) : https://github.com/MCG-NJU/EMA-VFI ; https://github.com/MCG-NJU/VFIMamba
- NAFNet (MIT) : https://github.com/megvii-research/NAFNet/blob/main/LICENSE
- Restormer (MIT) : https://github.com/swz30/Restormer/blob/main/LICENSE.md
- SCUNet (Apache-2.0) : https://github.com/cszn/SCUNet/blob/master/LICENSE
- FastDVDnet (MIT) : https://github.com/m-tassano/fastdvdnet/blob/master/LICENSE
- GFPGAN (Apache-2.0) : https://github.com/TencentARC/GFPGAN/blob/master/LICENSE (README : « Apache License Version 2.0 »)
- RestoreFormer (Apache-2.0) : https://github.com/wzhouxiff/RestoreFormer/blob/main/LICENSE
- CodeFormer (S-Lab 1.0, non commercial) : https://github.com/sczhou/CodeFormer/blob/master/LICENSE ; ResShift (même licence) : https://github.com/zsyOAOA/ResShift/blob/master/LICENSE
- SeedVR / SeedVR2 (Apache-2.0) : https://github.com/ByteDance-Seed/SeedVR ; https://huggingface.co/ByteDance-Seed/SeedVR2-3B
- FlashVSR (Apache-2.0) : https://github.com/OpenImagingLab/FlashVSR ; https://huggingface.co/JunhaoZhuang/FlashVSR
- `ort` (MIT ou Apache-2.0) : https://github.com/pykeio/ort/blob/main/LICENSE-MIT et `LICENSE-APACHE` ; crates.io : https://crates.io/crates/ort
- ONNX Runtime (MIT, métadonnées PyPI) : https://pypi.org/project/onnxruntime/ ; DirectML en maintenance : https://onnxruntime.ai/docs/execution-providers/DirectML-ExecutionProvider.html
- ncnn (BSD-3) : https://github.com/Tencent/ncnn/blob/master/LICENSE.txt
- DIV2K (académique seulement) : https://data.vision.ee.ethz.ch/cvl/DIV2K/ ; Vimeo-90K (aucune licence affichée) : http://toflow.csail.mit.edu/
- Licences des modèles de la base OpenModelDB (CC BY, CC BY-NC...) : https://openmodeldb.info/docs/licenses
