# 03. Moteur média : import, décodage, lecture

## Import

- Glisser-déposer sur le panneau Médias ou la timeline, ou bouton Importer.
- Formats du POC : MP4 et MOV (H.264, HEVC 8 et 10 bits, ProRes), WAV, MP3, AAC/M4A, PNG et JPG (images fixes, durée par défaut 5 s, réglable).
- `probe` : durée, cadence (rationnelle), résolution, rotation (vidéos iPhone), espace colorimétrique, pistes audio.
- Empreinte rapide (taille + hash des premiers et derniers Mo) pour retrouver le cache.
- Par asset, en arrière-plan : proxy si nécessaire, waveform, et transcription si l'utilisateur l'a demandée. Progression visible dans le panneau Médias.
- L'import ne bloque jamais l'UI : un asset est utilisable sur la timeline dès la fin du probe.

## Décodage

- Décodage matériel par défaut : VideoToolbox (macOS), D3D11VA ou NVDEC (Windows), VA-API (Linux).
- Repli logiciel automatique, signalé par un petit badge sur l'asset, pas par une erreur.
- Idéalement, les frames décodées restent sur le GPU jusqu'à wgpu (zero-copy). Pour le POC, une copie GPU → CPU → GPU est acceptée si les budgets de lecture tiennent. Mesurer son coût et le noter dans `bench/RESULTS.md`.
- Un décodeur par clip actif, réutilisés via un pool. Pré-ouverture des clips qui arrivent dans les 2 s de lecture.

## Proxys

- Réglage : Auto (défaut), Toujours, Jamais. En Auto, proxy généré pour toute source au-dessus de 1080p ou en HEVC 10 bits.
- Résolution du proxy : 720p par défaut, réglable.
- Codec intra-frame (MJPEG ou ProRes Proxy, encodeurs natifs FFmpeg compatibles LGPL) pour un seek instantané.
- Bouton proxy / original dans le viewer. L'export utilise toujours l'original.

## Cache de frames

- Cache LRU de textures, budget mémoire réglable (512 Mo par défaut).
- Lecture anticipée dans le sens de lecture, et des deux côtés de la tête de lecture à l'arrêt.

## Lecture et rendu

- L'horloge maître est l'audio. La vidéo se cale dessus, et les frames en retard sont sautées et comptées.
- Compositing wgpu : pistes vidéo empilées (la plus haute au-dessus), transform et opacité par clip, keyframes interpolés selon leur easing.
- Le compositing se fait en espace linéaire, alpha prémultiplié, dans des textures `Rgba16Float`, avec des matrices 4×4 (préparation du motion design et de la 3D, voir `10`). Repli `Rgba8` pour la preview seulement si le budget 4K60 ne tient pas.
- Résolution de preview : Auto (défaut, selon la taille du viewer et la charge), Pleine, 1/2, 1/4.
- Scrubbing : afficher immédiatement la frame disponible la plus proche, puis la frame exacte.
- Contrôles : espace, J/K/L, flèches gauche/droite (frame par frame), Shift + flèches (10 frames), Début/Fin.

## Audio

- Décodage et resampling vers la fréquence de la séquence (48 kHz par défaut).
- Mixage : volume par clip en dB (keyframable), mute et solo par piste. Pan hors POC.
- Waveforms précalculées (pics min/max par bloc) et stockées dans le cache.
- Mesure de loudness (LUFS intégré et true peak, norme EBU R128, crate `ebur128`) par asset et à l'export.

## Cas difficiles à gérer dès le POC

- **Cadence variable (VFR)** : les smartphones enregistrent souvent à cadence variable. Le moteur se base sur les timestamps de chaque frame, jamais sur « numéro de frame × durée ». Pour l'affichage et le montage, la source est vue à cadence constante (la cadence nominale détectée au probe), chaque frame demandée étant la plus proche dans le temps. Les proxys sont générés à cadence constante. Badge « VFR » sur l'asset.
- **Rotation** : appliquer la matrice de rotation des métadonnées (vidéos iPhone tournées à la verticale) au décodage, pas dans le transform du clip.
- **HDR (HLG, PQ)** : les vidéos iPhone sont souvent en HDR HLG 10 bits. Le POC travaille en SDR Rec.709 : conversion HDR → SDR avec un tone mapping simple au décodage, badge « HDR converti » sur l'asset. Gestion HDR complète hors POC.
- **Plusieurs pistes audio** dans une source : toutes importées, une piste audio de clip par piste source, liées entre elles.
- **Audio seul ou vidéo sans audio** : pas de clip lié créé pour la partie manquante.

## Médias de test

À rassembler dans `bench/media/` (hors git) :

- 4K 30 fps H.264, 2 min
- Vidéo iPhone 4K HEVC 10 bits HDR, tournée à la verticale (teste rotation, HDR et VFR)
- Vidéo Android à cadence variable
- 1080p 60 fps H.264
- Interview face caméra de 5 min, avec silences et hésitations (sert aussi en 06)
- Clip de synchro (clap visible et audible) pour vérifier la synchro A/V
- Un MP3 de musique
- Un PNG avec transparence
- Un fichier volontairement corrompu

## Critères d'acceptation

- Les budgets de `01-architecture.md` tiennent sur les machines de référence.
- Timeline de 3 pistes vidéo 4K + 2 pistes audio lue sans frame perdue avec les proxys.
- Décalage A/V inférieur à 1 frame sur le clip de synchro, au début et après 5 min de lecture.
- Aucun crash sur les médias de test. Le fichier corrompu produit une erreur lisible.
