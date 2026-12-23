// Ben-Day dots at 45 degrees for the progress track, heavier toward the
// lower edge.
fn effect(i: EffectInput) -> vec4<f32> {
    let p = i.uv*i.size; let pitch = clamp(i.size.y*.4, 2.6, 4.4);
    let q = vec2(p.x + p.y, p.y - p.x)*.70710678/pitch;
    let d = length(fract(q) - .5)*pitch;
    let r = mix(.16, .40, i.uv.y)*pitch;
    return vec4(i.border.rgb, (1. - smoothstep(r - .5, r + .5, d))*.5);
}
