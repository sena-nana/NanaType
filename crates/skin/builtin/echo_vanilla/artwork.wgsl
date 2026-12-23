// Echo's sheet: plain white with one grey rule along the top edge. Static.
fn aa(d: f32) -> f32 { return 1. - smoothstep(-.65, .65, d); }
fn effect(i: EffectInput) -> vec4<f32> {
    let p = i.uv*i.size; let q = abs(p - i.size*.5) - i.size*.5;
    return vec4(mix(i.base.rgb, i.border.rgb, aa(p.y - 1.5)), aa(max(q.x, q.y)));
}
