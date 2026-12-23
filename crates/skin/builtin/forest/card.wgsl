// The mat and its cotton sheet without the specimen, for narrow, short,
// portrait and single-line layouts. params0.y: portrait, a wider mat. Static.
const SHADOW = vec3(.021, .045, .025);
const LIGHT = vec3(1., .995, .95);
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
fn fibre(p: vec2<f32>, cell: f32) -> f32 {
    let k = floor(p/cell); let h = hash(k + 11.); let g = fract(h*43.);
    let v = p - (k + .5 + vec2(g - .5, h - .5)*.4)*cell;
    let a = h*19.; let dir = vec2(cos(a), sin(a));
    let q = vec2(dot(v, dir), dot(v, vec2(-dir.y, dir.x)));
    let y = q.y + (g - .5)*q.x*q.x*.10;
    return (1. - smoothstep(.15, .95, abs(y)))*step(.46, fract(h*71.))*(1. - smoothstep(cell*.21, cell*.30, abs(q.x)));
}
fn effect(i: EffectInput) -> vec4<f32> {
    let p = i.uv*i.size; let s = i.size;
    let v = p - s*.5 + vec2(0., 1.5); let half = s*.5 - vec2(2., 3.5);
    let inset = select(vec2(7., 7.), vec2(12., 11.), i.params0.y > .5);
    let mount = rect(v, half, 4.); let sheet = rect(v, half - inset, 1.);
    let scale = select(vec2(.62, .80), vec2(1.15), sheet > 0.);
    let tooth = noise(p*scale) - noise(p*scale + vec2(.42, .58));
    var c = i.base.rgb*(.97 + .09*tooth);
    let side = dot(clamp(v/half, vec2(-1.), vec2(1.)), vec2(-.4, -.7));
    c = mix(c, select(SHADOW*4., LIGHT, side > 0.), (1. - smoothstep(0., 3., -mount))*abs(side)*.38);
    let q = abs(v) - half + inset;
    let face = select(select(-1., 1., v.y > 0.), select(-.75, .75, v.x > 0.), q.x > q.y);
    c = mix(c, vec3(.90, .91, .84)*(.86 + .15*face), aa(sheet - 1.5));
    var paper = vec3(.866, .884, .776)*(1. + .030*tooth);
    paper = mix(paper, vec3(.42, .47, .33), (fibre(p, 31.) + fibre(p.yx + 9., 19.)*.6)*.22);
    let lee = min(v.x + half.x - inset.x, v.y + half.y - inset.y);
    paper *= 1. - .17*(1. - smoothstep(0., 5., lee));
    c = mix(c, paper, aa(sheet));
    let alpha = aa(mount);
    let sh = .24*(1. - smoothstep(-2., 3.5, rect(v - vec2(0., 1.), half, 4.)));
    let total = alpha + (1. - alpha)*sh;
    return vec4(mix(SHADOW, c, alpha/max(total, 1e-4)), total);
}
