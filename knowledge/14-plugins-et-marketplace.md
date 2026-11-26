# 14 · Plugins et marketplace (version 0.3)

Demande de l'utilisateur, 2026-11-23. Rien de ce fichier ne se code avant la clôture de la 0.2 (V8).
Recherche du 2026-11-23 : les licences marquées « à vérifier » doivent l'être sur le dépôt de chaque projet
avant d'embarquer quoi que ce soit.

## Ce que la marketplace propose

1. **Plugins de post-traitement** (premiers plugins maison, « à la Topaz ») : agrandissement, images
   intermédiaires (ralenti, 60 im./s), débruitage, restauration. Rendus en tâche de fond avec cache, jamais en
   lecture temps réel (seule l'interpolation approche le temps réel).
2. **Import de plugins existants** : effets audio VST3, CLAP, AU ; effets vidéo OpenFX ; shaders ISF ; LUT.
3. **Skills de Bob** : un skill = des instructions, des exemples et des préréglages (styles de sous-titres,
   courbes, préréglages d'animation, chaînes de commandes) qui apprennent à l'agent une façon de monter : montage
   de podcast, rythme TikTok, motion design de titres, étalonnage d'un style. Créés par les utilisateurs, partagés
   et vendus dans la marketplace. Un skill n'exécute pas de code : il passe par la Command API comme toute
   proposition de l'agent (`proposal.ts`, Appliquer / Annuler).
4. Ce qui était déjà prévu (`07`, points 8 et 9) : panneaux sans code, panneaux de plugins, composants, préréglages
   d'animation, layouts, thèmes.

## Post-traitement : technologies

Topaz Video AI ne publie pas ses architectures (Proteus, Iris, Nyx, Apollo, Chronos…). Briques ouvertes
équivalentes :

| Usage | Modèle | Licence |
|---|---|---|
| Agrandissement | Real-ESRGAN (et SRVGGNet, compact) | BSD-3 |
| Images intermédiaires | RIFE | MIT (licence des poids récents à vérifier) |
| Débruitage, déflou | NAFNet ; SCUNet | MIT ; Apache-2.0 (à vérifier) |
| Restauration | SwinIR | Apache-2.0 |
| Visages | GFPGAN (code Apache-2.0, poids à vérifier) | CodeFormer EXCLU (licence non commerciale) |
| Désentrelacement | déjà fait par FFmpeg (`estdif`) | |
| Stabilisation | algorithmique (flux optique maison) ; vidstab exclu (GPL) | |

Exécution : ONNX Runtime par le crate `ort` (CoreML sous macOS, DirectML sous Windows, CUDA si présent) ;
ncnn + Vulkan en alternative. Modèles téléchargés à la demande, pas dans l'installeur. Attention aux poids :
un code permissif peut livrer des poids entraînés sur des données à usage non commercial.

## Import de plugins existants

- **Audio** : VST3 est sous licence MIT depuis le SDK 3.8 (octobre 2025) ; CLAP (MIT, crate `clack`) ; AU sous
  macOS ; LV2 en dernier. Les effets natifs de FL Studio (Fruity…) ne sortent pas de FL Studio : seuls ceux vendus
  en VST3 ou AU se chargeront. Ne rien promettre de plus.
- **Vidéo** : OpenFX (BSD-3, Academy Software Foundation), l'API des effets de Resolve, Natron, Baselight. Les
  packs connus (Boris FX Sapphire et Continuum, Neat Video, FilmConvert) ont des versions OpenFX : c'est la voie
  pour « mes plugins d'After Effects ». Les plugins After Effects eux-mêmes (SDK Adobe) et les DCTL de Resolve
  sont écartés (API propriétaire à réimplémenter, licence).
- **Shaders** : ISF (GLSL + en-tête JSON) et GLSL style Shadertoy, traduits en WGSL par `naga` (licence de chaque
  shader à respecter) ; LUT `.cube` déjà gérées (V6), `.3dl` à ajouter.

## Isolation et sécurité

- Plugins natifs (VST3, CLAP, OpenFX) hors processus : un plantage ne ferme pas Bobine, le processus se relance.
  Désactivés par défaut, avec avertissement.
- Logique et commandes en WebAssembly (`extism` sur `wasmtime`) avec permissions déclarées à l'installation ;
  effets GPU de la marketplace en WGSL validé par `naga`, jamais en code natif.
- Manifeste signé, version de l'API de plugin, revue avant publication pour tout binaire natif.

## Ordre proposé pour la 0.3

Décision de l'utilisateur (2026-11-23) : trois plugins maison, **Scaline** (post-traitement ci-dessus), **Trackine**
(suivi 2D et 3D, stabilisation) et **Figine** (copier dans Figma, coller dans Bobine calque par calque), détaillés
dans `docs/0.3/suivi-et-motion.md`. VST3, CLAP et OpenFX sont repoussés après la 0.3. La marketplace reste en 0.3
pour trouver, installer et mettre à jour les plugins.

1. API de plugin et manifeste, skills de Bob (le moins risqué, réutilise l'agent et la Command API).
2. Marketplace : catalogue, installation, mises à jour.
3. Effets en shaders (ISF, WGSL) et LUT `.3dl`.
4. Scaline : Real-ESRGAN et RIFE par `ort`, rendus en tâche de fond.
5. Trackine et Figine, avec les compositions imbriquées et le motion design de la 0.3.

Après la 0.3 : VST3 et CLAP hors processus, OpenFX, vente de plugins de tiers (revue, paiement).
