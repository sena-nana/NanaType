// LUNAR ATLAS: a plate of midnight enamel with a great astrolabe centred on its
// lower right corner. The plate cuts the instrument off there; its outer ring
// breaks the top edge, and its outermost circles pass faintly behind the text.
// The star riding the tilted orbit is its own small program (orbit.wgsl);
// nothing here depends on time.
// Logical pixels throughout; linear, straight alpha out.
const LEAF = vec3(.80, .60, .29);
const PALE = vec3(.90, .86, 1.);
fn aa(d: f32) -> f32 { return 1. - smoothstep(-.65, .65, d); }
fn line(d: f32, w: f32) -> f32 { return 1. - smoothstep(w - .5, w + .6, abs(d)); }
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
// Rounded box: x the distance, yz the way out.
fn plate(p: vec2<f32>, c: vec2<f32>, h: vec2<f32>, r: f32) -> vec3<f32> {
    let v = p - c; let q = abs(v) - h + r; let sg = select(vec2(-1.), vec2(1.), v > vec2(0.));
    if (q.x > 0. && q.y > 0.) { let l = length(q); return vec3(l - r, q*sg/l); }
    return select(vec3(q.y - r, 0., sg.y), vec3(q.x - r, sg.x, 0.), q.x > q.y);
}
// A half-round brass bar: x across it (-1 to 1), g the way out, lit from the
// upper left like every shadow in the skin.
fn brass(x: f32, g: vec2<f32>, gold: vec3<f32>) -> vec3<f32> {
    let t = clamp(x, -1., 1.);
    let lit = max(dot(g, vec2(-.42, -.70))*t + .578*sqrt(1. - t*t), 0.);
    let hot = lit*lit*lit*lit;
    return gold*mix(vec3(.10, .09, .16), vec3(1.05), lit) + vec3(.42, .36, .24)*hot*hot;
}
// Four-point star, h tall.
fn sparkle(q: vec2<f32>, h: f32) -> f32 {
    let a = sqrt(abs(q)/vec2(h*.62, h));
    return aa((a.x + a.y - 1.)*h*.5);
}
fn turn(p: vec2<f32>, c: f32, s: f32) -> vec2<f32> { return vec2(c*p.x - s*p.y, s*p.x + c*p.y); }
// Distance to an ellipse outline (first-order estimate, fine for strokes).
fn ellipse(q: vec2<f32>, ab: vec2<f32>) -> f32 {
    let k = length(q/ab); return k*(k - 1.)/max(length(q/(ab*ab)), 1e-4);
}
// The instrument, v from its centre. rgb, and how much of the plate it hides.
fn dial(v: vec2<f32>, gold: vec3<f32>, base: vec3<f32>) -> vec4<f32> {
    let r = length(v); let g = v/max(r, .01);
    // The outer ring ends in a bead where it stands clear of the plate.
    let bv = v - vec2(-20., -208.1); let bl = length(bv);
    if (bl < 5.) { return vec4(brass(bl/4.2, bv/max(bl, .01), gold), aa(bl - 4.)); }
    if (r > 212.) { return vec4(0.); }
    // Outer ring and its ticks, one every five degrees.
    let a = atan2(v.y, v.x);
    let m = a*11.4591559; let n = round(m); let big = abs(fract(n/6. + .5) - .5) < .01;
    let across = abs(m - n)*.0872665*r;
    var c = brass((r - 209.)/1.6, g, gold);
    var o = aa(abs(r - 209.) - 1.4);
    let tick = line(across, .3)*aa(select(202., 196., big) - r)*aa(r - 208.);
    c = mix(c, gold*.85, tick*(1. - o)); o = max(o, tick*.9);
    // The alidade: a rod from the centre to a bead on the outer scale.
    let along = clamp(dot(v, vec2(-.9613, -.2756)), 0., 200.);
    let rv = v - along*vec2(-.9613, -.2756); let rl = length(rv);
    let end = length(v - vec2(-197., -56.5));
    let rod = vec4(brass(select(rl/1.5, end/4.2, end < 4.6), select(rv/max(rl, .01), (v - vec2(-197., -56.5))/max(end, .01), end < 4.6), gold),
        max(aa(rl - 1.2), aa(end - 4.)));
    if (r > 180.) { return vec4(mix(c, rod.rgb, rod.a), max(o, rod.a)); }
    // The face: enamel, lit from the centre, sunk below the limb.
    let lit = smoothstep(176., 20., length(v - vec2(20., 30.)));
    var f = mix(base*vec3(.86, .98, 1.35), base*vec3(2.0, 2.0, 3.4), lit);
    f *= 1. - .55*smoothstep(150., 164., r)*(.6 + .4*max(-dot(g, vec2(.51, .86)), 0.));
    // Etched circles.
    let etched = gold*.85;
    f = mix(f, etched, line(r - 132., .3)*.75);
    f = mix(f, etched, line(r - 98., .2)*.45);
    // Two silver circles of the heavens, and the orbit the star rides.
    let silver = vec3(.42, .36, .62);
    f = mix(f, silver, line(length(v - vec2(-34., -30.)) - 104., .3)*.80);
    f = mix(f, silver, line(ellipse(turn(v - vec2(-50., -60.), .809, .588), vec2(64., 110.)), .2)*.55);
    f = mix(f, etched, line(ellipse(turn(v - vec2(-60., -40.), .8829, .4695), vec2(120., 46.)), .3)*.80);
    // Stars on the face.
    f = mix(f, LEAF*1.15, max(sparkle(v - vec2(-114., -126.), 7.), sparkle(v - vec2(-140., -66.), 5.)));
    f = mix(f, PALE, max(sparkle(v - vec2(-62., -144.), 6.), sparkle(v - vec2(-10., -108.), 5.))*.9);
    // The moon: a gilt crescent, domed, with its own faint light.
    let mv = v - vec2(-54., -52.); let ml = length(mv);
    f += vec3(.13, .11, .20)*max(0., 1. - ml/52.);
    let nv = mv - vec2(13., -9.); let nl = length(nv);
    let crescent = max(ml - 27., 22.5 - nl);
    let dome = brass(crescent/7. + 1., mix(mv/max(ml, .01), -nv/max(nl, .01), smoothstep(-2., 2., 49.5 - nl - ml))*.8, gold*1.12);
    f = mix(f, dome, aa(crescent));
    // Limb: a turned brass band, cut every three degrees.
    let fan = g.x*.51 + g.y*.86;
    var limb = gold*(.34 + .50*fan*fan + .26*max(-fan, 0.))*(.82 + .36*noise(vec2(r*2.2, g.x*3.)));
    let e = a*19.0985932; let en = round(e);
    limb = mix(limb, base*.35, line((e - en)*.0523599*r, select(.1, .5, abs(fract(en/5. + .5) - .5) < .01))*aa(r - 174.)*.85);
    limb = mix(limb, brass(select(165.5 - r, r - 175.5, r > 170.)*.55, g, gold), aa(4.2 - abs(r - 170.5)));
    f = mix(limb, f, aa(r - 164.));
    f *= 1. - .35*(1. - smoothstep(0., 4., length(rv - vec2(1.5, 2.5))));
    return vec4(mix(mix(c, f, aa(r - 177.)), rod.rgb, rod.a), max(max(o, rod.a), aa(r - 177.)));
}
fn effect(i: EffectInput) -> vec4<f32> {
    let p = i.uv*i.size; let s = i.size; let gold = i.accent.rgb; let base = i.base.rgb;
    let lo = vec2(6., 16.); let hi = s - vec2(20., 12.);
    let mid = (lo + hi)*.5; let half = (hi - lo)*.5;
    let d = plate(p, mid, half, 14.);
    let k = (p - lo)/(hi - lo);
    // Enamel: light pools at the upper left, and the kiln leaves slow clouds.
    let cloud = noise(p*vec2(.011, .017))*.62 + noise(p*vec2(.034, .041) + 7.)*.38;
    var c = mix(base*vec3(1.25, 1.35, 1.75), base*vec3(.80, .88, 1.25), smoothstep(0., 1.25, k.x*.55 + k.y*.75));
    c *= .84 + .34*cloud;
    // Glaze is thick and glossy along the upper edge.
    c += vec3(.030, .036, .075)*(1. - smoothstep(4., 14., p.y - lo.y))*smoothstep(2., 5., -d.x)*(1. - k.x*.8);
    // Low windows shrink the instrument so that its ring still fits.
    let fit = min(1., (s.y - 18.)/212.);
    let v = (p - hi)/fit; let r = length(v);
    // Its outermost circles, engraved across the reading area.
    let n = round(atan2(v.y, v.x)*28.6478898); let off = abs(atan2(v.y, v.x)*28.6478898 - n)*.0349066*r;
    let rule = line(off, .1)*aa(r - 470.)*aa(select(462., 454., abs(fract(n/5. + .5) - .5) < .01) - r);
    c = mix(c, gold, max(line(r - 470., .3), rule)*.13);
    c = mix(c, vec3(.42, .36, .62), max(line(r - 380., .3), line(ellipse(turn(v - vec2(-36., 19.), .9703, .2420), vec2(420., 150.)), .3))*.15);
    c = mix(c, gold, line(r - 290., .4)*step(fract(atan2(v.y, v.x)*36.), .25)*.24);
    // Dust of leaf, only where no line of text runs.
    let cell = floor(p/19.); let h = hash(cell);
    let dust = length(p - (cell + .06 + .88*vec2(fract(h*53.), fract(h*17.)))*19.) - .2 - .7*fract(h*31.);
    let clear = smoothstep(160., 420., p.x)*max(1. - smoothstep(60., 68., p.y), step(s.x - 300., p.x))*step(8., -d.x);
    c = mix(c, mix(LEAF, PALE, fract(h*7.)), aa(dust)*step(.80, h)*clear*.55);
    // The speaker's star, beside the gilt name.
    c = mix(c, LEAF, sparkle(p - vec2(47., 49.), 9.));
    // The plate's own thin brass edge, and the instrument's shadow on the glaze.
    c = mix(c, brass((d.x + 1.2)/1.3, d.yz, gold), aa(abs(d.x + 1.2) - 1.));
    c *= 1. - .60*(1. - smoothstep(-6., 20., length(v - vec2(3., 6.)) - 178.));
    let o = dial(v, gold, base);
    // The plate cuts the dial off at the corner; above, the ring stands free.
    let cut = select(d.x, max(p.x - hi.x, p.y - hi.y), p.y < lo.y + 14. && p.x < hi.x - 14.);
    let shown = o.a*aa(cut);
    c = mix(c, o.rgb, shown);
    // Right and below, the edge runs on over the dial.
    let rim = aa(abs(d.x + 1.2) - 1.)*step(r, 212.)*step(lo.y + 14., p.y);
    c = mix(c, brass((d.x + 1.2)/1.3, d.yz, gold), rim);
    let alpha = max(aa(d.x), shown);
    let fall = abs(p - vec2(1., 4.) - mid) - half + 14.;
    let sh = .40*(1. - smoothstep(-4., 8., length(max(fall, vec2(0.))) - 14.));
    let total = alpha + (1. - alpha)*sh;
    return vec4(c*alpha/max(total, 1e-4) + (hash(p) - .5)/510., total);
}
