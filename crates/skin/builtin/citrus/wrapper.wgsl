// Waxed soda wrapper over a component's own cream: striped twill in the mint
// rim, a leaning reflection, and light through the fruit in the lower right
// corner. The middle stays plain for the text.
fn aa(d: f32, w: f32) -> f32 { return 1. - smoothstep(w - .5, w + .5, d); }
// Straight alpha over what is already in "b".
fn over(b: vec4<f32>, c: vec3<f32>, a: f32) -> vec4<f32> {
    let o = a + b.a*(1. - a);
    return vec4((c*a + b.rgb*b.a*(1. - a))/max(o, .0001), o);
}
fn stripe(p: vec2<f32>, pitch: f32, w: f32) -> f32 {
    return aa(abs(fract((p.x + p.y)/pitch) - .5)*pitch*.707, w);
}
fn effect(i: EffectInput) -> vec4<f32> {
    let p = i.uv*i.size; let s = i.size; let white = vec3(1., .98, .885);
    let q = min(p, s - p); let r = 9.; let k = max(vec2(r) - q, vec2(0.));
    let inset = select(min(q.x, q.y), r - length(k), q.x < r && q.y < r);
    let sheet = smoothstep(5., 6., inset);
    // Half a slice's glow with its segments, soft as if through paper.
    let v = p - s + vec2(4.); let rad = min(92., s.y*.8); let l = length(v)/rad;
    let seg = abs(fract(atan2(v.y, v.x)*2.0371833) - .5);
    let flesh = (1. - smoothstep(.55, 1., l))*smoothstep(.02, .22, .5 - seg + .12*(1. - l));
    var o = vec4(vec3(1., .46, .03), sheet*(flesh*.17 + .10*max(0., 1. - l*.75)));
    o = over(o, vec3(.95, .70, .28), sheet*stripe(p, 26., 4.6)*.055);
    let lean = p.x + p.y*.5 - min(s.x*.16, 70.);
    let gloss = max(1. - smoothstep(8., 26., abs(lean)), .7*(1. - smoothstep(2., 8., abs(lean - 42.))));
    o = over(o, vec3(1.), sheet*gloss*.42);
    // The rim's own shade falls on the paper just inside it.
    o = over(o, vec3(.42, .24, .05), sheet*(1. - smoothstep(5., 11., inset))*.14);
    let ring = (1. - smoothstep(4.5, 5.5, inset))*smoothstep(.6, 1.4, inset);
    o = over(o, vec3(.045, .27, .18), ring*.30*smoothstep(1.5, 5., inset));
    return over(o, white, stripe(p, 10., 1.7)*ring*.8);
}
