// The handheld's panel under a component or the message log: cell joints, and
// a dither where the glass meets its frame. Nothing between the shades.
// params0.x: 1 the log, whose paler panel shows full cell lines.
fn bayer(c: vec2<f32>) -> f32 {
    let a = floor(fract(c*.5)*2.); let b = floor(fract(floor(c*.5)*.5)*2.);
    let lo = a.x*2. + a.y*3. - a.x*a.y*4.; let hi = b.x*2. + b.y*3. - b.x*b.y*4.;
    return (lo*4. + hi + .5)/16.;
}
fn effect(i: EffectInput) -> vec4<f32> {
    let p = i.uv*i.size; let log = i.params0.x > .5;
    let q = floor(p); let r = step(vec2(2.5), q - 4.*floor(q*.25));
    let e = min(p, i.size - p); let near = min(e.x, e.y) - 3.;
    let sunk = step(bayer(floor(p*.5)) + .06, max(1. - near/9., 0.)*.95);
    let shade = select(vec3(.25818, .41254, .00478), vec3(.4735, .6172, .2706), log);
    return vec4(shade, max(select(r.x*r.y, max(r.x, r.y), log), sunk));
}
