// The message window's silver and enamel on a component, on the same 2px grid.
// The dark outline is the part's own shadow; the corner cell joins it.
fn rgb(r: f32, g: f32, b: f32) -> vec3<f32> { return pow(vec3(r, g, b)/255., vec3(2.2)); }
fn bayer(c: vec2<f32>) -> f32 {
    let a = floor(fract(c*.5)*2.); let b = floor(fract(floor(c*.5)*.5)*2.);
    let lo = a.x*2. + a.y*3. - a.x*a.y*4.; let hi = b.x*2. + b.y*3. - b.x*b.y*4.;
    return (lo*4. + hi + .5)/16. - .5;
}
fn effect(i: EffectInput) -> vec4<f32> {
    let p = i.uv*i.size; let s = i.size;
    let far = p > s*.5; let k = floor(min(p, s - p)*.5);
    let edge = min(k.x, k.y); let diag = k.x + k.y - 1.; let level = min(edge, diag);
    let away = select(select(far.y, far.x, k.x < k.y), far.x && far.y, diag < edge);
    let run = 1. - clamp((p.y - 6.)/max(s.y - 12., 1.), 0., 1.);
    let tone = clamp(floor(run*8. + .5 + bayer(floor(p*.5))*.95), 0., 8.)/8.;
    var o = mix(rgb(15., 27., 100.), rgb(46., 68., 194.), tone);
    o = select(o, rgb(10., 19., 78.), level < 3.);
    o = select(o, select(rgb(150., 166., 240.), rgb(74., 92., 196.), away), level < 2.);
    o = select(o, select(rgb(244., 247., 255.), rgb(178., 190., 230.), away), level < 1.);
    return vec4(select(o, rgb(5., 10., 51.), level < 0.), 1.);
}
