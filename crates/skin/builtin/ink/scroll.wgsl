// Xuan paper off a bamboo screen, and one stroke of a loaded brush: it lands
// wet, bleeds, then runs dry until the paper flies through. The bamboo and the
// seal stay host decor. params0.x: 0 full sheet, 1 portrait, 2 compact,
// 3 single line; params0.y: 1 leaves the stroke out. Static.
// Logical pixels throughout; linear, straight alpha out.
const INK = vec3(.0065, .0068, .0078);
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
    let q = abs(p) - b + r; return length(max(q, vec2(0.))) + min(max(q.x, q.y), 0.) - r;
}
// Loose bast fibres: one shallow arc per cell, turned by the cell's own hash.
fn fibre(p: vec2<f32>, cell: f32, k: f32) -> f32 {
    let g = p/cell + k; let id = floor(g); let h = hash(id + k);
    let q = (g - id - .5)*cell; let t = (h - .5)*2.4;
    let r = vec2(q.x + q.y*t, q.y - q.x*t)/sqrt(1. + t*t);
    let bend = (fract(h*31.) - .5)*.06;
    let half = cell*(.16 + .28*fract(h*17.));
    let d = max(abs(r.y - bend*r.x*r.x), abs(r.x) - half);
    return (1. - smoothstep(.1, .8, d))*fract(h*7.3);
}
// x the ink laid down, 0 to 1. "a" is the landing point, w the half width.
fn stroke(p: vec2<f32>, a: vec2<f32>, len: f32, w: f32) -> f32 {
    let u = clamp((p.x - a.x)/len, 0., 1.);
    let wob = noise(vec2(p.x*.045, 3.)) - .5; let edge = noise(vec2(p.x*.33, 7. + 3.*step(a.y, p.y))) - .5;
    let y = p.y - a.y - w*(.16*sin(u*3.4) - .22*u + .22*wob);
    let hw = w*(1. - .46*u)*(1. - .55*smoothstep(.80, 1., u));
    // The tip lands on the slant, so the head is a rounded wedge.
    let h = vec2(p.x - a.x - w*.75 - .35*y, y);
    let head = length(h/vec2(1.12, 1.06)) - w*1.05 + edge*.8;
    let body = max(max(abs(y) - hw - edge*(.5 + 1.4*u), a.x + w*.6 - p.x), p.x - a.x - len);
    let d = min(body, head);
    // Bristles split into rows about a pixel apart; each row starves on its own.
    let row = y/max(hw, .5)*w;
    let hair = noise(vec2(p.x*.010, row*.62 + 20.))*.58 + noise(vec2(p.x*.036, row*1.55 + 4.))*.42;
    let dry = smoothstep(.10, 1.02, u);
    let left = smoothstep(.16 + .56*dry, .27 + .58*dry, hair + .10*(1. - dry));
    let load = mix(1., left, smoothstep(.05, .26, u));
    // Ink pools a little darker along a wet edge.
    let pool = .972 + .028*smoothstep(-2.6, -.4, d);
    let laid = aa(d)*load*mix(pool, .90, smoothstep(.15, 1., u));
    // Water carries thin grey out along the fibres around the head.
    let creep = noise(p*vec2(.27, .42) + 2.);
    let bleed = (1. - smoothstep(0., w*(.25 + 1.5*creep*creep), d))*(1. - smoothstep(.0, .34, u))*.34;
    return max(laid, bleed);
}
// Two ranges far off, in one pale wash. x the way in from the right edge, y the
// height above the foot; each is densest along its skyline.
fn far(x: f32, y: f32, soak: f32) -> f32 {
    let u = vec3(x - 72., x - 296., x - 392.)/vec3(74., 66., 50.);
    let v = vec3(x - 22., x - 152., x - 246.)/vec3(56., 58., 52.);
    let k = vec2(dot(exp(-u*u), vec3(112., 98., 50.)) + 3.*sin(x*.047), dot(exp(-v*v), vec3(52., 72., 42.)) + 2.*sin(x*.069 + 2.)) + vec2(38., -30.)*(soak - .5);
    let w = smoothstep(vec2(-2.2), vec2(2.2), k - y)*clamp(vec2(y)/max(k, vec2(8.)), vec2(0.), vec2(1.));
    return (.15*w.x + .25*w.y)*(.80 + .40*soak);
}
fn effect(i: EffectInput) -> vec4<f32> {
    let p = i.uv*i.size; let s = i.size; let kind = i.params0.x;
    let edge = rect(p - s*.5, s*.5 - vec2(.5), 2.);
    // Pulp clouds, then the screen: fine splints and the threads tying them.
    let cloud = noise(p*vec2(.011, .015))*.62 + noise(p*vec2(.037, .052) + 9.)*.38;
    let splint = cos(p.y*2.5133);
    let tie = 1. - smoothstep(.2, 1.3, abs(fract(p.x/31.) - .5)*31.);
    var c = i.base.rgb*(.955 + .045*cloud + .0045*splint - .010*tie + .010*(hash(p) - .5));
    let hairs = max(fibre(p, 38., .3), fibre(p, 61., 5.7));
    c = mix(c, vec3(.58, .53, .43), hairs*.22);
    // Cut edge: a soft grey line that lifts the sheet off the picture.
    c *= 1. - .13*(1. - smoothstep(.1, 1.4, abs(edge + .6)));
    if (kind < .5) { c = mix(c, vec3(.033, .040, .043), far(s.x - p.x, s.y - p.y, cloud)); }
    if (i.params0.y < .5) {
        var a = vec2(28., s.y - 18.); var len = s.x*.53; var w = 6.8;
        if (kind > .5) { a = vec2(s.x*.36, s.y - 13.); len = s.x*.64 - 20.; w = 4.6; }
        if (kind > 1.5) { a = vec2(15., s.y - 9.); len = min(s.x*.47, 260.) - 15.; w = 3.7; }
        if (kind > 2.5) { a = vec2(14., s.y - 4.5); len = clamp(s.x*.38, 48., 220.); w = 1.5; }
        c = mix(c, INK, stroke(p, a, len, w));
    }
    return vec4(c, aa(edge));
}
