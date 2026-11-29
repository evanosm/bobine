// Effets d'image « par pixel » d'un clip (0.5, repris de V6). Chaque passe lit une texture
// Rgba16Float en lumière linéaire, alpha prémultiplié, et écrit dans une autre de même taille.
// Le flou gaussien et le flou de mouvement passent par blur.wgsl.

struct Params {
    // Largeur, hauteur de la texture, puis leurs inverses.
    size: vec4<f32>,
    // Valeurs de l'effet (voir le commentaire de chaque point d'entrée).
    v: array<vec4<f32>, 8>,
};

@group(0) @binding(0) var src: texture_2d<f32>;
@group(0) @binding(1) var samp: sampler;
@group(0) @binding(2) var<uniform> p: Params;
// Image gardée par une passe `Keep` (sinon la source elle-même).
@group(0) @binding(3) var keep: texture_2d<f32>;

struct VsOut {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

// Un seul triangle qui couvre toute la texture cible.
@vertex
fn vs_fullscreen(@builtin(vertex_index) index: u32) -> VsOut {
    let x = f32((index << 1u) & 2u);
    let y = f32(index & 2u);
    var out: VsOut;
    out.position = vec4<f32>(x * 2.0 - 1.0, 1.0 - y * 2.0, 0.0, 1.0);
    out.uv = vec2<f32>(x, y);
    return out;
}

fn sample_at(uv: vec2<f32>) -> vec4<f32> {
    return textureSampleLevel(src, samp, uv, 0.0);
}

fn luma(c: vec3<f32>) -> f32 {
    return dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));
}

// Couleur droite (non prémultipliée) d'un échantillon.
fn straight(c: vec4<f32>) -> vec3<f32> {
    return select(c.rgb / max(c.a, 1e-6), vec3<f32>(0.0), c.a <= 1e-6);
}

// --- Correction colorimétrique, en lumière linéaire ---
// v0 = (exposition, contraste, hautes lumières, ombres), v1 = (saturation, vibrance,
// température, teinte), v2 = (fondu, teinte des ombres°, teinte des hautes lumières°,
// quantité du virage), v3.x = noir et blanc.
fn hue_rgb(deg: f32) -> vec3<f32> {
    let h = deg / 60.0;
    let r = abs(h - 3.0) - 1.0;
    let g = 2.0 - abs(h - 2.0);
    let b = 2.0 - abs(h - 4.0);
    return clamp(vec3<f32>(r, g, b), vec3<f32>(0.0), vec3<f32>(1.0));
}

fn unit_luma(c: vec3<f32>) -> vec3<f32> {
    return c / max(luma(c), 1e-3);
}

@fragment
fn fs_color(in: VsOut) -> @location(0) vec4<f32> {
    let src_c = sample_at(in.uv);
    var c = straight(src_c);
    // Exposition et balance des blancs.
    c = c * exp2(p.v[0].x);
    let t = p.v[1].z;
    let tint = p.v[1].w;
    c = c * vec3<f32>(exp2(0.4 * t + 0.15 * tint), exp2(-0.3 * tint), exp2(-0.4 * t + 0.15 * tint));
    // Contraste autour du gris moyen (0,18).
    c = vec3<f32>(0.18) * pow(max(c, vec3<f32>(1e-6)) / 0.18, vec3<f32>(exp2(p.v[0].y)));
    // Hautes lumières et ombres, pondérées par la luminance.
    let l0 = luma(c);
    let w_shadow = 1.0 - smoothstep(0.0, 0.35, l0);
    let w_high = smoothstep(0.35, 1.0, l0);
    c = c * exp2(p.v[0].w * w_shadow + p.v[0].z * w_high);
    // Saturation et vibrance (la vibrance épargne ce qui est déjà saturé).
    let l1 = luma(c);
    let mx = max(c.r, max(c.g, c.b));
    let mn = min(c.r, min(c.g, c.b));
    let sat = select((mx - mn) / mx, 0.0, mx <= 1e-6);
    c = vec3<f32>(l1) + (c - vec3<f32>(l1)) * (1.0 + p.v[1].x + p.v[1].y * (1.0 - clamp(sat, 0.0, 1.0)));
    // Noirs relevés.
    c = c * (1.0 - p.v[2].x) + vec3<f32>(p.v[2].x * 0.08);
    // Virage partiel des ombres et des hautes lumières.
    let l2 = luma(max(c, vec3<f32>(0.0)));
    let ws = 1.0 - smoothstep(0.0, 0.4, l2);
    let wh = smoothstep(0.2, 1.0, l2);
    c = c * mix(vec3<f32>(1.0), unit_luma(hue_rgb(p.v[2].y)), p.v[2].w * ws * 0.6);
    c = c * mix(vec3<f32>(1.0), unit_luma(hue_rgb(p.v[2].z)), p.v[2].w * wh * 0.6);
    // Noir et blanc.
    c = mix(c, vec3<f32>(luma(c)), p.v[3].x);
    // Ramené dans 0..1 (image SDR) : un effet suivant (vignette) agit sur ce qu'on voit.
    c = clamp(c, vec3<f32>(0.0), vec3<f32>(1.0));
    return vec4<f32>(c * src_c.a, src_c.a);
}

// --- Vignette. v0 = (quantité, rayon, douceur, rondeur), v1.x = rapport largeur / hauteur ---
@fragment
fn fs_vignette(in: VsOut) -> @location(0) vec4<f32> {
    let c = sample_at(in.uv);
    let q = in.uv * 2.0 - vec2<f32>(1.0);
    // Rondeur 1 : un cercle (l'axe long est étiré) ; 0 : la forme du cadre.
    let scale = vec2<f32>(mix(1.0, p.v[1].x, p.v[0].w), 1.0);
    let d = length(q * scale) / length(scale);
    let radius = p.v[0].y;
    let soft = p.v[0].z;
    let start = radius * (1.0 - soft);
    let end = radius + 0.3 * soft + 0.05;
    let k = smoothstep(start, end, d);
    return vec4<f32>(c.rgb * (1.0 - p.v[0].x * k), c.a);
}

// --- Flash : mélange vers une couleur. v0 = (r, g, b linéaires, quantité) ---
@fragment
fn fs_flash(in: VsOut) -> @location(0) vec4<f32> {
    let c = sample_at(in.uv);
    return vec4<f32>(mix(c.rgb, p.v[0].rgb * c.a, p.v[0].w), c.a);
}

// --- Mouvement d'un calque d'effets (0.6-F) sur l'image composée : v0 = (décalage x, y en
// pixels de texture, rotation en radians sens horaire, échelle x), v1.x = échelle y. On cherche,
// pour chaque pixel, le point de l'image d'origine qui y arrive ; hors de l'image : noir opaque
// (le fond de la séquence) ---
@fragment
fn fs_transform(in: VsOut) -> @location(0) vec4<f32> {
    let size = p.size.xy;
    let q = in.uv * size - 0.5 * size - p.v[0].xy;
    // Rotation inverse (repère y vers le bas : sens horaire à l'écran).
    let c = cos(p.v[0].z);
    let s = sin(p.v[0].z);
    let unrotated = vec2<f32>(c * q.x + s * q.y, -s * q.x + c * q.y);
    let back = unrotated / vec2<f32>(p.v[0].w, p.v[1].x);
    let uv = (back + 0.5 * size) * p.size.zw;
    if (any(uv < vec2<f32>(0.0)) || any(uv > vec2<f32>(1.0))) {
        return vec4<f32>(0.0, 0.0, 0.0, 1.0);
    }
    return sample_at(uv);
}

// --- Coins (0.6.4) : perspective. v0 à v2.x = homographie INVERSE (9 nombres, par lignes) qui
// envoie un pixel de la texture vers le point de l'image d'origine qui s'y dessine ; v2.y = 1
// si le quadrilatère est valide (0 : on efface tout) ; v2.zw, v3.xy = (x, y, largeur,
// hauteur) de l'image d'origine dans la texture. Hors de l'image : transparent. Le bord est
// adouci sur un pixel ---
@fragment
fn fs_corner_pin(in: VsOut) -> @location(0) vec4<f32> {
    if (p.v[2].y < 0.5) {
        return vec4<f32>(0.0);
    }
    let size = p.size.xy;
    let x = in.uv.x * size.x;
    let y = in.uv.y * size.y;
    let w = p.v[1].z * x + p.v[1].w * y + p.v[2].x;
    if (w <= 1e-6) {
        return vec4<f32>(0.0);
    }
    let sx = (p.v[0].x * x + p.v[0].y * y + p.v[0].z) / w;
    let sy = (p.v[0].w * x + p.v[1].x * y + p.v[1].y) / w;
    let x0 = p.v[2].z;
    let y0 = p.v[2].w;
    let x1 = x0 + p.v[3].x;
    let y1 = y0 + p.v[3].y;
    let edge = min(min(sx - x0, x1 - sx), min(sy - y0, y1 - sy));
    let coverage = clamp(edge + 0.5, 0.0, 1.0);
    if (coverage <= 0.0) {
        return vec4<f32>(0.0);
    }
    // Échantillon pris dans l'image d'origine (jamais dans la marge transparente).
    let inside = clamp(vec2<f32>(sx, sy), vec2<f32>(x0 + 0.5, y0 + 0.5), vec2<f32>(x1 - 0.5, y1 - 0.5));
    return sample_at(inside * p.size.zw) * coverage;
}

// --- Outils des effets de la refonte (FX) ---

// Image gardée avant une suite de passes (netteté, lueur, ombre) : `PassSpec::Keep`.
fn keep_at(uv: vec2<f32>) -> vec4<f32> {
    return textureSampleLevel(keep, samp, uv, 0.0);
}

// Hachage entier (PCG) : le même nombre sur toutes les machines, viewer et export compris.
fn pcg(v: u32) -> u32 {
    let s = v * 747796405u + 2891336453u;
    let w = ((s >> ((s >> 28u) + 4u)) ^ s) * 277803737u;
    return (w >> 22u) ^ w;
}

// Nombre dans [0, 1] pour trois entiers (case, instant, graine).
fn rand3(a: u32, b: u32, c: u32) -> f32 {
    return f32(pcg(a ^ pcg(b ^ pcg(c)))) / 4294967295.0;
}

// Décalage propre à chaque pixel (bruit entrelacé) : un flou à prises espacées sans bandes.
fn dither(pos: vec2<f32>) -> f32 {
    return fract(52.9829189 * fract(dot(pos, vec2<f32>(0.06711056, 0.00583715))));
}

// --- Flou radial (FX-1). v0 = (centre x, y en pixels de texture, force, mode : 0 zoom, 1
// rotation). Zoom : 32 prises vers le centre, jusqu'à `force` (fraction) de la distance ;
// rotation : 32 prises sur un arc de `force` radians centré sur le pixel ---
@fragment
fn fs_radial_blur(in: VsOut) -> @location(0) vec4<f32> {
    let size = p.size.xy;
    let pos = in.uv * size;
    let center = p.v[0].xy;
    let d = pos - center;
    let jitter = dither(pos);
    var acc = vec4<f32>(0.0);
    for (var i = 0; i < 32; i = i + 1) {
        let t = (f32(i) + jitter) / 32.0;
        var q: vec2<f32>;
        if (p.v[0].w < 0.5) {
            q = center + d * (1.0 - p.v[0].z * t);
        } else {
            let a = p.v[0].z * (t - 0.5);
            let c = cos(a);
            let s = sin(a);
            q = center + vec2<f32>(c * d.x - s * d.y, s * d.x + c * d.y);
        }
        acc = acc + sample_at(q * p.size.zw);
    }
    return acc / 32.0;
}

// --- Netteté (FX-1) : masque flou. L'image gardée plus `quantité` fois son écart à l'image
// floutée (la texture lue). v0.x = quantité ---
@fragment
fn fs_sharpen(in: VsOut) -> @location(0) vec4<f32> {
    let original = keep_at(in.uv);
    let blurred = sample_at(in.uv);
    let rgb = original.rgb + p.v[0].x * (original.rgb - blurred.rgb);
    return vec4<f32>(clamp(rgb, vec3<f32>(0.0), vec3<f32>(original.a)), original.a);
}

// --- Lueur (FX-2), passe 1 : ne garde que ce qui dépasse le seuil de luminance (la suite floute
// ce résultat puis l'ajoute à l'image gardée). v0.x = seuil ---
@fragment
fn fs_glow_bright(in: VsOut) -> @location(0) vec4<f32> {
    let c = sample_at(in.uv);
    let l = luma(straight(c));
    let k = smoothstep(p.v[0].x, p.v[0].x + 0.15, l);
    return c * k;
}

// --- Lueur, passe 3 : l'image gardée plus la lumière floutée (texture lue), teintée.
// v0 = (force, r, g, b linéaires) ---
@fragment
fn fs_glow_add(in: VsOut) -> @location(0) vec4<f32> {
    let original = keep_at(in.uv);
    let light = sample_at(in.uv) * p.v[0].x;
    let rgb = original.rgb + light.rgb * p.v[0].yzw;
    let a = clamp(original.a + light.a * (1.0 - original.a), 0.0, 1.0);
    return vec4<f32>(min(rgb, vec3<f32>(a)), a);
}

// --- Aberration chromatique (FX-2). v0 = (décalage x, y en pixels de texture, mode : 0 bords,
// 1 uniforme, _), v1 = (centre, demi-taille de l'image d'origine). Bords : le décalage suit la direction du
// centre et grandit avec la distance (nul au centre) ; rouge d'un côté, bleu de l'autre ---
@fragment
fn fs_chromatic(in: VsOut) -> @location(0) vec4<f32> {
    let size = p.size.xy;
    let pos = in.uv * size;
    var offset = p.v[0].xy;
    if (p.v[0].z < 0.5) {
        let d = pos - p.v[1].xy;
        let reach = max(length(p.v[1].zw), 1.0);
        offset = d / reach * length(p.v[0].xy);
    }
    let r = sample_at((pos + offset) * p.size.zw);
    let g = sample_at(in.uv);
    let b = sample_at((pos - offset) * p.size.zw);
    let a = max(g.a, max(r.a, b.a));
    return vec4<f32>(r.r, g.g, b.b, a);
}

// --- Grain (FX-2). v0 = (quantité, taille d'un grain en pixels de texture, couleur : 1 sinon
// noir et blanc, graine), v1.x = image (le grain change à chaque image). Bruit à peu près
// gaussien (somme de trois tirages), ajouté à la couleur droite, plus fort dans les tons moyens ---
fn grain_at(cell: vec2<f32>, channel: u32) -> f32 {
    let x = u32(i32(cell.x) + 65536);
    let y = u32(i32(cell.y) + 65536);
    let key = x * 73856093u ^ y * 19349663u ^ channel * 83492791u;
    let frame = u32(p.v[1].x);
    let seed = u32(p.v[0].w);
    let sum = rand3(key, frame, seed) + rand3(key, frame, seed + 7919u) + rand3(key, frame, seed + 104729u);
    return (sum / 3.0 - 0.5) * 2.0;
}

@fragment
fn fs_grain(in: VsOut) -> @location(0) vec4<f32> {
    let c = sample_at(in.uv);
    if (c.a <= 1e-6) {
        return c;
    }
    let cell = floor(in.uv * p.size.xy / max(p.v[0].y, 0.5));
    var n = vec3<f32>(grain_at(cell, 0u));
    if (p.v[0].z > 0.5) {
        n = vec3<f32>(n.x, grain_at(cell, 1u), grain_at(cell, 2u));
    }
    let s = straight(c);
    let l = clamp(luma(s), 0.0, 1.0);
    let weight = 0.35 + 2.6 * l * (1.0 - l);
    let rgb = max(s + n * p.v[0].x * 0.5 * weight, vec3<f32>(0.0));
    return vec4<f32>(rgb * c.a, c.a);
}

// --- Glitch (FX-2). v0 = (quantité, hauteur d'une bande en pixels de texture, décalage RVB en
// pixels de texture, graine), v1.x = pas de temps (le glitch change `fréquence` fois par
// seconde). Chaque bande horizontale, tirée au sort, glisse de côté et sépare ses couleurs ---
@fragment
fn fs_glitch(in: VsOut) -> @location(0) vec4<f32> {
    let size = p.size.xy;
    let pos = in.uv * size;
    let band = u32(max(floor(pos.y / max(p.v[0].y, 1.0)), 0.0));
    let step = u32(p.v[1].x);
    let seed = u32(p.v[0].w);
    let hit = rand3(band, step, seed) < p.v[0].x * 0.6;
    var shift = 0.0;
    var split = p.v[0].z * 0.25;
    if (hit) {
        shift = (rand3(band, step, seed + 1u) - 0.5) * 6.0 * p.v[0].y * p.v[0].x;
        split = p.v[0].z;
    }
    let base = pos + vec2<f32>(shift, 0.0);
    let r = sample_at((base + vec2<f32>(split, 0.0)) * p.size.zw);
    let g = sample_at(base * p.size.zw);
    let b = sample_at((base - vec2<f32>(split, 0.0)) * p.size.zw);
    return vec4<f32>(r.r, g.g, b.b, max(g.a, max(r.a, b.a)));
}

// --- Courbes et LUT (FX-3) : elles agissent sur l'image encodée en sRGB, comme un étalonneur la
// voit (et comme les fichiers `.cube` l'attendent), puis la lumière linéaire revient ---
fn srgb_encode(c: vec3<f32>) -> vec3<f32> {
    let x = clamp(c, vec3<f32>(0.0), vec3<f32>(1.0));
    return select(1.055 * pow(x, vec3<f32>(1.0 / 2.4)) - 0.055, x * 12.92, x <= vec3<f32>(0.0031308));
}

fn srgb_decode(c: vec3<f32>) -> vec3<f32> {
    let x = clamp(c, vec3<f32>(0.0), vec3<f32>(1.0));
    return select(pow((x + 0.055) / 1.055, vec3<f32>(2.4)), x / 12.92, x <= vec3<f32>(0.04045));
}

// Valeur n° i (0 à 31) du tableau `v`.
fn value_at(i: u32) -> f32 {
    return p.v[i / 4u][i % 4u];
}

// Courbe lisse (Catmull-Rom) par les 5 points de la courbe `curve` (0 maître, 1 rouge, 2 vert,
// 3 bleu), placés à x = 0, ¼, ½, ¾, 1.
fn curve_at(curve: u32, x: f32) -> f32 {
    let t = clamp(x, 0.0, 1.0) * 4.0;
    let i = min(u32(floor(t)), 3u);
    let f = t - f32(i);
    let base = curve * 5u;
    let p1 = value_at(base + i);
    let p2 = value_at(base + i + 1u);
    let p0 = select(2.0 * p1 - p2, value_at(base + max(i, 1u) - 1u), i > 0u);
    let p3 = select(2.0 * p2 - p1, value_at(base + min(i + 2u, 4u)), i < 3u);
    let y = 0.5 * (2.0 * p1 + (p2 - p0) * f + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * f * f
        + (3.0 * p1 - p0 - 3.0 * p2 + p3) * f * f * f);
    return clamp(y, 0.0, 1.0);
}

// --- Courbes. v0 à v4 = les 20 points (maître, rouge, vert, bleu ; 5 chacun) ---
@fragment
fn fs_curves(in: VsOut) -> @location(0) vec4<f32> {
    let c = sample_at(in.uv);
    let e = srgb_encode(straight(c));
    let m = vec3<f32>(curve_at(0u, e.r), curve_at(0u, e.g), curve_at(0u, e.b));
    let out = vec3<f32>(curve_at(1u, m.r), curve_at(2u, m.g), curve_at(3u, m.b));
    return vec4<f32>(srgb_decode(out) * c.a, c.a);
}

// Table de la LUT (3D, `Rgba32Float`, lue sans filtre : l'interpolation est faite ici).
@group(0) @binding(4) var lut: texture_3d<f32>;

// Couleur de la LUT pour une couleur encodée, interpolée entre les 8 points voisins.
fn lut_at(c: vec3<f32>) -> vec3<f32> {
    let n = i32(textureDimensions(lut).x);
    let x = clamp(c, vec3<f32>(0.0), vec3<f32>(1.0)) * f32(n - 1);
    let i0 = vec3<i32>(floor(x));
    let i1 = min(i0 + vec3<i32>(1), vec3<i32>(n - 1));
    let f = x - floor(x);
    let c000 = textureLoad(lut, vec3<i32>(i0.x, i0.y, i0.z), 0).rgb;
    let c100 = textureLoad(lut, vec3<i32>(i1.x, i0.y, i0.z), 0).rgb;
    let c010 = textureLoad(lut, vec3<i32>(i0.x, i1.y, i0.z), 0).rgb;
    let c110 = textureLoad(lut, vec3<i32>(i1.x, i1.y, i0.z), 0).rgb;
    let c001 = textureLoad(lut, vec3<i32>(i0.x, i0.y, i1.z), 0).rgb;
    let c101 = textureLoad(lut, vec3<i32>(i1.x, i0.y, i1.z), 0).rgb;
    let c011 = textureLoad(lut, vec3<i32>(i0.x, i1.y, i1.z), 0).rgb;
    let c111 = textureLoad(lut, vec3<i32>(i1.x, i1.y, i1.z), 0).rgb;
    let y0 = mix(mix(c000, c100, f.x), mix(c010, c110, f.x), f.y);
    let y1 = mix(mix(c001, c101, f.x), mix(c011, c111, f.x), f.y);
    return mix(y0, y1, f.z);
}

// --- LUT. v0.x = intensité (0 à 1) ---
@fragment
fn fs_lut(in: VsOut) -> @location(0) vec4<f32> {
    let c = sample_at(in.uv);
    let s = straight(c);
    let graded = srgb_decode(lut_at(srgb_encode(s)));
    return vec4<f32>(mix(s, graded, p.v[0].x) * c.a, c.a);
}

// --- Clé chroma (FX-4). v0 = (r, g, b de la couleur clé, encodés en sRGB ; tolérance), v1 =
// (douceur, anti-débordement, canal dominant de la clé : 0 rouge, 1 vert, 2 bleu, _). La
// distance se mesure sur la chrominance (Cb, Cr) de l'image encodée : l'ombre d'un fond vert
// reste « verte ». Le débordement (reflet vert sur le sujet) est ramené au plus fort des deux
// autres canaux ---
fn chroma(c: vec3<f32>) -> vec2<f32> {
    let y = dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));
    return vec2<f32>((c.b - y) * 0.5389, (c.r - y) * 0.6350);
}

@fragment
fn fs_chroma_key(in: VsOut) -> @location(0) vec4<f32> {
    let c = sample_at(in.uv);
    if (c.a <= 1e-6) {
        return c;
    }
    var s = straight(c);
    let e = srgb_encode(s);
    let d = distance(chroma(e), chroma(p.v[0].rgb));
    let tolerance = p.v[0].w;
    let keep = smoothstep(tolerance, tolerance + max(p.v[1].x, 1e-4), d);
    // Anti-débordement : le canal de la clé ne dépasse plus les deux autres.
    let channel = u32(p.v[1].z);
    var limit = 0.0;
    var value = 0.0;
    if (channel == 0u) {
        limit = max(s.g, s.b);
        value = s.r;
    } else if (channel == 1u) {
        limit = max(s.r, s.b);
        value = s.g;
    } else {
        limit = max(s.r, s.g);
        value = s.b;
    }
    let reduced = mix(value, min(value, limit), p.v[1].y);
    if (channel == 0u) {
        s.r = reduced;
    } else if (channel == 1u) {
        s.g = reduced;
    } else {
        s.b = reduced;
    }
    let a = c.a * keep;
    return vec4<f32>(s * a, a);
}

// --- Contour (FX-4) : une bande de couleur autour de la forme (alpha), dessinée DERRIÈRE elle.
// v0 = (taille en pixels de texture, r, g, b linéaires). L'alpha est dilaté en lisant 24
// directions sur deux rayons ---
@fragment
fn fs_stroke(in: VsOut) -> @location(0) vec4<f32> {
    let c = sample_at(in.uv);
    let size = p.v[0].x;
    var reach = 0.0;
    for (var i = 0; i < 24; i = i + 1) {
        let angle = f32(i) * 0.2617994;
        let dir = vec2<f32>(cos(angle), sin(angle)) * p.size.zw;
        reach = max(reach, sample_at(in.uv + dir * size).a);
        reach = max(reach, sample_at(in.uv + dir * size * 0.5).a);
    }
    let stroke = vec4<f32>(p.v[0].yzw * reach, reach);
    return c + stroke * (1.0 - c.a);
}

// --- Ombre portée (FX-4), passe 1 : la forme (alpha) décalée, remplie de la couleur de
// l'ombre ; la suite la floute puis pose l'image gardée par-dessus. v0 = (décalage x, y en
// pixels de texture, opacité, _), v1 = (r, g, b linéaires, _) ---
@fragment
fn fs_shadow_shape(in: VsOut) -> @location(0) vec4<f32> {
    let a = sample_at(in.uv - p.v[0].xy * p.size.zw).a * p.v[0].z;
    return vec4<f32>(p.v[1].rgb * a, a);
}

// --- Ombre portée, passe 3 : l'image gardée posée sur l'ombre floutée (texture lue) ---
@fragment
fn fs_over_shadow(in: VsOut) -> @location(0) vec4<f32> {
    let top = keep_at(in.uv);
    return top + sample_at(in.uv) * (1.0 - top.a);
}

// --- Mosaïque (FX-4). v0.x = taille d'un bloc en pixels de texture, v0.yz = coin de l'image
// d'origine (les blocs partent de là). Chaque bloc prend la couleur moyenne de 4 × 4 points ---
@fragment
fn fs_mosaic(in: VsOut) -> @location(0) vec4<f32> {
    let size = max(p.v[0].x, 1.0);
    let origin = p.v[0].yz;
    let pos = in.uv * p.size.xy;
    let cell = floor((pos - origin) / size) * size + origin;
    var acc = vec4<f32>(0.0);
    for (var y = 0; y < 4; y = y + 1) {
        for (var x = 0; x < 4; x = x + 1) {
            let q = cell + (vec2<f32>(f32(x), f32(y)) + 0.5) * size / 4.0;
            acc = acc + sample_at(q * p.size.zw);
        }
    }
    return acc / 16.0;
}
