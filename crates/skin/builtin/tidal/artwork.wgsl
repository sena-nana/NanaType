// AQUARIUM: a tank of thick glass whose open top is the water surface. A
// medusa's bell breaks it; what swims below is its own small program
// (medusa.wgsl). params0.w: single line; params0.y or z: the waterline alone,
// for narrow, short and portrait layouts. Static.
// Logical pixels throughout; linear, straight alpha out.
const FOAM = vec3(.52, .86, .81);
const SHINE = vec3(.79, .94, .92);
fn aa(d: f32) -> f32 { return 1. - smoothstep(-.65, .65, d); }
fn line(d: f32, w: f32) -> f32 { return aa(abs(d) - w); }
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
// Tank walls: m from each side, y1 the base, r the lower corners, open above.
// x the distance, yz the way out.
fn vessel(p: vec2<f32>, s: vec2<f32>, m: f32, r: f32) -> vec3<f32> {
    let sg = select(-1., 1., p.x > s.x*.5);
    let q = vec2(abs(p.x - s.x*.5) - s.x*.5 + m, p.y - s.y + m);
    let k = q + r;
    if (k.x > 0. && k.y > 0.) { let l = length(k); return vec3(l - r, k.x*sg/l, k.y/l); }
    return select(vec3(q.y, 0., 1.), vec3(q.x, sg, 0.), q.x > q.y);
}
// Water at depth d under the surface: light falls off, reds go first.
fn water(p: vec2<f32>, d: f32, h: f32, accent: vec3<f32>) -> vec3<f32> {
    let k = clamp(d/h, 0., 1.);
    var c = mix(vec3(.0085, .066, .083), vec3(.0016, .017, .027), k);
    c += accent*.20*exp(-max(d, 0.)*.085);
    // Shafts lean away from the light and dissolve on the way down.
    let shaft = noise(vec2((p.x - p.y*.55)*.021, 3.5))*.65 + noise(vec2((p.x - p.y*.55)*.063, 8.5))*.35;
    c += accent*smoothstep(.42, .85, shaft)*.055*exp(-max(d, 0.)*.016);
    return c;
}
// Thick glass seen edge on: a dark refracted band, a bright inner lip and a
// hard reflection on the side the light comes from.
fn glass(c: vec3<f32>, d: vec3<f32>, w: f32, accent: vec3<f32>) -> vec3<f32> {
    let x = clamp((d.x + w)/w, 0., 1.);
    let lit = .5 + .5*dot(d.yz, vec2(-.51, -.86));
    let band = aa(-d.x - w);
    var g = mix(c*.55, accent*(.16 + .30*lit), x*x);
    g += SHINE*(1. - smoothstep(.10, .24, abs(x - .62)))*(.10 + .42*lit);
    var o = mix(c, g, band);
    o = mix(o, SHINE, (1. - smoothstep(.1, 1.1, abs(d.x + w)))*(.12 + .22*lit));
    return mix(o, accent, line(d.x + .4, .7)*.75);
}
fn effect(i: EffectInput) -> vec4<f32> {
    let p = i.uv*i.size; let s = i.size; let accent = i.accent.rgb;
    let single = i.params0.w > .5;
    let plain = single || i.params0.y > .5 || i.params0.z > .5;
    // Measured from the right, so the swimming layer can share the wave.
    let rx = p.x - s.x;
    let hump = (rx + 90.)/40.;
    let swell = -2.6*sin(rx*.0541654) - 3.*exp(-hump*hump);
    let ripple = sin((p.x - 4.)*.0872665);
    let surface = select(44. + swell, select(22. + 1.8*ripple, 5.5 + 1.4*ripple, single), plain);
    let m = select(6., 4., plain);
    let d = vessel(p, s, m, select(18., 12., plain));
    let deep = p.y - surface;
    let inside = aa(d.x);
    var c = water(p, deep, max(s.y - 48., 1.), accent);
    if (!plain) {
        // A still net of caustics on the back wall, clear of the text.
        let w = p + 9.*vec2(noise(p*.031), noise(p.yx*.031 + 7.));
        let net = abs(sin(w.x*.062 + sin(w.y*.05)*1.1) + sin(w.y*.078 - w.x*.021));
        c += accent*(1. - smoothstep(.0, .30, net))*.12*smoothstep(-210., -90., rx)*exp(-max(deep, 0.)*.007);
        // The medusa's own light.
        let halo = max(0., 1. - length((p - vec2(s.x - 90., 74.))/vec2(130., 120.)));
        c += accent*halo*halo*.13;
    }
    // Silt settles along the base.
    c += vec3(.010, .034, .034)*smoothstep(s.y - 46., s.y, p.y)*(.6 + .6*noise(p*vec2(.013, .06)));
    c = glass(c, d, select(6., 3.5, plain), accent);
    var alpha = inside*aa(-deep);
    // Glass standing clear of the water, and the wet film inside it.
    if (!plain && deep < 1.) {
        let up = smoothstep(29.4, 30.7, p.y);
        let wall = max(line(d.x + 1.2, 1.2)*.78, inside*.07)*up*(1. - alpha);
        c = mix(c, mix(accent, SHINE, .35), wall/max(wall + alpha, 1e-4));
        alpha += wall;
        // The bell above water, on an opaque backing that keeps it legible.
        let uv = (p - vec2(s.x - 192., -27.6))/vec2(204.8, 256.);
        if (all(uv > vec2(0.)) && all(uv < vec2(1.))) {
            let jelly = sample0(uv); let shape = smoothstep(.03, .07, jelly.a);
            // A dome lit from the upper left, with a wet highlight.
            let n = vec2(rx + 90., p.y - 44.)/vec2(69., 44.);
            let z = sqrt(max(1. - dot(n, n), 0.));
            let lit = clamp(dot(n, vec2(-.42, -.70)) + .578*z, 0., 1.);
            let back = mix(vec3(.012, .115, .130), vec3(.13, .47, .46), lit);
            let spot = 1. - smoothstep(.04, .22, length((n - vec2(-.42, -.62))*vec2(1., 1.6)));
            let body = mix(back, jelly.rgb*(.55 + .6*lit), jelly.a*.85) + SHINE*spot*.55;
            c = mix(c, body, shape); alpha = max(alpha, shape);
        }
    }
    // The surface: a bright rim, its underside, and rings round the bell.
    let film = line(deep, 1.)*aa(abs(p.x - s.x*.5) - s.x*.5 + m);
    c = mix(c, mix(accent, SHINE, .30 + .30*sin(p.x*.031)), film);
    alpha = max(alpha, film);
    c = mix(c, SHINE, line(deep - 3.6, .55)*.26*inside);
    if (!plain) {
        let e = length((p - vec2(s.x - 90., 43.))/vec2(96., 5.));
        let rings = line((e - 1.)*5., .7)*.45*inside;
        c = mix(c, FOAM, rings); alpha = max(alpha, rings);
    }
    let drop = vessel(p - vec2(0., 4.), s, m, select(18., 12., plain)).x;
    let sh = select(.4, 0., plain)*(1. - smoothstep(-4., 10., max(drop, 4. - deep)));
    let total = alpha + (1. - alpha)*sh;
    return vec4(c*alpha/max(total, 1e-4) + (hash(p) - .5)/510., total);
}
