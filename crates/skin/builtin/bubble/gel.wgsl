// The dialogue's jelly laid over a component's own colour: deeper pink where
// the slab is thin, light gathered at the far side, one soft highlight at the
// upper left. The middle stays plain for the text.
fn rect(p: vec2<f32>, b: vec2<f32>, r: f32) -> f32 {
    let q = abs(p) - b + r; return length(max(q, vec2(0.))) + min(max(q.x, q.y), 0.) - r;
}
// Straight alpha over what is already in "b".
fn over(b: vec4<f32>, c: vec3<f32>, a: f32) -> vec4<f32> {
    let o = a + b.a*(1. - a);
    return vec4((c*a + b.rgb*b.a*(1. - a))/max(o, .0001), o);
}
fn effect(i: EffectInput) -> vec4<f32> {
    let p = i.uv*i.size; let s = i.size; let half = s*.5;
    let in = max(-rect(p - half, half, 16.) - 2., 0.);
    let toward = clamp((p.x - half.x)/half.y*.25 + (i.uv.y - .42)*1.7, 0., 1.);
    var o = vec4(i.accent.rgb, exp(-in*.24)*(.20 + .20*toward));
    let pool = (in - 6.5)/4.;
    o = over(o, vec3(1., .95, .95), exp(-pool*pool)*toward*.75);
    let run = 1. - smoothstep(4., min(120., half.x), p.x - 16.);
    let fall = 1. - smoothstep(0., min(26., half.y*.7), p.y - 14.);
    let g = abs(in - 4.6) - mix(.3, 1.4, run*fall);
    return over(o, vec3(1.), (1. - smoothstep(-.8, 1., g))*sqrt(run)*fall*.95);
}
