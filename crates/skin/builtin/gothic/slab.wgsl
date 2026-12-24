// The same smoked glass for a component or a small dialogue, without the rose.
// params0.xyz: how far from the right edge its lead lines start at the top,
// meet, and end at the bottom; 0 leaves it plain. params0.w: 1 a single pane
// at the left instead, "x" wide at the top and "z" at the bottom. Static.
fn lin(c: vec3<f32>) -> vec3<f32> { return pow(c/255., vec3(2.2)); }
fn aa(d: f32) -> f32 { return 1. - smoothstep(-.65, .65, d); }
fn hash(p: vec2<f32>) -> f32 {
    var q = fract(p * vec2(.1031, .1030));
    q += dot(q, q.yx + 33.33);
    return fract((q.x + q.y) * q.x);
}
// Signed distance to the line from "a" to "b", positive to its right.
fn side(p: vec2<f32>, a: vec2<f32>, b: vec2<f32>) -> f32 {
    let d = normalize(b - a); return dot(p - a, vec2(d.y, -d.x));
}
// A box with each corner cut by its own amount: upper left and right, lower
// right and left.
fn slab(v: vec2<f32>, h: vec2<f32>, cut: vec4<f32>) -> f32 {
    let q = abs(v) - h;
    let c = select(select(cut.x, cut.y, v.x > 0.), select(cut.w, cut.z, v.x > 0.), v.y > 0.);
    return max(max(q.x, q.y), (q.x + q.y + c)*.7071);
}
// Smoked wine glass, darkest across the middle.
fn glass(u: vec2<f32>) -> vec3<f32> {
    let t = (u.x + u.y)*.5;
    return mix(mix(lin(vec3(38., 17., 27.)), lin(vec3(23., 11., 18.)), smoothstep(0., .55, t)),
        lin(vec3(46., 13., 27.)), smoothstep(.55, 1., t));
}
// A pane laid into it: its colour where "d" is inside, a lead line along it.
fn pane(c: vec3<f32>, d: f32, tint: vec3<f32>, a: f32) -> vec3<f32> { return mix(c, tint, aa(d)*a); }
fn lead(c: vec3<f32>, d: f32) -> vec3<f32> {
    let k = mix(c, vec3(.30, .24, .32), (1. - smoothstep(.2, 1., abs(d - 1.4)))*.30);
    return mix(k, vec3(.0012, .0006, .002), aa(abs(d) - .9));
}
// The rim: black lead with a line of worn pewter on it.
fn rim(c: vec3<f32>, d: f32, u: vec2<f32>) -> vec3<f32> {
    let t = (u.x + u.y)*.5; let w = .5 + .5*cos(t*13. + .4);
    let k = mix(c, vec3(.0012, .0006, .002), aa(abs(d + 1.6) - 1.9));
    return mix(k, mix(vec3(.085, .070, .100), vec3(.62, .59, .66), w*w), aa(abs(d + 1.2) - .8));
}
fn effect(i: EffectInput) -> vec4<f32> {
    let p = i.uv*i.size; let s = i.size; let g = i.params0; let half = s*.5 - vec2(.5);
    let r = min(min(s.x, s.y)*.16, 16.);
    let d = slab(p - s*.5, half, vec4(r*.75, 4., r, 4.)); let u = p/s;
    let red = lin(vec3(143., 18., 54.)); let violet = lin(vec3(74., 54., 145.));
    var c = glass(u);
    if (g.w > .5) {
        let l = side(p, vec2(g.x, 0.), vec2(g.z, s.y));
        c = lead(pane(c, l, red, .23), l);
    } else if (g.x > 0.) {
        let k = vec2(s.x - g.y, s.y*.54);
        let ak = side(p, vec2(s.x - g.x, 0.), k); let kb = side(p, k, vec2(s.x - g.z, s.y));
        let ke = side(p, k, vec2(s.x, s.y*.68));
        c = pane(c, max(-ak, -ke), red, .23); c = pane(c, max(-kb, ke), violet, .15);
        c = lead(c, select(ak, 99., p.y > k.y)); c = lead(c, select(kb, 99., p.y < k.y));
        c = lead(c, select(ke, 99., p.x < k.x));
    }
    return vec4(rim(c, d, u) + (hash(p) - .5)/510., aa(d)*.97);
}
