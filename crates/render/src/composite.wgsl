// Compositing en ESPACE LINÉAIRE (knowledge/03 et 10) :
//   1. chaque calque est converti en lumière linéaire (Rec.709), prémultiplié par son alpha,
//      placé par une matrice 4×4, puis mélangé dans une texture intermédiaire Rgba16Float ;
//   2. une passe finale (`fs_present`) réencode le résultat pour l'écran.
// Les fondus, et plus tard les flous et la 3D, sont faux si on mélange des valeurs gamma 8 bits.
// Pour un calque opaque seul, décodage puis réencodage avec la même courbe : image inchangée.

struct Layer {
    // Placement (rangé par colonnes). En 2D, z et w restent ceux de l'identité.
    transform: mat4x4<f32>,
    // x = opacité, y = 1 si plage complète, z = matrice (0 = 709, 1 = 601, 2 = 2020),
    // w = transfert (0 = SDR, 1 = PQ, 2 = HLG).
    params: vec4<f32>,
    // x = rotation d'affichage en quarts de tour horaires (0 à 3),
    // y = 1 si l'image RGBA est déjà prémultipliée (texte, V3).
    // z = poids de l'image suivante (mélange d'images, 0.6.5), 0 = image seule.
    extra: vec4<f32>,
    // V4 : recadrage (gauche, haut, droite, bas), fractions de l'image affichée.
    crop: vec4<f32>,
    // V4 : x = rayon des coins, y et z = taille du calque (pixels du calque).
    shape: vec4<f32>,
    // V4 : mélange vers une couleur (rgb, quantité) : fondu au noir ou au blanc.
    tint: vec4<f32>,
    // x, y = marge du quad autour du calque (fractions) : la texture aplatie d'un calque flouté
    // déborde du calque.
    quad: vec4<f32>,
    // 0.6-G, rogner au cadre des groupes : x = nombre de zones (8 au plus, `MAX_CLIP_BOXES`).
    clip_count: vec4<f32>,
    // Trois vec4 par zone : point du calque → repère du groupe (2 lignes d'une matrice 2×3, w
    // de la 1re = rayon des coins), puis demi-côtés de la zone.
    clips: array<vec4<f32>, 24>,
};

@group(0) @binding(0) var tex_y: texture_2d<f32>;
@group(0) @binding(1) var tex_uv: texture_2d<f32>;
@group(0) @binding(2) var samp: sampler;
@group(0) @binding(3) var<uniform> layer: Layer;
@group(0) @binding(4) var tex_rgba: texture_2d<f32>;
// Mélange d'images (0.6.5) : plans de l'image suivante du calque vidéo.
@group(0) @binding(5) var tex_y_next: texture_2d<f32>;
@group(0) @binding(6) var tex_uv_next: texture_2d<f32>;

// Masques (0.6) : alpha du calque dans son repère (0 à 1 sur l'image entière), une texture
// blanche 1 × 1 sans masque. Échantillonnée au niveau 0 (pas de dérivées : appel hors flux
// uniforme possible).
@group(1) @binding(0) var mask_tex: texture_2d<f32>;
@group(1) @binding(1) var mask_samp: sampler;

struct VsOut {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    // Point du calque tel qu'affiché (avant la rotation de stockage) : 0 à 1 sur l'image,
    // au-delà dans la marge du quad. Sert au recadrage et aux coins (V4).
    @location(1) local: vec2<f32>,
};

// --- Courbes de transfert SDR ---------------------------------------------------------
// Courbe sRGB (IEC 61966-2-1), utilisée pour décoder les sources SDR (vidéo et images) et
// réencoder pour l'écran : un calque seul ressort donc exactement comme il est entré.

fn srgb_to_linear(c: vec3<f32>) -> vec3<f32> {
    let low = c / 12.92;
    let high = pow((c + vec3<f32>(0.055)) / 1.055, vec3<f32>(2.4));
    return select(high, low, c <= vec3<f32>(0.04045));
}

fn linear_to_srgb(c: vec3<f32>) -> vec3<f32> {
    let v = max(c, vec3<f32>(0.0));
    let low = v * 12.92;
    let high = 1.055 * pow(v, vec3<f32>(1.0 / 2.4)) - vec3<f32>(0.055);
    return select(high, low, v <= vec3<f32>(0.0031308));
}

// Point (u, v) de l'image affichée → point de la texture stockée, selon la rotation.
// Une vidéo de téléphone « verticale » est stockée couchée : on la redresse ici.
fn rotate_uv(uv: vec2<f32>, quarters: u32) -> vec2<f32> {
    switch quarters {
        case 1u: { return vec2<f32>(uv.y, 1.0 - uv.x); }   // 90° horaire
        case 2u: { return vec2<f32>(1.0 - uv.x, 1.0 - uv.y); }
        case 3u: { return vec2<f32>(1.0 - uv.y, uv.x); }   // 270° horaire
        default: { return uv; }
    }
}

// Bande de 2 triangles (triangle strip) : sommets (0,0) (1,0) (0,1) (1,1), sans vertex buffer.
@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> VsOut {
    let corner = vec2<f32>(f32(index & 1u), f32(index >> 1u));
    // Marge du quad (texture aplatie d'un calque flouté) ; 0 pour un calque normal.
    let margin = layer.quad.xy;
    let local = -margin + corner * (vec2<f32>(1.0) + 2.0 * margin);
    var out: VsOut;
    out.position = layer.transform * vec4<f32>(local, 0.0, 1.0);
    out.uv = rotate_uv(local, u32(layer.extra.x + 0.5) % 4u);
    out.local = local;
    return out;
}

// --- Recadrage et coins arrondis (V4) ------------------------------------
// Distance signée au rectangle visible (recadré, coins arrondis), en pixels du calque :
// négative dedans, positive dehors.
fn crop_distance(local: vec2<f32>) -> f32 {
    let size = layer.shape.yz;
    let p = local * size;
    let lo = layer.crop.xy * size;
    let hi = (vec2<f32>(1.0) - layer.crop.zw) * size;
    let center = (lo + hi) * 0.5;
    let half = max((hi - lo) * 0.5, vec2<f32>(0.0));
    let radius = clamp(layer.shape.x, 0.0, min(half.x, half.y));
    let q = abs(p - center) - half + vec2<f32>(radius);
    return length(max(q, vec2<f32>(0.0))) + min(max(q.x, q.y), 0.0) - radius;
}

// Rogner au cadre (0.6-G) : part du pixel dans TOUTES les zones des groupes qui rognent
// (rectangles à coins arrondis, chacun dans le repère de son groupe), 1 sans zone. Le nombre de
// zones est uniforme (tampon `layer`) : les dérivées restent en flot uniforme.
fn clip_coverage(local: vec2<f32>) -> f32 {
    let p = vec3<f32>(local, 1.0);
    let count = u32(layer.clip_count.x);
    var coverage = 1.0;
    for (var i = 0u; i < 8u; i = i + 1u) {
        if i >= count {
            break;
        }
        let row_x = layer.clips[i * 3u];
        let row_y = layer.clips[i * 3u + 1u];
        let half = max(layer.clips[i * 3u + 2u].xy, vec2<f32>(0.0));
        let g = vec2<f32>(dot(row_x.xyz, p), dot(row_y.xyz, p));
        let radius = clamp(row_x.w, 0.0, min(half.x, half.y));
        let q = abs(g) - half + vec2<f32>(radius);
        let d = length(max(q, vec2<f32>(0.0))) + min(max(q.x, q.y), 0.0) - radius;
        let aa = max(fwidth(d), 1e-4);
        coverage = coverage * clamp(0.5 - d / aa, 0.0, 1.0);
    }
    return coverage;
}

// Couleur finale d'un calque (prémultipliée) : image recadrée, teinte.
fn finish(image: vec4<f32>, local: vec2<f32>) -> vec4<f32> {
    let d = crop_distance(local);
    // Anticrénelage : une largeur de pixel à l'écran, mesurée sur la distance.
    let aa = max(fwidth(d), 1e-4);
    let coverage = clamp(0.5 - d / aa, 0.0, 1.0) * clip_coverage(local)
        * textureSampleLevel(mask_tex, mask_samp, local, 0.0).r;
    let color = image * coverage;
    // Fondu vers une couleur (transitions) : l'alpha ne change pas.
    let tinted = mix(color.rgb, layer.tint.rgb * color.a, layer.tint.a);
    return vec4<f32>(tinted, color.a);
}

// YUV → RGB (signal non linéaire) selon la matrice et la plage du fichier.
fn yuv_to_rgb(luma: f32, chroma: vec2<f32>) -> vec3<f32> {
    var y = luma;
    var c = chroma - vec2<f32>(128.0 / 255.0);
    if (layer.params.y < 0.5) {
        // Plage limitée (16-235 / 16-240) : la quasi-totalité des vidéos.
        y = (luma - 16.0 / 255.0) * (255.0 / 219.0);
        c = c * (255.0 / 224.0);
    }
    let matrix = u32(layer.params.z + 0.5);
    if (matrix == 1u) {
        return vec3<f32>(y + 1.402 * c.y, y - 0.344136 * c.x - 0.714136 * c.y, y + 1.772 * c.x);
    }
    if (matrix == 2u) {
        return vec3<f32>(y + 1.4746 * c.y, y - 0.164553 * c.x - 0.571353 * c.y, y + 1.8814 * c.x);
    }
    return vec3<f32>(y + 1.5748 * c.y, y - 0.1873 * c.x - 0.4681 * c.y, y + 1.8556 * c.x);
}

// --- HDR → SDR (knowledge/03 : « tone mapping simple au décodage ») -------------------
// Le POC travaille en SDR Rec.709. Une source HDR est ramenée en lumière linéaire,
// normalisée sur le blanc de référence (203 cd/m², ITU-R BT.2408), compressée dans les
// hautes lumières et convertie de BT.2020 vers BT.709. Le résultat reste linéaire.

const REFERENCE_WHITE: f32 = 203.0;

// Signal PQ → luminance en cd/m² (SMPTE ST 2084).
fn pq_to_nits(e: vec3<f32>) -> vec3<f32> {
    let m1 = 0.1593017578125;
    let m2 = 78.84375;
    let c1 = 0.8359375;
    let c2 = 18.8515625;
    let c3 = 18.6875;
    let p = pow(max(e, vec3<f32>(0.0)), vec3<f32>(1.0 / m2));
    let num = max(p - vec3<f32>(c1), vec3<f32>(0.0));
    let den = vec3<f32>(c2) - c3 * p;
    return 10000.0 * pow(num / den, vec3<f32>(1.0 / m1));
}

// Signal HLG → luminance affichée en cd/m² pour un écran de 1000 cd/m² (BT.2100).
fn hlg_to_nits(e: vec3<f32>) -> vec3<f32> {
    let a = 0.17883277;
    let b = 0.28466892;
    let c = 0.55991073;
    let low = e * e / 3.0;
    let high = (exp((e - vec3<f32>(c)) / a) + vec3<f32>(b)) / 12.0;
    let scene = select(high, low, e <= vec3<f32>(0.5));
    // OOTF : gamma système de 1,2 appliqué sur la luminance de la scène.
    let ys = dot(scene, vec3<f32>(0.2627, 0.6780, 0.0593));
    return 1000.0 * pow(max(ys, 1e-6), 0.2) * scene;
}

fn hdr_to_linear_sdr(signal: vec3<f32>, transfer: u32) -> vec3<f32> {
    var nits: vec3<f32>;
    if (transfer == 1u) {
        nits = pq_to_nits(signal);
    } else {
        nits = hlg_to_nits(signal);
    }
    // La plupart des contenus HDR sont étalonnés autour de 1000 cd/m².
    let peak = 1000.0;
    let linear = nits / REFERENCE_WHITE;
    // Reinhard étendu sur la luminance : 1 reste 1 (blanc de référence), le pic devient 1.
    let white = peak / REFERENCE_WHITE;
    let l = dot(linear, vec3<f32>(0.2627, 0.6780, 0.0593));
    let mapped = l * (1.0 + l / (white * white)) / (1.0 + l);
    let scaled = linear * (mapped / max(l, 1e-6));
    // Gamut BT.2020 → BT.709.
    let rgb709 = vec3<f32>(
        dot(scaled, vec3<f32>(1.6605, -0.5876, -0.0728)),
        dot(scaled, vec3<f32>(-0.1246, 1.1329, -0.0083)),
        dot(scaled, vec3<f32>(-0.0182, -0.1006, 1.1187)),
    );
    return clamp(rgb709, vec3<f32>(0.0), vec3<f32>(1.0));
}

// Plans YUV échantillonnés en `uv` → lumière linéaire (droite, pas encore prémultipliée).
fn yuv_linear(y_tex: texture_2d<f32>, uv_tex: texture_2d<f32>, uv: vec2<f32>) -> vec3<f32> {
    // En P010 (textures 16 bits), les valeurs 10 bits occupent les bits de poids fort :
    // une fois normalisées, elles s'interprètent exactement comme du 8 bits.
    let luma = textureSample(y_tex, samp, uv).r;
    let chroma = textureSample(uv_tex, samp, uv).rg;
    let signal = clamp(yuv_to_rgb(luma, chroma), vec3<f32>(0.0), vec3<f32>(1.0));
    let transfer = u32(layer.params.w + 0.5);
    if (transfer == 0u) {
        return srgb_to_linear(signal);
    }
    return hdr_to_linear_sdr(signal, transfer);
}

// Calque vidéo (NV12 ou P010) → lumière linéaire prémultipliée.
@fragment
fn fs_yuv(in: VsOut) -> @location(0) vec4<f32> {
    var linear = yuv_linear(tex_y, tex_uv, in.uv);
    // Mélange d'images (0.6.5, ralenti) : l'image suivante pèse `extra.z`, en lumière linéaire,
    // avant recadrage, masque et opacité. Valeur uniforme : la branche reste en flot uniforme.
    let blend = layer.extra.z;
    if (blend > 0.0) {
        linear = mix(linear, yuv_linear(tex_y_next, tex_uv_next, in.uv), blend);
    }
    let a = layer.params.x;
    return finish(vec4<f32>(linear * a, a), in.local); // alpha prémultiplié
}

// Image RGBA (sRGB) → lumière linéaire prémultipliée. Une image déjà prémultipliée (texte,
// formes) est d'abord ramenée à sa couleur « droite » : l'échantillonnage s'est fait sur des
// valeurs prémultipliées, sans liseré sombre au bord des lettres.
@fragment
fn fs_rgba(in: VsOut) -> @location(0) vec4<f32> {
    let color = textureSample(tex_rgba, samp, in.uv);
    var straight = color.rgb;
    if (layer.extra.y > 0.5) {
        straight = select(color.rgb / max(color.a, 1e-6), vec3<f32>(0.0), color.a <= 0.0);
    }
    let a = color.a * layer.params.x;
    let image = vec4<f32>(srgb_to_linear(clamp(straight, vec3<f32>(0.0), vec3<f32>(1.0))) * a, a);
    return finish(image, in.local);
}

// --- Passe finale : texture linéaire Rgba16Float → écran --------------------------------

@group(0) @binding(0) var composed: texture_2d<f32>;
@group(0) @binding(1) var composed_sampler: sampler;

// Un seul triangle qui couvre tout le viewport (pas de vertex buffer).
@vertex
fn vs_fullscreen(@builtin(vertex_index) index: u32) -> VsOut {
    let x = f32((index << 1u) & 2u);
    let y = f32(index & 2u);
    var out: VsOut;
    out.position = vec4<f32>(x * 2.0 - 1.0, 1.0 - y * 2.0, 0.0, 1.0);
    out.uv = vec2<f32>(x, y);
    out.local = out.uv;
    return out;
}

// Cadre de la séquence dans la texture (u0, v0, u1, v1) et plan de travail du viewer : couleur
// du fond (lumière linéaire) et part de l'image gardée hors cadre (w < 0 : coupé au cadre).
struct Present {
    frame: vec4<f32>,
    veil: vec4<f32>,
    // Taille du viewport en pixels (xy).
    view: vec4<f32>,
}
@group(0) @binding(2) var<uniform> present: Present;

@fragment
fn fs_present(in: VsOut) -> @location(0) vec4<f32> {
    // Texture et viewport de même taille (chemin webview, surface 1:1) : lecture texel pour texel.
    // Un échantillonnage bilinéaire à un centre de texel, à un epsilon d'interpolation près,
    // pèse parfois le voisin d'un cran (lavapipe) : le chemin surface et le chemin webview
    // (viewport à l'origine) ne donneraient plus la même image au pixel près.
    let dims = vec2<f32>(textureDimensions(composed));
    var c: vec4<f32>;
    if all(dims == present.view.xy) {
        c = textureLoad(composed, vec2<i32>(floor(in.uv * dims)), 0);
    } else {
        c = textureSample(composed, composed_sampler, in.uv);
    }
    let keep = present.veil.w;
    let inside = in.uv.x >= present.frame.x && in.uv.y >= present.frame.y
        && in.uv.x < present.frame.z && in.uv.y < present.frame.w;
    if keep < 0.0 || inside {
        // Le fond du cadre est noir et opaque : la couleur prémultipliée est la couleur finale.
        return vec4<f32>(linear_to_srgb(c.rgb), 1.0);
    }
    // Hors cadre : l'image, atténuée, sur le fond du plan de travail (le fond est transparent).
    let rgb = c.rgb * keep + present.veil.rgb * (1.0 - c.a * keep);
    return vec4<f32>(linear_to_srgb(rgb), 1.0);
}
