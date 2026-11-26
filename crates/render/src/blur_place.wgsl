// Dernière étape d'un calque flouté : placement du résultat dans la composition, avec
// l'opacité et la teinte (fondus). Le quad déborde de la marge du calque graphique.

struct Place {
    transform: mat4x4<f32>,
    // Teinte (rgb linéaire, quantité).
    tint: vec4<f32>,
    // x = opacité, y et z = marge du quad (fractions du calque).
    misc: vec4<f32>,
};

@group(0) @binding(0) var place_tex: texture_2d<f32>;
@group(0) @binding(1) var place_samp: sampler;
@group(0) @binding(2) var<uniform> place: Place;

struct VsOut {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_place(@builtin(vertex_index) index: u32) -> VsOut {
    let corner = vec2<f32>(f32(index & 1u), f32(index >> 1u));
    let margin = place.misc.yz;
    let local = -margin + corner * (vec2<f32>(1.0) + 2.0 * margin);
    var out: VsOut;
    out.position = place.transform * vec4<f32>(local, 0.0, 1.0);
    out.uv = corner;
    return out;
}

@fragment
fn fs_place(in: VsOut) -> @location(0) vec4<f32> {
    let c = textureSample(place_tex, place_samp, in.uv) * place.misc.x;
    let tinted = mix(c.rgb, place.tint.rgb * c.a, place.tint.a);
    return vec4<f32>(tinted, c.a);
}
