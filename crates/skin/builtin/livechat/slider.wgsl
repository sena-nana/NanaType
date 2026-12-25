// A seek bar being dragged, with how far it has got in a bubble over the knob.
// digits.webp holds 0 to 9 and % in cells 12 wide. Static.
const BLUE = vec3(.0168, .418, .783);
fn aa(d: f32) -> f32 { return clamp(.5 - d, 0., 1.); }
fn slab(p: vec2<f32>, b: vec2<f32>, r: f32) -> f32 {
    let q = abs(p) - b + r; return length(max(q, vec2(0.))) + min(max(q.x, q.y), 0.) - r;
}
fn effect(i: EffectInput) -> vec4<f32> {
    let p = i.uv*i.size; let s = i.size; let x = clamp(i.progress*s.x, 9., s.x - 9.); let y = s.y - 11.;
    let track = slab(p - vec2(s.x*.5, y), vec2(s.x*.5, 3.), 3.); let d = p - vec2(x, y); let r = length(d);
    var c = mix(vec3(.716, .814, .880), BLUE, step(p.x, x)); var a = aa(track);
    let shade = exp(-max(length(d - vec2(0., 1.5)) - 8., 0.)*.5)*.28*(1. - aa(r - 9.));
    c = mix(c, vec3(.014, .023, .037), shade); a = max(a, shade);
    c = mix(c, vec3(1.), aa(r - 9.)); a = max(a, aa(r - 9.)); c = mix(c, BLUE, aa(r - 4.5));
    let bx = clamp(x, 21., s.x - 21.); let q = p - vec2(bx, 11.5);
    let tail = max(-(p.y - 21.), (abs(d.x) + (p.y - 27.))*.7071); let bubble = min(slab(q, vec2(21., 10.5), 6.), tail);
    c = mix(c, vec3(.0137, .0232, .0369), aa(bubble)); a = max(a, aa(bubble));
    let n = floor(i.progress*100. + .5); let long = 1. + step(9.5, n) + step(99.5, n);
    let lx = q.x + (long*7.4 + 11.)*.5; let k = min(floor(lx/7.4), long);
    let digit = floor(n/pow(10., long - 1. - k) + .001); let cell = select(digit - floor(digit*.1)*10., 10., k > long - .5);
    let off = lx - k*7.4; let on = step(0., lx)*step(off, select(7.4, 11.8, k > long - .5))*step(abs(q.y), 7.9);
    let ink = sample0(clamp(vec2((cell*12. + .5 + off)/132., (q.y + 8.)/16.), vec2(0.), vec2(1.))).a*on;
    return vec4(mix(c, vec3(1.), ink), a);
}
