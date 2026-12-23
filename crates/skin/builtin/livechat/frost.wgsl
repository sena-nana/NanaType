// The dialogue's milk glass laid over a component's own colour: a breath of
// blue light inside the edge, strongest at the upper left, and a white bevel.
// Nothing reaches the middle.
fn effect(i: EffectInput) -> vec4<f32> {
    let p = i.uv*i.size; let s = i.size;
    let r = select(14., 4., p.x < s.x*.5 && p.y < s.y*.5);
    let q = abs(p - s*.5) - s*.5 + r;
    let in = max(r - length(max(q, vec2(0.))) - min(max(q.x, q.y), 0.), 0.);
    let lean = clamp(1. - i.uv.y*.55 - i.uv.x*.30, .30, 1.);
    let glow = (.20*exp(-in*.34) + .055*exp(-in*.085))*lean;
    let bevel = (1. - smoothstep(.2, 1.2, abs(in - 2.)))*.85*lean;
    let a = bevel + glow*(1. - bevel);
    return vec4(mix(i.accent.rgb, vec3(1.), bevel/max(a, 1e-4)), a);
}
