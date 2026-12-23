// CATHEDRAL FRONT: stained-glass lancets, a gable for the rose window, cast
// pewter over oxblood velvet. The rose's glass is its own small program
// (rose.wgsl); nothing here depends on time.
// Logical pixels throughout; linear, straight alpha out.
const RUBY = vec3(.450, .012, .070);
const SAPPHIRE = vec3(.026, .074, .400);
const EMERALD = vec3(.024, .263, .145);
const AMBER = vec3(.702, .330, .038);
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
// A half-round pewter bar: x across it (-1 to 1), g the way out. Lit from the
// upper left like every shadow in the skin.
fn pewter(x: f32, g: vec2<f32>) -> vec3<f32> {
    let t = clamp(x, -1., 1.);
    let lit = max(dot(g, vec2(-.42, -.70))*t + .578*sqrt(1. - t*t), 0.);
    let hot = lit*lit*lit*lit;
    return mix(vec3(.050, .050, .075), vec3(.56, .56, .60), lit) + vec3(.42, .40, .36)*hot*hot;
}
// Chamfered box: x the distance, yz the way out.
fn plate(p: vec2<f32>, c: vec2<f32>, h: vec2<f32>, cut: f32) -> vec3<f32> {
    let v = p - c; let q = abs(v) - h; let sg = select(vec2(-1.), vec2(1.), v > vec2(0.));
    var o = select(vec3(q.y, 0., sg.y), vec3(q.x, sg.x, 0.), q.x > q.y);
    let e = (q.x + q.y + cut)*.7071;
    if (e > o.x) { o = vec3(e, sg*.7071); }
    return o;
}
// Pointed arch on axis cx: two arcs of radius r centred c past the axis.
fn arch(q: vec2<f32>, cx: f32, hw: f32, spring: f32, c: f32, r: f32) -> vec3<f32> {
    let x = abs(q.x - cx); let sx = select(-1., 1., q.x > cx);
    if (q.y >= spring) { return vec3(x - hw, sx, 0.); }
    let v = vec2(x + c, q.y - spring); let l = length(v);
    return vec3(l - r, v.x*sx/l, v.y/l);
}
fn jewel(n: i32) -> vec3<f32> {
    if (n == 0) { return RUBY; }
    if (n == 1) { return SAPPHIRE; }
    if (n == 2) { return EMERALD; }
    return AMBER;
}
// One lancet in its own frame: origin at the window's top-left, 68 by 214.
fn lancet(q: vec2<f32>) -> vec4<f32> {
    let outer = arch(q, 34., 34., 44., 11.47, 45.47);
    let sb = abs(q - vec2(34., 210.5)) - vec2(38., 3.);
    let sill = max(sb.x, sb.y);
    if (min(max(outer.x, q.y - 214.), sill) > 3.4) { return vec4(0.); }
    // The reveal: stone falling away behind the frame.
    var c = mix(vec3(.004, .002, .006), vec3(.020, .013, .024), smoothstep(-7., -2., outer.x));
    let side = select(1., 0., q.x < 34.);
    let sub = arch(q, 22. + 24.*side, 12., 86., 20.04, 32.04);
    let sd = max(sub.x, q.y - 206.);
    let row = i32(clamp(floor((q.y - 64.)/22.), 0., 5.));
    var left = array<i32, 6>(0, 1, 3, 0, 2, 1);
    var right = array<i32, 6>(1, 0, 2, 1, 3, 0);
    // Hand-blown glass: streaks, seeds, and a thick dark rim at the lead.
    let streak = noise(q*vec2(.34, .07) + 9.*side);
    let ly = abs(fract((q.y - 86.)/22. + .5) - .5)*22.;
    let depth = min(-sd, select(ly, 11., q.y < 75. || q.y > 185.));
    let lt = length((q - vec2(22. + 24.*side, 118.))/vec2(18., 96.));
    var glass = jewel(select(left[row], right[row], side > .5));
    glass *= (.55 + .75*streak)*mix(.42, 1.15, smoothstep(0., 5., depth))*(1.35 - .75*smoothstep(.1, 1.1, lt));
    glass += glass*vec3(1.5, 1.35, 1.1)*(1. - smoothstep(0., .8, lt))*(.4 + .8*streak) + .035*(1. - smoothstep(0., .6, lt));
    let m = abs(vec2(fract(q.x/12.)*12. - 6., fract(q.y/16.)*16. - 8.));
    let quarry = abs((m.x/6. + m.y/8. - 1.)*4.8);
    glass = mix(glass, LEAD, (1. - smoothstep(.2, 1.1, quarry))*.62);
    c = mix(c, glass, aa(sd));
    let bar = step(75., q.y)*step(q.y, 185.)*aa(sd);
    c = mix(c, LEAD, (1. - smoothstep(.5, 1.5, ly))*bar);
    c = mix(c, pewter(sub.x/1.6, sub.yz), aa(abs(sub.x) - 1.3)*step(q.y, 206.));
    // Quatrefoil head around a ruby boss.
    let f = q - vec2(34., 38.); let fl = length(f);
    let fa = abs(f); let tall = fa.y > fa.x;
    let pd = length(fa - select(vec2(7., 0.), vec2(0., 7.), tall)) - 6.2;
    var foil = select(EMERALD, AMBER, tall)*mix(.45, 1.35, smoothstep(0., 4., -pd));
    foil = mix(foil, RUBY*1.5, aa(fl - 3.4));
    let cut = min(select(9., abs(pd), fl > 3.4), abs(fl - 3.4));
    foil = mix(mix(LEAD, foil, aa(min(pd, fl - 3.4))), LEAD, 1. - smoothstep(.3, 1.2, cut));
    c = mix(c, foil, aa(fl - 15.));
    c = mix(c, pewter((fl - 15.)/1.8, f/max(fl, .01)), aa(abs(fl - 15.) - 1.4));
    c = mix(c, pewter(outer.x/3., outer.yz), aa(abs(outer.x) - 2.6)*step(q.y, 208.));
    c = mix(c, pewter((q.y - 210.5)/3.4, vec2(0., 1.)), aa(sill));
    return vec4(c, max(aa(outer.x - 2.6)*step(q.y, 212.), aa(sill)));
}
fn effect(i: EffectInput) -> vec4<f32> {
    let p = i.uv*i.size; let s = i.size;
    let mid = vec2(s.x*.5, (s.y + 22.)*.5); let half = vec2(s.x*.5 - 9., (s.y - 38.)*.5);
    var d = plate(p, mid, half, 10.);
    let g = arch(p, s.x*.5, 52., 90., 13.85, 89.08);
    if (max(g.x, p.y - 34.) < d.x) { d = g; }
    let mx = min(p.x, s.x - p.x);
    // Velvet: a slow nap over a fine pile.
    let nap = noise(p*vec2(.011, .019)); let pile = hash(floor(p*1.5));
    var c = mix(vec3(.0230, .0050, .0125), vec3(.0070, .0034, .0084), clamp(p.y/s.y, 0., 1.));
    c *= .78 + .36*nap + .09*pile;
    // Daylight through the windows falls inward across the cloth.
    let fall = max(0., 1. - length((vec2(mx, p.y) - vec2(66., 142.))/vec2(118., 104.)));
    let hue = mix(RUBY, SAPPHIRE, smoothstep(.35, .75, .5 + .5*sin(p.y*.052 + mx*.016 + 2.6)));
    c += hue*fall*fall*(.30 + .16*nap);
    let crown = max(0., 1. - length((p - vec2(s.x*.5, 40.))/vec2(150., 58.)));
    c += SAPPHIRE*crown*crown*.24;
    // The moulding shades the cloth; an engraved hairline follows it.
    c *= 1. - .62*smoothstep(-18., -5., d.x);
    c = mix(c, i.border.rgb, (1. - smoothstep(.1, 1.1, abs(d.x + 9.)))*.26);
    c = mix(c, pewter((d.x + 2.)/3., d.yz), aa(abs(d.x + 2.) - 3.));
    var alpha = aa(d.x - 1.);
    let fv = p - vec2(s.x*.5, 3.5); let fl = length(fv);
    c = mix(c, pewter(fl/3., fv/max(fl, .01)), aa(fl - 3.)); alpha = max(alpha, aa(fl - 3.));
    // Socket of the rose window.
    let rv = p - vec2(s.x*.5, 38.); let rl = length(rv);
    c = mix(c, LEAD, aa(rl - 22.));
    c = mix(c, pewter((rl - 23.5)/3., rv/max(rl, .01)), aa(abs(rl - 23.5) - 2.6));
    let l = lancet(vec2(mx - 22., p.y - 10.));
    c = mix(c, l.rgb, l.a); alpha = max(alpha, l.a);
    let sh = .42*(1. - smoothstep(-3., 7., plate(p - vec2(0., 3.), mid, half, 10.).x));
    let total = alpha + (1. - alpha)*sh;
    return vec4(c*alpha/max(total, 1e-4) + (hash(p) - .5)/510., total);
}
