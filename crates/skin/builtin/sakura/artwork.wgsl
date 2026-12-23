// Sakura: a sheet of washi, blushed at two corners, with a cherry branch
// printed on it in translucent layers and growing out past the top-right edge.
// Static; falling petals are their own small program (drift.wgsl).
// params0.x: 0 the full plate, 1 portrait, 2 compact; both leave the branch out.
// Logical pixels throughout; linear, straight alpha out.
fn aa(d: f32) -> f32 { return 1. - smoothstep(-.65, .65, d); }
fn hash(p: vec2<f32>) -> f32 {
    var q = fract(p * vec2(.1031, .1030));
    q += dot(q, q.yx + 33.33);
    return fract((q.x + q.y) * q.x);
}
// Value noise in x, its gradient in yz.
fn noise(p: vec2<f32>) -> vec3<f32> {
    let i = floor(p); let f = p - i; let u = f*f*(3. - 2.*f); let du = 6.*f*(1. - f);
    let a = hash(i); let b = hash(i + vec2(1.,0.)) - a; let c = hash(i + vec2(0.,1.)) - a;
    let d = hash(i + vec2(1.,1.)) - a - b - c;
    return vec3(a + b*u.x + c*u.y + d*u.x*u.y, du*vec2(b + d*u.y, c + d*u.x));
}
// Long kozo fibres: contours of a stretched noise, broken into strands.
fn fibre(p: vec2<f32>, m: mat2x2<f32>, w: f32) -> f32 {
    let n = noise(m*p);
    let slope = max(length(n.yz*m), .004);
    let gap = noise(m*p*2.3 + 17.).x;
    return (1. - smoothstep(w*.4, w + .7, abs(n.x - .5)/slope))*smoothstep(.45, .72, gap);
}
fn rect(p: vec2<f32>, b: vec2<f32>, r: f32) -> f32 {
    let q = abs(p) - b + r; return length(max(q, vec2(0.))) + min(max(q.x, q.y), 0.) - r;
}
// The branch at half its drawn size, hung from a point outside the right edge.
fn branch(w: vec2<f32>) -> vec4<f32> {
    let uv = (vec2(762., 248.) + mat2x2(1.9951, .1395, -.1395, 1.9951)*w)/vec2(768., 264.);
    return sample0(uv)*step(max(abs(uv.x - .5), abs(uv.y - .5)), .5);
}
fn effect(i: EffectInput) -> vec4<f32> {
    let p = i.uv*i.size; let s = i.size; let accent = i.accent.rgb;
    let full = i.params0.x < .5;
    let lo = select(vec2(2.), vec2(4., 24.), full);
    let hi = select(s - vec2(2., 4.), s - vec2(36., 6.), full);
    let mid = (lo + hi)*.5; let half = (hi - lo)*.5; let r = select(14., 18., full);
    let edge = rect(p - mid, half, r); let u = (p - lo)/(hi - lo);

    // Pulp, then fibres lying on the sheet: most catch light, a few are bark.
    let cloud = noise(p*vec2(.017, .023)).x - .5;
    let pale = fibre(p, mat2x2(.0058, .013, -.0036, .031), .5);
    let bark = fibre(p + 90., mat2x2(.0074, -.016, .0042, .034), .25);
    var c = mix(vec3(1., .962, .966), mix(i.base.rgb, accent, .035), clamp(u.y*.8 + u.x*.25, 0., 1.));
    c *= 1. + .020*cloud + .010*(hash(floor(p*2.)) - .5);
    // Two washes of dilute pink. Pigment gathers where each one dried.
    let bleed = cloud*46.;
    let near = length((p - vec2(lo.x + 60., hi.y + 34.))*vec2(.46, 1.)) + bleed;
    let far = length((p - vec2(hi.x - 34., lo.y - 20.))*vec2(.52, 1.)) + bleed;
    let blush = 1. - smoothstep(20., 128., near); let haze = 1. - smoothstep(24., 142., far);
    let tide = exp(-(near - 104.)*(near - 104.)*.006) + exp(-(far - 118.)*(far - 118.)*.006);
    c = mix(c, mix(vec3(1., .80, .87), accent, .22), clamp(blush*.50 + haze*.52 + tide*.055, 0., 1.));
    c = mix(c, vec3(1., .985, .98), pale*.55);
    c = mix(c, mix(accent, vec3(.42, .30, .22), .5), bark*.10);

    // Cut edge: lit from the upper left, thin pink on the far side.
    let lit = clamp(.62 - .5*u.y - .2*u.x, 0., 1.);
    c = mix(c, vec3(1.), (1. - smoothstep(.5, 1.8, abs(edge + 1.6)))*(.25 + lit));
    c = mix(c, mix(i.border.rgb, accent, .10), aa(abs(edge + .5) - .5)*(.95 - .4*lit));
    let inside = aa(edge);
    let fall = rect(p - mid - vec2(1., 4.), half, r);
    var alpha = inside*.965;
    let shade = (1. - smoothstep(-3., 9., fall))*.15*(1. - inside);
    c = mix(mix(accent, vec3(.05, .01, .03), .3), c, inside/max(inside + shade, 1e-4));
    alpha += shade;

    if (full) {
        let w = p - vec2(s.x + 26., 112.);
        let ink = branch(w);
        // It hovers over the sheet near its stem, so it casts a soft shadow there.
        let dusk = (branch(w - vec2(2.5, 4.)).a + branch(w - vec2(4.5, 6.5)).a)*.5;
        let rise = smoothstep(s.x - 250., s.x - 90., p.x);
        // Paler toward the tip, and only a breath of it where a line may run.
        let line = smoothstep(66., 88., p.y)*(1. - smoothstep(s.x - 142., s.x - 108., p.x));
        let depth = mix(1., mix(.42, .98, rise)*(1. - .92*line), inside);
        c = mix(c, c*vec3(.73, .52, .60), dusk*inside*rise*(1. - ink.a)*depth*.45);
        // Translucent pigment: the paper's own tone and fibres show through.
        let pigment = mix(ink.rgb*mix(vec3(1.), c, .55), ink.rgb, rise);
        let a = ink.a*depth; let o = a + alpha*(1. - a);
        c = mix(c, pigment, a/max(o, 1e-4)); alpha = o;
    }
    return vec4(c + (hash(p) - .5)/510., alpha);
}
