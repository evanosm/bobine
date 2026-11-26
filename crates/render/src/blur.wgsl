// Flou gaussien d'un calque (transition Flou). Chaque passe lit une texture Rgba16Float en
// lumière linéaire, alpha prémultiplié, et écrit dans une autre de même taille. Les distances
// arrivent déjà en PIXELS DE TEXTURE.

struct Params {
    // Largeur, hauteur de la texture, puis leurs inverses.
    size: vec4<f32>,
    // v0 = (dx, dy, sigma, pas), v1.x = demi-nombre de prises.
    v: array<vec4<f32>, 2>,
};

@group(0) @binding(0) var src: texture_2d<f32>;
@group(0) @binding(1) var samp: sampler;
@group(0) @binding(2) var<uniform> p: Params;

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

// Une passe 1D.
@fragment
fn fs_blur(in: VsOut) -> @location(0) vec4<f32> {
    let dir = vec2<f32>(p.v[0].x, p.v[0].y) * p.size.zw;
    let sigma = max(p.v[0].z, 1e-3);
    let step = p.v[0].w;
    let half_taps = i32(p.v[1].x);
    var sum = vec4<f32>(0.0);
    var weights = 0.0;
    for (var i = -half_taps; i <= half_taps; i = i + 1) {
        let d = f32(i) * step;
        let w = exp(-0.5 * d * d / (sigma * sigma));
        sum = sum + sample_at(in.uv + dir * d) * w;
        weights = weights + w;
    }
    return sum / weights;
}
