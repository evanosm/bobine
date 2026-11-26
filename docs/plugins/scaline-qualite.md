# Scaline : qualité des images intermédiaires et de l'agrandissement

Recherche du 2026-11-26, demandée par l'utilisateur : un résultat naturel, sans artefacts, sur des clips de jeu
(mouvements rapides, HUD, doublons d'enregistrement), avec Topaz Video comme référence de qualité (sans jamais le
nommer dans l'app ni sur le site). Licences des modèles : `docs/0.3/scaline-licences.md`. Code : dépôt
`bobine-scaline` (`worker/src/retime.rs`, `worker/src/rife.rs`).

## Constat

La qualité de Topaz vient surtout du traitement autour du modèle : doublons remplacés, coupes respectées, instant
libre (Apollo pour les multiples, Chronos pour les rapports non entiers), reprise quand le calcul échoue. Les
modèles de recherche récents ne remplacent pas RIFE en local :

| Modèle                          | Intérêt                                    | Pourquoi pas maintenant                                    |
| ------------------------------- | ------------------------------------------ | ---------------------------------------------------------- |
| LDF-VFI (CVPR 2026), EDEN       | Diffusion, meilleurs sur grands mouvements | Bien trop lents en local, inventent du contenu (texte HUD) |
| MASS (ECCV 2026)                | Grands déplacements                        | Licence non vue, opérateur Mamba difficile en WGSL         |
| VFIMamba (Apache-2.0)           | Très bon en 2024                           | Opérateur Mamba difficile en WGSL                          |
| BiM-VFI (CVPR 2025)             | Vitesses irrégulières                      | Licence non trouvée                                        |
| AMT, GIMM-VFI                   | Bons                                       | Non commerciaux : exclus                                   |

Agrandissement : SeedVR2 3B (Apache-2.0, ICLR 2026) et FlashVSR (Apache-2.0, diffusion en une étape) sont le
niveau « Starlight », mais demandent 12 à 24 Go de VRAM et PyTorch, et inventent du texte : à garder pour le cloud.

## Plan

1. **Instant libre, doublons, coupes** : fait le 2026-11-26 (voir plus bas).
2. **Reprise sur les zones ratées** (cohérence du flux A→B et B→A, image source la plus proche au lieu d'un
   fondu), **masque du HUD** (zones immobiles recopiées depuis la source), **flux en demi-résolution** dès 1440p
   (`scale` 0,5 de RIFE, alignement à 256).
3. **Agrandissement ×2** (SPAN Apache-2.0 ou RealPLKSR ; licence des poids à vérifier une par une) et
   **stabilisation temporelle** par le flux de RIFE (image précédente déformée et mélangée là où le flux est fiable).
4. **Mode qualité** : RIFE 4.25 « heavy » et `ensemble` (deux fois plus lent, moins d'artefacts).

Plus tard : entraîner SPAN sur des captures de jeu dégradées comme les vraies (NVENC à faible débit, crénelage),
avec des images dont on a les droits.

## Étape 1 (2026-11-26, non publiée)

- RIFE reçoit l'instant `t` (0 à 1) au lieu de 0,5 : `Rife::between`.
- `interpolate` prend une cadence de sortie `fps` (fraction, temps du média) et `origin` ; chaque image de sortie
  est placée d'après les horodatages réels. Rapports non entiers (24 → 60) en une passe.
- Doublons : vignettes 8 × 8 de luminance ; doublon si 99 % des cases changent de 4 niveaux au plus et 0,5 en
  moyenne. Mesuré sur un vrai H.264 (crf 28, 30 im./s enregistré à 60) : doublons au 99e centile ≤ 1 niveau
  (quelques cases bruitées jusqu'à 13, d'où le centile plutôt que le maximum), mouvement réel ≥ 21. 88 doublons
  sur 90 recalculés ; les deux autres sont en fin de plan (rien après eux). Trois répétitions de suite au plus.
- Coupes : histogrammes de luminance (écart L1 ≥ 0,6) ET écart moyen ≥ 12 niveaux ; l'ancien plan reste jusqu'à
  la coupe. Vérifié sur une vraie coupe (mire → Mandelbrot).
- Plugin : réglage « vitesse divisée par » 2, 4 ou 8 ; nouvelle commande « Augmenter la cadence » (60 par défaut,
  NTSC suivi) qui remplace le réglage « garder la vitesse ». Lots recouverts de 8 images.
- Tests : 19 unitaires et 11 de bout en bout du programme natif (GPU du Mac), 17 vitest, Biome, typecheck,
  `bobine-plugin check`. Pas encore essayé dans Bobine, ni sur un vrai clip de jeu.

## Sources

- LDF-VFI : https://arxiv.org/abs/2601.14959 ; MASS : https://arxiv.org/abs/2606.27718 ; EDEN :
  https://arxiv.org/abs/2503.15831 ; BiM-VFI : https://arxiv.org/abs/2412.11365
- VFIMamba (poids Apache-2.0) : https://huggingface.co/MCG-NJU/VFIMamba_ckpts
- RIFE 4.26 (miroir non officiel) : https://huggingface.co/Bash2X/RIFE-Models ; 4.25 heavy conseillé :
  https://www.svp-team.com/forum/viewtopic.php?pid=83357
- NTIRE 2026 Efficient SR (SPAN en base) : https://arxiv.org/html/2604.03198v1
- FlashVSR : https://arxiv.org/pdf/2510.12747 ; SeedVR2 : https://huggingface.co/ByteDance-Seed/SeedVR2-3B
- Modèles Topaz : https://developer.topazlabs.com/video-models
