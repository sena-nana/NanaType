// The countdown's blossom. One petal is drawn five times round the stamens;
// as the time runs out they come off one by one and lie below. Static between
// steps. "sample0" is a petal pointing up, "sample1" the stamens.
fn over(b: vec4<f32>, c: vec4<f32>) -> vec4<f32> {
    let o = c.a + b.a*(1. - c.a);
    return vec4((c.rgb*c.a + b.rgb*b.a*(1. - c.a))/max(o, 1e-4), o);
}
// Petal with its stem at "c", length "r", turned by "a", seen "open" wide.
fn petal(p: vec2<f32>, c: vec2<f32>, r: f32, a: f32, open: f32) -> vec4<f32> {
    let d = (p - c)/r; let q = vec2(cos(a)*d.x + sin(a)*d.y, cos(a)*d.y - sin(a)*d.x);
    let uv = (vec2(q.x/open, q.y) + vec2(1., 1.1))/vec2(2., 1.3);
    return sample0(uv)*vec4(1., 1., 1., step(max(abs(uv.x - .5), abs(uv.y - .5)), .5));
}
// Petal "f" on the blossom, or lying below it once its time has passed.
fn stage(b: vec4<f32>, p: vec2<f32>, t: f32, f: f32) -> vec4<f32> {
    let at = f*.19; let on = smoothstep(at, at + .045, t);
    // Coming loose: it slips down and turns a little as it goes.
    let c = petal(p, vec2(80., 64.) + (1. - on)*vec2(-8., 22.), 56., -.14 + f*1.2566 + (1. - on)*.7, .8);
    let g = vec2(14. + fract(f*.618)*112., 134. + fract(f*.381 + .2)*22.);
    let lie = petal(p, g, 16. + 3.*fract(f*.77), 4.4 + f*2.1, .62);
    return over(over(b, c*vec4(1., 1., 1., on)), lie*vec4(1., 1., 1., (1. - on)*step(.5, f)));
}
fn effect(i: EffectInput) -> vec4<f32> {
    // Drawn on a 144 x 166 sheet, whatever size it is shown at.
    let k = min(i.size.x/144., i.size.y/166.);
    let p = (i.uv*i.size - i.size*.5)/k + vec2(72., 83.);
    var o = stage(vec4(0.), p, i.progress, 0.);
    o = stage(o, p, i.progress, 1.); o = stage(o, p, i.progress, 2.);
    o = stage(o, p, i.progress, 3.); o = stage(o, p, i.progress, 4.);
    let uv = (p - vec2(80., 64.))/50.4 + .5;
    return over(o, sample1(uv)*vec4(1., 1., 1., step(max(abs(uv.x - .5), abs(uv.y - .5)), .5)));
}
