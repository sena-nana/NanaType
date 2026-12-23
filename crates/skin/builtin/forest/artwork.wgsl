// SPECIMEN CARD: a felted sage mat with a bevelled window, a sheet of cotton
// paper behind it, and a fern pressed into the sheet until it left a dent. A
// strip of glassine tape holds the stem. The nameplate tape and the label are
// native nodes; the glow-worms are their own small program (glow.wgsl). Static.
// Logical pixels throughout; linear, straight alpha out.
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
// One curled fibre in some of the cells; x its ink, y its lit side.
fn fibre(p: vec2<f32>, cell: f32) -> vec2<f32> {
    let k = floor(p/cell); let h = hash(k + 11.); let g = fract(h*43.);
    let v = p - (k + .5 + vec2(g - .5, h - .5)*.4)*cell;
    let a = h*19.; let dir = vec2(cos(a), sin(a));
    let q = vec2(dot(v, dir), dot(v, vec2(-dir.y, dir.x)));
    let long = cell*.30; let y = q.y + (g - .5)*q.x*q.x*.10;
    let on = step(.46, fract(h*71.))*(1. - smoothstep(long*.7, long, abs(q.x)));
    return vec2(1. - smoothstep(.15, .95, abs(y)), 1. - smoothstep(.15, 1., abs(y - .9)))*on;
}
fn fern(p: vec2<f32>, s: vec2<f32>) -> vec4<f32> {
    return sample0((p - vec2(s.x - 196., -11.))/vec2(174.1, 217.6));
}
fn effect(i: EffectInput) -> vec4<f32> {
    let p = i.uv*i.size; let s = i.size;
    let lo = vec2(2., 20.); let hi = vec2(s.x - 18., s.y - 7.);
    let mid = (lo + hi)*.5; let half = (hi - lo)*.5; let v = p - mid;
    let mount = rect(v, half, 4.); let sheet = rect(v, half - vec2(14., 12.), 1.);
    // Relief of the surface toward the light: felt outside, cotton inside.
    let scale = select(vec2(.62, .80), vec2(1.15), sheet > 0.);
    let tooth = noise(p*scale) - noise(p*scale + vec2(.42, .58));
    let pulp = noise(p*vec2(.018, .026) + 3.);
    // Mat: compressed wool, rounded over at its outer edge.
    var c = i.base.rgb*(.97 + .09*tooth + .09*(pulp - .5));
    let side = dot(clamp(v/half, vec2(-1.), vec2(1.)), vec2(-.4, -.7));
    c = mix(c, select(SHADOW*4., LIGHT, side > 0.), (1. - smoothstep(0., 3.4, -mount))*abs(side)*.38);
    // The window is cut at 45 degrees through a white core: its lower right
    // bevel faces the light, its upper left one is in shade.
    let q = abs(v) - half + vec2(14., 12.);
    let face = select(select(-1., 1., v.y > 0.), select(-.75, .75, v.x > 0.), q.x > q.y);
    let core = vec3(.90, .91, .84)*(.86 + .15*face);
    c = mix(c, core, aa(sheet - 2.6));
    // Cotton sheet, sunk below the mat, which shades its upper left.
    var paper = vec3(.866, .884, .776)*(1. + .030*tooth + .035*(pulp - .5));
    let f = fibre(p, 31.) + fibre(p.yx + 9., 19.)*.6;
    paper = mix(paper, vec3(.42, .47, .33), f.x*.24);
    paper = mix(paper, LIGHT, f.y*.35);
    let lee = min(v.x + half.x - 14., (v.y + half.y - 12.)*.9);
    paper *= 1. - .20*(1. - smoothstep(0., 7., lee))*vec3(1., .92, 1.);
    c = mix(c, paper, aa(sheet));
    var alpha = aa(mount);
    // The dent of the press: an oval the sheet still remembers, then the soft
    // contact shadow of each frond.
    // Low windows shrink the specimen towards the top-right corner, so the
    // bottom edge never cuts it.
    let fit = clamp((s.y - 8.)/208., .5, 1.);
    let g = vec2(s.x - 18. + (p.x - s.x + 18.)/fit, p.y/fit);
    let stem = vec2(.303, -.953); let o = g - vec2(s.x - 119., 99.);
    let press = length(vec2(dot(o, vec2(-stem.y, stem.x))/62., dot(o, stem)/118.));
    let lip = (press - 1.)*60.;
    let slope = dot(o, vec2(.51, .86))/70.;
    c += (LIGHT*.05*slope)*(1. - smoothstep(0., 5., abs(lip)))*aa(sheet);
    c *= 1. - .022*(1. - smoothstep(-3., 3., lip))*aa(sheet);
    if (g.x > s.x - 200. && g.x < s.x - 18.) {
        let leaf = fern(g, s);
        let near = fern(g - vec2(1.1, 1.8), s).a; let far = fern(g - vec2(2.6, 4.2), s).a;
        let rim = fern(g + vec2(.9, 1.3), s).a;
        c = mix(c, SHADOW, (.20*near + .13*far)*alpha);
        c = mix(c, LIGHT, max(rim - leaf.a, 0.)*.35*alpha*(1. - near));
        // Dried blade: veins keep the light, the cuticle a dull sheen.
        let sheen = .90 + .26*noise(p*vec2(.10, .07) + 21.) + .10*tooth;
        c = mix(c, leaf.rgb*sheen + vec3(.012, .016, .004), leaf.a);
        alpha = max(alpha, leaf.a);
        // Glassine tape across the stem: it lifts what it covers and catches
        // the light along its creased middle.
        let w = g - vec2(s.x - 117.5, 81.);
        let t = vec2(dot(w, vec2(.953, .303)), dot(w, vec2(-.303, .953)));
        let tear = .9*sin(t.y*2.1 + 1.) + .6*sin(t.y*4.7);
        let tape = max(abs(t.x) - 31. - tear, abs(t.y) - 6.5);
        c = mix(c, SHADOW, .13*(1. - smoothstep(-1., 3.5, max(abs(t.x - .8) - 31., abs(t.y - 1.4) - 6.5))));
        let film = mix(vec3(.74, .70, .48), LIGHT, .30 + .30*(1. - smoothstep(0., 3., abs(t.y + 2.4))) + .12*sin(t.x*.9 + sin(t.y)));
        c = mix(c, film, aa(tape)*.46);
        c = mix(c, LIGHT, (1. - smoothstep(.1, .9, abs(tape + .5)))*.30);
    }
    let sh = .26*(1. - smoothstep(-3., 6., rect(v - vec2(0., 2.), half, 4.)));
    let total = alpha + (1. - alpha)*sh;
    return vec4(mix(SHADOW, c, alpha/max(total, 1e-4)), total);
}
