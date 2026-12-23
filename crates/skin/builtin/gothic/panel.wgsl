// The cathedral front without its windows, for narrow, short, portrait and
// single-line layouts. params0.z: compact, with a socket for the rose.
// params0.w: the single-line pill. Static.
const LEAD = vec3(.0065, .0033, .0078);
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
fn pewter(x: f32, g: vec2<f32>) -> vec3<f32> {
    let t = clamp(x, -1., 1.);
    let lit = max(dot(g, vec2(-.42, -.70))*t + .578*sqrt(1. - t*t), 0.);
    let hot = lit*lit*lit*lit;
    return mix(vec3(.050, .050, .075), vec3(.56, .56, .60), lit) + vec3(.42, .40, .36)*hot*hot;
}
fn plate(p: vec2<f32>, c: vec2<f32>, h: vec2<f32>, cut: f32) -> vec3<f32> {
    let v = p - c; let q = abs(v) - h; let sg = select(vec2(-1.), vec2(1.), v > vec2(0.));
    var o = select(vec3(q.y, 0., sg.y), vec3(q.x, sg.x, 0.), q.x > q.y);
    let e = (q.x + q.y + cut)*.7071;
    if (e > o.x) { o = vec3(e, sg*.7071); }
    return o;
}
fn effect(i: EffectInput) -> vec4<f32> {
    let p = i.uv*i.size; let s = i.size;
    let single = i.params0.w > .5; let compact = i.params0.z > .5 && !single;
    // The box's top and side margins, corner cut and moulding width.
    let top = select(select(5., 15., compact), 4., single);
    let side = select(9., 4., single);
    let cut = select(6., 7., single); let bar = select(2., 1.4, single);
    let mid = vec2(s.x*.5, (top + s.y - side)*.5);
    let half = vec2(s.x*.5 - side, (s.y - side - top)*.5);
    let d = plate(p, mid, half, cut);
    let nap = noise(p*vec2(.013, .021));
    var c = mix(vec3(.0230, .0050, .0125), vec3(.0070, .0034, .0084), clamp(p.y/s.y, 0., 1.));
    c *= .82 + .32*nap + .08*hash(floor(p*1.5));
    let crown = max(0., 1. - length((p - vec2(s.x*.5, top))/vec2(100., 44.)));
    c += vec3(.026, .074, .400)*crown*crown*.20;
    c *= 1. - .5*smoothstep(-12., -3., d.x);
    c = mix(c, i.border.rgb, (1. - smoothstep(.1, 1.1, abs(d.x + 3. + 2.*bar)))*.24);
    c = mix(c, pewter((d.x + bar - 1.)/bar, d.yz), aa(abs(d.x + bar - 1.) - bar));
    var alpha = aa(d.x - 1.);
    if (compact) {
        let rv = p - vec2(s.x*.5, 17.); let rl = length(rv);
        c = mix(c, LEAD, aa(rl - 9.5));
        c = mix(c, pewter((rl - 10.5)/1.6, rv/max(rl, .01)), aa(abs(rl - 10.5) - 1.4));
        alpha = max(alpha, aa(rl - 11.9));
    }
    let sh = .34*(1. - smoothstep(-2., 6., plate(p - vec2(0., 2.5), mid, half, cut).x));
    let total = alpha + (1. - alpha)*sh;
    return vec4(c*alpha/max(total, 1e-4) + (hash(p) - .5)/510., total);
}
