// SODA LABEL: a waxed paper label, cut on the diagonal at the right, on a mint
// halftone can with cold drops on its wall; a slice of citrus bleeds off the
// top-right corner with the light behind it. The bubbles under the slice are
// their own small program (fizz.wgsl); nothing here depends on time.
// Logical pixels throughout; linear, straight alpha out.
const MINT_DEEP = vec3(.076, .374, .254);
const SHADE = vec3(.020, .130, .094);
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
    let q = abs(p) - b + r;
    return length(max(q, vec2(0.))) + min(max(q.x, q.y), 0.) - r;
}
// Halftone on a 30-degree screen.
fn dots(p: vec2<f32>, cell: f32, r: f32) -> f32 {
    let q = vec2(.8660*p.x - .5*p.y, .5*p.x + .8660*p.y)/cell;
    return aa(length(fract(q) - .5)*cell - r);
}
// Condensation: each cell may hold one drop. It darkens where the light goes
// in, brightens where it comes out, and throws a small shadow.
fn drops(c: vec3<f32>, p: vec2<f32>, cell: f32, amount: f32) -> vec3<f32> {
    let k = floor(p/cell); let h = hash(k + 5.); let g = fract(h*37.);
    let r = cell*mix(.09, .30, g*g);
    let v = p - (k + .5 + vec2(h - .5, g - .5)*.36)*cell; let l = length(v);
    let on = step(1. - amount, fract(h*91.));
    let side = dot(v, vec2(.51, .86))/r;
    var o = c*(1. - .30*on*(1. - smoothstep(-1., 2., length(v - vec2(.9, 1.5)) - r)));
    let body = c*(.80 + .20*side) + vec3(.35, .42, .36)*smoothstep(.15, 1.1, side);
    o = mix(o, body, aa(l - r)*on);
    return mix(o, vec3(1.), (1. - smoothstep(-.2, .9, length(v + r*vec2(.36, .46)) - r*.16))*on*.9);
}
fn effect(i: EffectInput) -> vec4<f32> {
    let p = i.uv*i.size; let s = i.size; let sun = i.accent.rgb;
    // The can sits 14px down, leaving headroom for the tilted sticker.
    let mid = vec2(s.x*.5, s.y*.5 + 4.); let hb = vec2(s.x*.5 - 6., s.y*.5 - 10.);
    let can = rect(p - mid, hb, 14.);
    let k = p/s;
    // Printed metal: a soft band of light along the top, halftone in the ink.
    var c = i.border.rgb*(1.10 - .26*k.y);
    c = mix(c, MINT_DEEP, dots(p, 9., 1.9)*mix(.22, .62, smoothstep(.1, 1., k.x)));
    // The label: cut on a fixed diagonal measured from the right edge.
    let cut = dot(p - vec2(s.x - 148., 28.), vec2(.9207, .3903));
    let lmid = vec2(s.x*.5, s.y*.5 + 5.); let lhb = vec2(s.x*.5 - 22., s.y*.5 - 23.);
    let label = max(rect(p - lmid, lhb, 8.), cut);
    // Everything wet stays on the can, right of the cut.
    if (cut > 8.) {
        c += vec3(.20, .16, .03)*max(0., 1. - length(p - vec2(s.x - 38., 34.))/230.);
        c = drops(c, p, 23., .42);
        c = drops(c, p + 7., 11., .30);
    }
    c *= 1. - .34*(1. - smoothstep(-2., 6., max(rect(p - lmid - vec2(1.5, 3.), lhb, 8.), cut - 14.)));
    // Yellow tape along the cut, folded over the edge of the label.
    let band = aa(max(abs(p.y - lmid.y) - lhb.y, cut - 11.))*step(0., cut);
    let fold = (cut - 5.5)/5.5;
    c = mix(c, sun*(.93 + .12*(1. - fold*fold)) + vec3(.16, .16, .10)*(1. - smoothstep(.1, .5, abs(fold + .35))), band);
    // Waxed paper: slow creases, a printed stripe you only notice up close, and
    // two broad reflections leaning with the cut.
    let lean = p.x + p.y*.424;
    let crease = noise(vec2(lean*.012, p.y*.016)) - .5;
    var paper = mix(vec3(1., .950, .780), i.base.rgb, clamp(k.y*1.1, 0., 1.));
    paper *= 1. + .030*crease + .012*(hash(floor(p*1.5)) - .5);
    paper *= 1. - .016*smoothstep(-.35, .35, abs(fract(lean/34.) - .5)*4. - 1.);
    let gx = lean/s.x;
    let gloss = (1. - smoothstep(.0, .055, abs(gx - .205))) + .6*(1. - smoothstep(.0, .018, abs(gx - .285)));
    paper = mix(paper, vec3(1., .995, .96), gloss*.34);
    // The sheet lifts a little at its rim: a lit edge above, a dim one below.
    let rim = smoothstep(-5., 0., label);
    paper *= 1. - rim*rim*.10*smoothstep(.2, .9, k.y);
    paper = mix(paper, vec3(1.), (1. - smoothstep(.2, 1.1, abs(label + 1.)))*.8);
    let key = max(rect(p - lmid, lhb - 6., 6.), cut + 9.);
    paper = mix(paper, i.border.rgb, (1. - smoothstep(.25, 1.25, abs(key)))*.72);
    c = mix(c, paper, aa(label));
    // The slice, turned 200 degrees and bled off the corner; its shadow is soft.
    let v = p - vec2(s.x - 38., 34.); let r = length(v);
    c = mix(c, SHADE, .42*(1. - smoothstep(-6., 9., length(v - vec2(2., 5.)) - 118.)));
    let t = vec2(-.9397*v.x - .3420*v.y, .3420*v.x - .9397*v.y)/1.2;
    let uv = (t + vec2(128., 181.))/vec2(256., 320.);
    let leaf = sample0(uv + vec2(.010, .0125)).a;
    c = mix(c, SHADE, .40*leaf*step(117., r));
    let fruit = sample0(uv);
    // Light comes through the flesh, so it is warmest away from the core; the
    // leaf only catches it from above.
    let flesh = 1. - smoothstep(99., 101., r);
    let ring = smoothstep(16., 88., r);
    var f = fruit.rgb*mix(vec3(.98), mix(vec3(1.18, 1.16, 1.10), vec3(1.10, .92, .62), ring), flesh);
    f += vec3(.30, .11, .008)*flesh*ring*(1. - fruit.b)*(.55 + .45*dot(v, vec2(-.51, .86))/100.);
    // Wet film over the cut face.
    let film = length((v + vec2(46., -34.))/vec2(1., .62)) - 40.;
    f = mix(f, vec3(1., .97, .86), flesh*.20*(1. - smoothstep(-26., 4., film))*(.4 + .6*noise(p*vec2(.05, .11))));
    f += vec3(.55, .40, .16)*(1. - smoothstep(.4, 2.6, abs(r - 115.)))*max(0., dot(v, vec2(-.80, .60))/118.)*.5;
    c = mix(c, f, fruit.a);
    // Rolled edge of the can.
    let up = dot(vec2(clamp((p.x - mid.x)/hb.x, -1., 1.), clamp((p.y - mid.y)/hb.y, -1., 1.)), vec2(-.4, -.7));
    let roll = 1. - smoothstep(.6, 3.2, abs(can + 1.8));
    c = mix(c, select(SHADE, vec3(1.), up > 0.), roll*min(abs(up), .7)*.5);
    let alpha = aa(can);
    let sh = .30*(1. - smoothstep(-4., 6., rect(p - mid - vec2(0., 3.), hb, 14.)));
    let total = alpha + (1. - alpha)*sh;
    return vec4(mix(SHADE*.6, c, alpha/max(total, 1e-4)), total);
}
