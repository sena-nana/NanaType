// The message log's tank: a waterline under the lid, shafts of light, and
// caustics settling on the floor. Static.
fn aa(d: f32, w: f32) -> f32 { return 1. - smoothstep(w - .5, w + .5, d); }
// Straight alpha over what is already in "b".
fn over(b: vec4<f32>, c: vec3<f32>, a: f32) -> vec4<f32> {
    let o = a + b.a*(1. - a);
    return vec4((c*a + b.rgb*b.a*(1. - a))/max(o, .0001), o);
}
// Distance to the nearest fold of a slow standing wave.
fn fold(p: vec2<f32>) -> f32 {
    return abs(sin(p.x + 1.3*sin(p.y*.83 + 1.1)) + cos(p.y*1.21 + 1.2*cos(p.x*.71)));
}
fn effect(i: EffectInput) -> vec4<f32> {
    let p = i.uv*i.size; let s = i.size;
    let foam = vec3(.68, .95, .90); let teal = i.accent.rgb;
    let y = 6. + 1.5*sin(p.x*.062) + .8*sin(p.x*.029 + 1.7);
    let d = p.y - y; let under = step(0., d);
    // Bright water below the surface, darkening with depth.
    var o = vec4(teal, under*(.075*exp(-max(d, 0.)*.0065) + .12*exp(-max(d, 0.)*.05)));
    o = over(o, vec3(.0006, .0085, .0125), under*.55*smoothstep(.45, 1., i.uv.y));
    let u = p.x - d*.42;
    let beam = .5 + .27*sin(u*.026 + .6) + .23*sin(u*.061 + 2.3);
    o = over(o, foam, under*smoothstep(.42, 1., beam)*exp(-max(d, 0.)*.0045)*.075);
    // The floor lies flat, so its caustics are squeezed and brighten downward.
    let rise = max(s.y - p.y, 0.);
    let near = 1. - smoothstep(0., min(150., s.y*.34), rise);
    let net = fold(vec2(p.x*.055, 150./(rise*.16 + 8.) + p.x*.006));
    o = over(o, foam, (1. - smoothstep(.0, .34, net))*near*near*.10);
    o = over(o, foam, (1. - under)*.10);
    return over(o, foam, aa(abs(d), .7)*.85);
}
