// The label and can without the big slice, for narrow, short, portrait and
// single-line layouts. params0.y: portrait, cut along the bottom; params0.z:
// cut at the right; params0.w: single line. Static.
const MINT_DEEP = vec3(.076, .374, .254);
const SHADE = vec3(.020, .130, .094);
fn aa(d: f32) -> f32 { return 1. - smoothstep(-.65, .65, d); }
fn hash(p: vec2<f32>) -> f32 {
    var q = fract(p * vec2(.1031, .1030));
    q += dot(q, q.yx + 33.33);
    return fract((q.x + q.y) * q.x);
}
fn rect(p: vec2<f32>, b: vec2<f32>, r: f32) -> f32 {
    let q = abs(p) - b + r;
    return length(max(q, vec2(0.))) + min(max(q.x, q.y), 0.) - r;
}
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
    let p = i.uv*i.size; let s = i.size;
    let single = i.params0.w > .5; let compact = i.params0.z > .5;
    let k = clamp(min(s.x, s.y)/160., .6, 1.);
    let m = select(4.*k, 3., single); let inset = select(10.*k, 6., single);
    let can = rect(p - s*.5, s*.5 - m, 10.*k);
    var c = i.border.rgb*(1.10 - .26*i.uv.y);
    let q = vec2(.8660*p.x - .5*p.y, .5*p.x + .8660*p.y)/7.;
    c = mix(c, MINT_DEEP, aa(length(fract(q) - .5)*7. - 1.4)*.42);
    // Small windows are cut straight, so the last line of text keeps its width.
    let small = !single && (s.y < 130. || s.x < 200.);
    let n = select(vec2(.2425, .9701), select(vec2(.989, .148), vec2(1., 0.), small), compact);
    let at = select(vec2(0., s.y - min(150., s.y*.3)), vec2(s.x - select(select(24.*k, 15., single), 14., small), 0.), compact);
    let cut = dot(p - at, n); let tape = select(6.*k, 3., small);
    let box = rect(p - s*.5, s*.5 - inset, 5.*k);
    if (cut > tape) { c = drops(drops(c, p, 23., .42), p + 7., 11., .30); }
    c *= 1. - .32*(1. - smoothstep(-2., 5., max(rect(p - s*.5 - vec2(1., 2.5), s*.5 - inset, 5.*k), cut - tape - 2.)));
    let fold = cut/tape*2. - 1.;
    let band = i.accent.rgb*(.93 + .12*(1. - fold*fold)) + vec3(.16, .16, .10)*(1. - smoothstep(.1, .5, abs(fold + .35)));
    c = mix(c, band, aa(max(box, cut - tape))*step(0., cut));
    var paper = mix(vec3(1., .950, .780), i.base.rgb, i.uv.y)*(1. + .012*(hash(floor(p*1.5)) - .5));
    let lean = (p.x + p.y*.424)/min(s.x, 420.);
    let gloss = (1. - smoothstep(0., .10, abs(lean - .34))) + .6*(1. - smoothstep(0., .03, abs(lean - .49)));
    paper = mix(paper, vec3(1., .995, .96), gloss*.30);
    let label = max(box, cut);
    paper = mix(paper, vec3(1.), (1. - smoothstep(.2, 1.1, abs(label + .8)))*.8);
    c = mix(c, paper, aa(label));
    let up = dot((p/s - .5)*2., vec2(-.4, -.7));
    c = mix(c, select(SHADE, vec3(1.), up > 0.), (1. - smoothstep(.4, 2.2, abs(can + 1.2)))*min(abs(up), .7)*.45);
    return vec4(c, aa(can));
}
