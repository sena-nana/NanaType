// Gothic: a sheet of smoked wine-red glass with cut corners, leaded into a few
// facets, and a rose put together from the pieces of a broken window. Its
// stem is the lead came, grown thorns. Static.
// sample0: the rose with loose shards; sample1: the briar.
// Logical pixels throughout; linear, straight alpha out.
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
fn over(b: vec4<f32>, c: vec4<f32>) -> vec4<f32> {
    let o = c.a + b.a*(1. - c.a);
    return vec4((c.rgb*c.a + b.rgb*b.a*(1. - c.a))/max(o, 1e-4), o);
}
fn on(uv: vec2<f32>) -> vec4<f32> { return vec4(1., 1., 1., step(max(abs(uv.x - .5), abs(uv.y - .5)), .5)); }
fn effect(i: EffectInput) -> vec4<f32> {
    let p = i.uv*i.size; let s = i.size;
    let lo = vec2(6., 32.); let hi = s - vec2(26., 18.); let half = (hi - lo)*.5;
    let cut = vec4(12., 4., 16., 4.); let v = p - (lo + hi)*.5;
    let d = slab(v, half, cut); let u = (p - lo)/(hi - lo);
    // Facets hang from the upper right corner, where the rose sits.
    let a = vec2(hi.x - 216., lo.y); let k = vec2(hi.x - 128., mix(lo.y, hi.y, .49));
    let b = vec2(hi.x - 216., hi.y); let e = vec2(hi.x, mix(lo.y, hi.y, .66)); let f = vec2(hi.x - 306., hi.y);
    let ak = side(p, a, k); let kb = side(p, k, b); let ke = side(p, k, e); let af = side(p, a, f);
    let red = lin(vec3(143., 18., 54.)); let violet = lin(vec3(74., 54., 145.));
    var c = glass(u);
    c = pane(c, max(-ak, -ke), red, .29);
    c = pane(c, max(-kb, ke), violet, .19);
    c = pane(c, max(-af, select(ak, kb, p.y > k.y)), red, .13);
    c = lead(c, select(ak, 99., p.y > k.y)); c = lead(c, select(kb, 99., p.y < k.y));
    c = lead(c, select(ke, 99., p.x < k.x)); c = lead(c, af);
    c = rim(c, d, u);
    let inside = aa(d);
    let shade = (1. - smoothstep(-4., 9., slab(v - vec2(0., 6.), half, cut)))*.45*(1. - inside);
    var o = vec4(c*inside/max(inside + shade, 1e-4), inside*.97 + shade);
    // The briar runs along the lower edge and climbs to the rose.
    let bu = (p - vec2(hi.x - 660., hi.y - 96.))/vec2(610., 116.);
    o = over(o, sample1(bu)*on(bu));
    let ru = (p - vec2(hi.x - 232., lo.y - 36.))/vec2(276., 208.);
    o = over(o, sample0(ru)*on(ru));
    return vec4(o.rgb + (hash(p) - .5)/510., o.a);
}
