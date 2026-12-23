// The letterbox's mask on a component or the message log: fine grain, light
// falling from the wire at the top, and the wire itself 5px inside the edge.
// params0.x: 1 the log, which runs past its lower edge and has no second wire.
fn hash(p: vec2<f32>) -> f32 {
    var q = fract(p * vec2(.1031, .1030));
    q += dot(q, q.yx + 33.33);
    return fract((q.x + q.y) * q.x);
}
// Straight alpha over what is already in "b".
fn over(b: vec4<f32>, c: vec3<f32>, a: f32) -> vec4<f32> {
    let o = a + b.a*(1. - a);
    return vec4((c*a + b.rgb*b.a*(1. - a))/max(o, .0001), o);
}
fn effect(i: EffectInput) -> vec4<f32> {
    let p = i.uv*i.size; let s = i.size;
    let u = i.uv.x*2. - 1.;
    let ends = clamp((.94 - abs(u))/.34, 0., 1.); let taper = ends*ends*(3. - 2.*ends);
    let glint = .74 + .26*cos((i.uv.x - .24)*9.4);
    let silver = vec3(.86, .89, 1.);
    let fall = max(p.y - 5., 0.);
    var o = vec4(silver, .004*hash(p) + .016*taper*glint*exp(-fall*.040) + .006*exp(-fall*.008));
    o = over(o, vec3(.001, .001, .0014), .34*smoothstep(.55, 1., abs(u))*smoothstep(0., 1., i.uv.y));
    let up = p.y - 5.; let low = s.y - 5. - p.y;
    let y = select(up, min(up, low), i.params0.x < .5);
    let k = clamp(clamp(1.05 - abs(y - .5), 0., 1.) + .30*clamp(1.05 - abs(y - 1.5), 0., 1.), 0., 1.);
    return over(o, silver, k*taper*mix(.55, .90, glint));
}
