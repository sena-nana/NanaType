// Pixel: a four-green handheld screen. Every shade on it is one of the four,
// every edge sits on a whole pixel, and tone between shades is an ordered
// dither. Static: the charge meter is battery.wgsl.
const DARK = vec3(.00478, .03955, .00478);
const MID = vec3(.02956, .12214, .02956);
const LIGHT = vec3(.25818, .41254, .00478);
const SCREEN = vec3(.32778, .50289, .00478);
fn inbox(p: vec2<f32>, a: vec2<f32>, b: vec2<f32>) -> f32 {
    return step(a.x, p.x)*step(p.x, b.x)*step(a.y, p.y)*step(p.y, b.y);
}
// A rectangle with 4px square notches cut from each corner.
fn notched(p: vec2<f32>, a: vec2<f32>, b: vec2<f32>) -> f32 {
    let cx = 1. - step(a.x + 4., p.x)*step(p.x, b.x - 4.);
    let cy = 1. - step(a.y + 4., p.y)*step(p.y, b.y - 4.);
    return inbox(p, a, b)*(1. - cx*cy);
}
// 4x4 ordered threshold, 0 to 1.
fn bayer(c: vec2<f32>) -> f32 {
    let a = floor(fract(c*.5)*2.); let b = floor(fract(floor(c*.5)*.5)*2.);
    let lo = a.x*2. + a.y*3. - a.x*a.y*4.; let hi = b.x*2. + b.y*3. - b.x*b.y*4.;
    return (lo*4. + hi + .5)/16.;
}
// The two corner marks that frame the glass.
fn marks(p: vec2<f32>, s: vec2<f32>, m: vec3<f32>) -> f32 {
    let a = vec2(s.x - p.x - m.x, p.y - m.y); let b = vec2(p.x - m.y, s.y - p.y - m.x);
    let l = vec2(m.z); let t = vec2(2.);
    return max(max(inbox(a, vec2(0.), vec2(l.x, t.y)), inbox(a, vec2(0.), vec2(t.x, l.y))),
        max(inbox(b, vec2(0.), vec2(l.x, t.y)), inbox(b, vec2(0.), vec2(t.x, l.y))));
}
fn effect(i: EffectInput) -> vec4<f32> {
    let p = i.uv*i.size; let s = i.size;
    // params0.x: 1 portrait, 2 compact, 3 single line; params0.y: no corner
    // marks, where text reaches the edge of the glass.
    let single = i.params0.x > 2.5;
    let b1 = select(4., 3., single); let b2 = select(10., 7., single); let b3 = b2 + 2.;
    var c = mix(DARK, LIGHT, notched(p, vec2(b1), s - vec2(b1)));
    // The glass, set back from the bezel by a 2px shadow above and to the left.
    c = mix(c, MID, inbox(p, vec2(b2), s - vec2(b2)));
    let glass = inbox(p, vec2(b3), s - vec2(b2));
    let g = p - vec2(b3); let far = s - vec2(b2) - p;
    // Where four cells meet the panel shows through; toward the edge of the
    // glass whole cells go a shade down, and dark ink above drags a ghost.
    let q = floor(g);
    let joint = step(2.5, q.x - 4.*floor(q.x*.25))*step(2.5, q.y - 4.*floor(q.y*.25));
    let near = min(min(g.x, g.y), min(far.x, far.y));
    let reach = select(11., 6., i.params0.x > .5);
    let fade = max(1. - near/reach, 0.);
    let sunk = step(bayer(floor(g*.5)) + .06, fade*.95);
    let m = select(vec3(14., 16., 10.), vec3(9., 11., 6.), single);
    // On a low plate the lower mark would stand in the text column.
    let clear = single || s.y > 110. || p.y < s.y*.5;
    let show = glass*step(i.params0.y, .5)*select(0., 1., clear);
    let ghost = show*marks(p - vec2(2., 2.), s, m);
    c = mix(c, SCREEN, glass);
    c = mix(c, LIGHT, max(glass*max(joint, sunk), ghost));
    c = mix(c, MID, show*marks(p, s, m));
    // The drop shadow outside stops at the plate's own rectangle, so the lower
    // right notch is filled with it here.
    let foot = step(s.x - 4., p.x)*step(s.y - 4., p.y);
    return vec4(c*(1. - foot) + DARK*foot, max(notched(p, vec2(0.), s), foot));
}
