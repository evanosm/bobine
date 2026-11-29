# editor-render

**Rôle** : tout ce qui dessine sur le GPU via `wgpu` (Metal, DX12, Vulkan). Le compositing des calques de la séquence dans le viewer (M2) ; au M4, le rendu pleine résolution pour l'export. Brief : [knowledge/01-architecture.md](../../knowledge/01-architecture.md) (question ouverte n°1) et [03-moteur-media.md](../../knowledge/03-moteur-media.md).

**Entrées** : une fenêtre native (pour créer la surface), le rectangle du viewer, des frames décodées.
**Sorties** : des pixels à l'écran (surface wgpu), des images RGBA relues pour la webview (viewer sous Linux, 0.5-G) ou pour l'encodeur (export).

**Ne doit pas** :
- décoder des fichiers (c'est `editor-media`) ni modifier le projet ;
- faire passer la vidéo par la webview (pas de `<video>`), sauf l'image COMPOSÉE du viewer sous Linux (`Viewer::for_webview`, 0.5-G) ;
- contenir de l'`unsafe` hors d'un module d'interop GPU dédié et commenté.

## État (V6)

| Élément | Statut |
| --- | --- |
| Surface wgpu sous la webview transparente (option A), DX12 forcé sous Windows | fait, à valider sur macOS et Linux |
| Compositing multi-calques en **lumière linéaire** dans une texture `Rgba16Float`, alpha prémultiplié, matrices 4×4, puis passe finale vers l'écran (knowledge/10) | fait |
| Placement (`layout.rs`) : source ajustée au cadre, puis position, échelle, rotation | fait, testé |
| YUV → RGB : matrices 601/709/2020, plage limitée/complète, NV12 et P010 (textures 16 bits) | fait |
| Rotation d'affichage des vidéos de téléphone | fait |
| HDR (PQ, HLG) → SDR Rec.709 : tone mapping Reinhard étendu, gamut 2020 → 709 | fait (vérifié sur un fichier synthétique) |
| Images RGBA (PNG transparents) | fait |
| Qualité de lecture : texture de composition = cadre affiché (plafonné à la séquence) × 1, 1/2 ou 1/4 par côté (`compose_size`, `Viewer::set_render_scale`, testé) ; `Viewer::last_timing` (attente de la surface, encodage) | fait (M3, revu en 0.3) |
| Compositing partagé (`Compositor`) ; export hors écran (`OffscreenRenderer`, son propre device, relecture RGBA 8 ou 16 bits ; la cible 16 bits demande `TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES`, testé dans `tests/offscreen_16bit.rs`) ; mise à l'échelle Remplir / Ajuster / Étirer (`output_frame_scale`, testé) | fait (M4) |
| Rendu pleine résolution pour l'export | M4 |
| Calques en pixels de séquence (`LayerDraw.pixel_size`, `layer_matrix_pixels`) et images RGBA prémultipliées (`upload_rgba_premultiplied`) : texte et formes de `editor-graphics` | V3 |

| Recadrage et coins arrondis (distance signée dans le shader, anticrénelée), teinte vers une couleur (fondus au noir et au blanc) : `LayerDraw.look` (`LayerLook`) | V4 |

| Flou gaussien de la transition Flou (`blur.rs`, `blur.wgsl`, `blur_place.wgsl`) : `LayerDraw.blur` (rayon en pixels de séquence). Un calque flouté est aplati dans une texture `Rgba16Float` (marge transparente pour les calques graphiques), passe dans deux passes 1D en ping-pong, puis est placé dans la composition. `blur` à 0 = dessin direct, sans coût. Pipelines et textures créés au premier usage (`tests/blur_render.rs`) | V6 |
| Effets d'image d'un clip (0.5, lot E2, `effects.rs`, `effects.wgsl`) : `LayerDraw.effects` (`EffectDraw` : flou gaussien, flou de mouvement, couleur et looks, vignette, flash, coins en perspective 0.6.4 : homographie inverse par pixel `fs_corner_pin`, marge même pour un média, quadrilatère non convexe = rien dessiné), passes enchaînées dans l'ordre de la pile sur le chemin du flou (`blur.rs` : aplatir, passes en ping-pong, placer). Pipelines « par pixel » créés au premier usage ; un calque sans effet est dessiné directement. Tests `tests/effects_render.rs` (ordre de la pile, vignette, flash, couleur neutre, flou) ; banc `examples/effects_bench.rs` | 0.5 |
| Mélange d'images du ralenti (0.6.5) : `LayerDraw.blend` = poids de l'image suivante, envoyée sous `next_layer_key(clé)` ; `fs_yuv` mêle les deux images YUV (zéro-copie compris) en lumière linéaire avant recadrage, masque, effets et opacité. Image absente ou de taille différente : image seule. Tests `tests/frame_blend_render.rs` ; banc `video_path_bench --blend` | 0.6.5 |
| Zéro-copie macOS (0.3, `macos_surface.rs`, seul module `unsafe` de la crate) : `upload_pixel_buffer` fait d'un `CVPixelBuffer` VideoToolbox (4:2:0 ou 4:2:2 biplanaire : le shader échantillonne le plan UV en coordonnées normalisées, sa hauteur n'importe pas) deux textures wgpu (Y en R8/R16, UV en RG8/RG16) par un `CVMetalTextureCache` créé sur le `MTLDevice` de wgpu (`as_hal`) puis `create_texture_from_hal`. Le drop guard de chaque texture retient la `CVMetalTexture` et le tampon : wgpu ne la détruit qu'après les soumissions qui la lisent. Même shader qu'`upload_yuv`, pixels identiques à l'octet en 4:2:0 ; en 4:2:2 (proxys ProRes) écart moyen 0,33/255 contre le chemin CPU (chrominance gardée en pleine hauteur au lieu d'être décimée par swscale), maximum 55/255 sur les contours très colorés de l'image de test (`tests/zero_copy_render.rs`). Refus (`false`) = l'appelant repasse par `upload_yuv`. Windows (D3D11 → DX12) : même principe à ajouter à côté | 0.3 |
| Viewer détaché (0.3.3) : `Viewer::detach` dessine dans la surface d'une autre fenêtre (créée par `SurfaceMaker`, thread principal) avec le MÊME device, `attach` revient à la surface principale, gardée entre-temps. Image ajustée à toute la fenêtre détachée, fond noir | 0.3.3 |
| Viewer dans la webview (0.5-G, Linux ; `BOBINE_VIEWER_WEBVIEW=1` ailleurs) : `Viewer::for_webview` n'a pas de surface. Même dessin de fenêtre (`window_frame`) que la surface, découpé à la partie visible du cadre à la résolution de la composition (`webview_crop`, qualité ½ et ¼ comprises), relu en RGBA 8 bits dans un tampon neuf par image (`take_webview_image`, `WEBVIEW_HEADER_BYTES` laissés à l'app). Pixels identiques à la surface (tests de `viewer.rs`) ; coût dans `examples/webview_bench.rs` | 0.5 |

Le shader (`composite.wgsl`) est validé par un test (`naga`) : une erreur WGSL casse `cargo test`, pas l'app.

## Tester

```sh
cargo test -p editor-render   # calculs de placement, sans GPU
just dev                       # test visuel dans l'app
# Décodage + affichage image par image (zéro-copie, ou ancien chemin avec --cpu) :
cargo run -p editor-render --release --example video_path_bench -- bench/media/test-4k30-h264.mp4 [--cpu] [--layers 3] [--blend]
# Compositing (temps GPU médian par horodatage) ; `fixe` n'envoie les images qu'une fois :
cargo run -p editor-render --release --example compose_bench -- 3840 2160 1 fixe
```
