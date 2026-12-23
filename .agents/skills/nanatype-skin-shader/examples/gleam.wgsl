// One soft gleam that crosses the part once per loop; clear everywhere else.
// Meant for a small part or as the only moving layer above a still one.
fn effect(i: EffectInput) -> vec4<f32> {
    let p = i.uv*i.size;
    // The band starts and ends outside the part, so the loop has no seam.
    let span = i.size.x + i.size.y*.5 + 80.;
    let x = p.x + p.y*.5 + 40. - i.phase*span;
    let k = clamp(1. - abs(x)/40., 0., 1.);
    return vec4(i.accent.rgb, k*k*(3. - 2.*k)*.35);
}
