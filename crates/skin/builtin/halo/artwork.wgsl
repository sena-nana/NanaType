// Halo: a frosted capsule of white glass with two blue ones behind it. Where
// they show past the rim they are crisp; through the glass only a soft glow is
// left. Static. Logical pixels throughout; linear, straight alpha out.
// params0.x: corner radius. params0.y: 1 the full plate with the capsules.
fn hash(p: vec2<f32>) -> f32 {
    var q = fract(p * vec2(.1031, .1030));
    q += dot(q, q.yx + 33.33);
    return fract((q.x + q.y) * q.x);
}
fn aa(d: f32) -> f32 { return 1. - smoothstep(-.65, .65, d); }
fn rect(p: vec2<f32>, b: vec2<f32>, r: f32) -> f32 {
    let q = abs(p) - b + r; return length(max(q, vec2(0.))) + min(max(q.x, q.y), 0.) - r;
}
fn over(b: vec4<f32>, c: vec3<f32>, a: f32) -> vec4<f32> {
    let o = a + b.a*(1. - a);
    return vec4((c*a + b.rgb*b.a*(1. - a))/max(o, 1e-4), o);
}
// A solid blue capsule: lighter to the upper left, with a lit rim.
fn capsule(b: vec4<f32>, v: vec2<f32>, h: vec2<f32>) -> vec4<f32> {
    let d = rect(v, h, h.y); let t = clamp(.5 + .25*(v.x/h.x + v.y/h.y), 0., 1.);
    var c = mix(vec3(.266, .631, 1.), vec3(.016, .240, .720), t);
    c = mix(c, vec3(1.), (1. - smoothstep(0., 7., -d))*.38 + aa(abs(d + .8) - .6)*.6);
    return over(b, c, aa(d));
}
fn effect(i: EffectInput) -> vec4<f32> {
    let p = i.uv*i.size; let s = i.size; let full = i.params0.y > .5;
    let lo = select(vec2(1.), vec2(4., 22.), full);
    let hi = select(s - vec2(1., 3.), s - vec2(30., 20.), full);
    let half = (hi - lo)*.5; let v = p - (lo + hi)*.5; let r = min(i.params0.x, min(half.x, half.y));
    let edge = rect(v, half, r); let inside = aa(edge);

    var o = vec4(.02, .15, .38, (1. - smoothstep(-6., 13., rect(v - vec2(0., 6.), half, r)))*.22
        *smoothstep(0., 9., min(min(p.x, s.x - p.x), s.y - p.y)));
    var glow = 0.;
    if (full) {
        let a = p - hi + vec2(74., 32.); let ha = vec2(100., 46.);
        let b = p - vec2(hi.x - 40., lo.y + 5.); let hb = vec2(60., 27.);
        o = capsule(capsule(o, a, ha), b, hb);
        glow = max((1. - smoothstep(-20., 16., rect(a, ha, 46.)))*.62, (1. - smoothstep(-16., 14., rect(b, hb, 27.)))*.50);
    }
    o.a *= 1. - inside;

    // The pane: white, a breath of blue lower down, and the grain of the frost.
    let u = (p - lo)/(hi - lo);
    var c = mix(vec3(1.), vec3(.855, .925, .990), clamp(u.y*.9, 0., 1.));
    c = mix(c, vec3(.300, .640, 1.), glow);
    c += (hash(floor(p*1.5)) - .5)*(.03 + .08*glow);
    c = mix(c, vec3(1.), (1. - smoothstep(0., 13., -edge))*.55);
    c = mix(c, vec3(1.), aa(abs(edge + .9) - .7));
    let body = mix(.90, .97, max(glow, 1. - smoothstep(0., 8., -edge)));
    o = over(o, c, inside*body);
    return vec4(o.rgb + (hash(p) - .5)/510., o.a);
}
