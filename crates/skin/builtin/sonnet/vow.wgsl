// The last line of the verse, lit as far as the total has come. Still between
// steps; what leaves the letters is dust.wgsl. The lettering is a mask, drawn at
// twice its size in logical pixels.
const GOLD = vec3<f32>(1., .765, .407);
const PAPER = vec3<f32>(1., .94, .82);
fn hash(p: vec2<f32>) -> f32 {
    var q = fract(p*vec2(.1031, .1030)); q += dot(q, q.yx + 33.33);
    return fract((q.x + q.y)*q.x);
}
fn over(b: vec4<f32>, c: vec3<f32>, a: f32) -> vec4<f32> {
    let o = a + b.a*(1. - a); return vec4((c*a + b.rgb*b.a*(1. - a))/max(o, .0001), o);
}
fn vow(p: vec2<f32>) -> f32 {
    return sample0(clamp(p/vec2(408., 48.), vec2(0.), vec2(1.))).a*step(p.x, 408.)*step(0., p.y)*step(p.y, 48.);
}
fn effect(i: EffectInput) -> vec4<f32> {
    let p = i.uv*i.size; let grain = hash(floor(p*1.25) + 9.);
    let q = p - vec2(0., i.size.y - 48.); let f = 7. + 392.*i.progress;
    let ink = vow(q); let shade = vow(q - vec2(0., 1.2));
    let lit = 1. - smoothstep(f - 5., f + 5., q.x + (grain - .5)*7.);
    let fresh = lit*smoothstep(f - 90., f, q.x);
    var o = vec4(.010, .006, .003, shade*.55);
    o = over(o, mix(PAPER, GOLD, lit*.75), ink*mix(.58, 1., lit));
    o = over(o, vec3(1., .93, .74), ink*fresh*.55);
    let spot = max(0., 1. - length((q - vec2(f, 25.))*vec2(1., .8))/13.);
    return over(o, GOLD, spot*spot*.75*step(.002, i.progress));
}
