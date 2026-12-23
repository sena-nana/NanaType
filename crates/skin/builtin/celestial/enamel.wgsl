// The dialogue's enamel laid over a component's own colour: kiln clouds, a
// gloss under the top edge, shade gathering at the brass, and the graduations
// of an astrolabe's limb around the board. The middle stays plain for the text.
fn hash(p: vec2<f32>) -> f32 {
    var q = fract(p * vec2(.1031, .1030));
    q += dot(q, q.yx + 33.33);
    return fract((q.x + q.y) * q.x);
}
fn noise(p: vec2<f32>) -> f32 {
    let i = floor(p); let f = p - i; let u = f*f*(3. - 2.*f);
    return mix(mix(hash(i), hash(i + vec2(1.,0.)), u.x),
        mix(hash(i + vec2(0.,1.)), hash(i + vec2(1.,1.)), u.x), u.y);
}
// Straight alpha over what is already in "b".
fn over(b: vec4<f32>, c: vec3<f32>, a: f32) -> vec4<f32> {
    let o = a + b.a*(1. - a);
    return vec4((c*a + b.rgb*b.a*(1. - a))/max(o, .0001), o);
}
fn mark(x: f32, step: f32, w: f32) -> f32 {
    return 1. - smoothstep(w - .5, w + .5, abs(fract(x/step + .5) - .5)*step);
}
fn effect(i: EffectInput) -> vec4<f32> {
    let p = i.uv*i.size; let s = i.size; let q = min(p, s - p); let gold = i.accent.rgb;
    let across = q.y < q.x; let e = min(q.x, q.y);
    let run = select(p.y - s.y*.5, p.x - s.x*.5, across);
    let cloud = noise(p*vec2(.009, .013))*.7 + noise(p.yx*vec2(.027, .021) + 7.)*.3;
    var o = vec4(vec3(.016, .019, .088), .22 + .42*cloud);
    o = over(o, vec3(.003, .003, .010), .50*(1. - smoothstep(4., 24., e)));
    o = over(o, vec3(.42, .46, .80), .10*(1. - smoothstep(5., min(26., s.y*.4), p.y))*(1. - i.uv.x*.7));
    // The corners stay clear: ticks of two edges would cross there.
    let open = smoothstep(12., 15., max(q.x, q.y))*smoothstep(1.8, 2.4, e);
    let tick = max(mark(run, 5., .2)*(1. - smoothstep(4., 4.6, e))*.42, mark(run, 25., .4)*(1. - smoothstep(5.2, 5.8, e))*.9);
    return over(o, gold*1.25, tick*open);
}
