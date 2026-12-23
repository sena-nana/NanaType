// Echo's white bubble in its grey keyline. The hard shadow is the box's own
// (radius 20), painted only outside the box, so the keyline runs out to the
// box edge and leaves no ring of the window between them. Static.
fn aa(d: f32) -> f32 { return 1. - smoothstep(-.65, .65, d); }
fn effect(i: EffectInput) -> vec4<f32> {
    let s = i.size; let r = min(20., min(s.x, s.y)*.5);
    let q = abs(i.uv*s - s*.5) - s*.5 + r;
    let d = length(max(q, vec2(0.))) + min(max(q.x, q.y), 0.) - r;
    return vec4(mix(i.border.rgb, i.base.rgb, aa(d + 5.)), aa(d - .65));
}
