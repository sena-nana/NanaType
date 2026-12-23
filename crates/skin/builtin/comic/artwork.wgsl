// Comic: a newsprint panel in two plates. The ink line swells toward the lower
// right, the yellow plate sits a pixel off the black one, and both screens run
// at 45 degrees with dots that grow with the tone. The reading area is bare
// paper. Static. Logical pixels throughout; linear, straight alpha out.
// params0.x: 0 main panel, 1 portrait, 2 compact, 3 single line.
// params0.y: 1 leaves the screens out.
fn aa(d: f32) -> f32 { return 1. - smoothstep(-.65, .65, d); }
fn hash(p: vec2<f32>) -> f32 {
    var q = fract(p * vec2(.1031, .1030));
    q += dot(q, q.yx + 33.33);
    return fract((q.x + q.y) * q.x);
}
fn noise(p: vec2<f32>) -> f32 {
    let i = floor(p); let f = p - i; let u = f*f*(3. - 2.*f);
    return mix(mix(hash(i), hash(i + vec2(1.,0.)), u.x),
        mix(hash(i + vec2(0.,1.)), hash(i + vec2(1.,1.)), u.x), u.y);
}
fn rect(p: vec2<f32>, b: vec2<f32>, r: f32) -> f32 {
    let q = abs(p) - b + r; return length(max(q, vec2(0.))) + min(max(q.x, q.y), 0.) - r;
}
// Signed distance to the line a-b; negative on its left.
fn side(p: vec2<f32>, a: vec2<f32>, b: vec2<f32>) -> f32 {
    let e = normalize(b - a); return (p.x - a.x)*e.y - (p.y - a.y)*e.x;
}
// Panel with gently bowed edges, plus the tail when it has one.
fn panel(p: vec2<f32>, lo: vec2<f32>, hi: vec2<f32>, tail: bool) -> f32 {
    let h = max((hi - lo)*.5, vec2(4.)); let q = p - (lo + hi)*.5;
    let k = clamp(q/h, vec2(-1.), vec2(1.)); let e = 1. - k*k; let n = abs(q)/h;
    let bow = 1.8*e.x*smoothstep(.5, 1., n.y) + 1.2*e.y*smoothstep(.7, 1., n.x);
    let d = rect(q, h - vec2(2.), min(9., min(h.x, h.y) - 2.)) - bow;
    // Two edges meeting at the tip; the mouth opens inside the panel so no
    // line crosses it.
    let tip = vec2(lo.x + 78., hi.y + 26.);
    let t = max(max(side(p, tip, vec2(lo.x + 94., hi.y - 4.)), side(p, vec2(lo.x + 150., hi.y - 4.), tip)), hi.y - 24. - p.y);
    return select(d, min(d, t), tail);
}
// Halftone at 45 degrees: a dot whose area follows the tone.
fn screen(p: vec2<f32>, tone: f32) -> f32 {
    let q = vec2(p.x + p.y, p.y - p.x)*.70710678/6.;
    let r = 3.6*sqrt(clamp(tone, 0., 1.));
    return aa(length(fract(q) - .5)*6. - r)*smoothstep(.35, .9, r);
}
// A brush flick, thick end at a, that splits as it dries.
fn flick(p: vec2<f32>, a: vec2<f32>, len: f32, dy: f32, w: f32) -> f32 {
    let x = (p.x - a.x)/len; let y = p.y - a.y - dy*x;
    let dry = smoothstep(.45, .9, x)*step(abs(y + .25*w), .28)*.6;
    return aa(abs(y) - w*(1. - x)*(1. - .35*x))*step(0., x)*step(x, 1.)*(1. - dry);
}
fn effect(i: EffectInput) -> vec4<f32> {
    let p = i.uv*i.size; let s = i.size; let kind = i.params0.x;
    let main = kind < .5; let single = kind > 2.5;
    var lo = vec2(3.); var hi = s - vec2(9.); var off = vec2(6.);
    if (main) { lo = vec2(4., 2.); hi = s - vec2(64., 36.); off = vec2(8.); }
    if (single) { lo = vec2(2.); hi = s - vec2(6.); off = vec2(4.); }
    let ink = i.border.rgb; let yellow = i.accent.rgb;
    // The pen wanders a little along the edge.
    let hand = noise(p*.045) - .5;
    let d = panel(p, lo, hi, main) + .5*hand;
    let drop = panel(p - off, lo, hi, main);
    let v = (p - (lo + hi)*.5)/(hi - lo);
    let heavy = clamp(dot(v/max(length(v), .01), vec2(.6, .8)), 0., 1.);
    let w = select(2.4, 2., single) + select(3.2, 1.8, single)*heavy + 1.1*hand;
    // Newsprint: warm, with a few fibres.
    let pulp = noise(p*vec2(.12, .7)) + noise(p*vec2(.9, .33)) - 1.;
    var c = vec3(1., .993, .975)*(1. + .012*pulp);
    if (i.params0.y < .5) {
        let far = max(hi - p, vec2(0.)); let near = max(p - lo, vec2(0.));
        // Tone gathers in the lower right corner, along the two edges.
        let t = max(0., 1. - length(far/vec2(150., 104.)));
        let u = max(0., 1. - length(near/vec2(40., 74.)));
        c = mix(c, yellow, screen(p + vec2(1.5, 1.1), t*1.05));
        c = mix(c, ink, max(screen(p, (t - .42)*.85), screen(p, u*.42)));
    }
    c = mix(ink, c, aa(d + w));
    // The yellow plate shows past the ink on the lit side.
    let slip = aa(panel(p + vec2(1.5, 1.3), lo, hi, main));
    let shape = max(aa(d), aa(drop));
    var a = max(shape, slip);
    c = mix(yellow, mix(ink, c, aa(d)), shape/max(a, .001));
    if (main) {
        let x = s.x - 50.; let y = (hi.y - lo.y)/150.;
        var f = flick(p, vec2(x, 20.*y), 38., -9., 2.5);
        f = max(f, flick(p, vec2(x + 3., 39.*y), 21., -3.6, 1.5));
        f = max(f, flick(p, vec2(x, 56.*y), 45., -5., 2.8));
        f = max(f, flick(p, vec2(x + 5., 75.*y), 17., -.6, 1.3));
        f = max(f, flick(p, vec2(x, 92.*y), 42., 3., 2.5));
        f = max(f, flick(p, vec2(x + 3., 111.*y), 24., 3.8, 1.7));
        f = max(f, flick(p, vec2(x, 129.*y), 36., 9., 2.6));
        f *= 1. - a;
        c = mix(c, ink, f/max(a + f, .001)); a += f;
    }
    return vec4(c, a);
}
