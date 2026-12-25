// A meter set in block characters. Static.
// Straight alpha over what is already in "b".
fn over(b: vec4<f32>, c: vec3<f32>, a: f32) -> vec4<f32> {
    let o = a + b.a*(1. - a);
    return vec4((c*a + b.rgb*b.a*(1. - a))/max(o, .0001), o);
}
fn effect(i: EffectInput) -> vec4<f32> {
    let p = i.uv*i.size; let s = i.size; let dark = vec3(.0020, .0014, .0008);
    let pitch = clamp(s.y*.8, 5., 8.);
    let x = fract(p.x/pitch)*pitch;
    return over(vec4(vec3(1., .86, .52), .20*step(p.y, 1.)), dark, step(x, 1.2));
}
