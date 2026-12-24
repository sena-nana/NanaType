// Xuan paper as a faint stain over a component's or the log's own colour:
// clouds, screen marks and long fibres. params0.x: 1 washes far hills across
// the foot of the log; a component tall enough has two in its lower right.
// Static.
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
// One ridge: densest along its skyline, dissolving into mist below.
fn hill(p: vec2<f32>, top: f32, tall: f32, k: f32) -> f32 {
    let x = p.x*.0105 + k;
    let y = p.y - top - tall*(noise(vec2(x, k)) + .30*noise(vec2(x*3.1, k)));
    return smoothstep(-1.6, 1.6, y)*exp(-max(y, 0.)/(tall*.62));
}
// Two hills far off, in one pale wash. x the way in from the right edge, y the
// height above the foot; each is densest along its skyline.
fn far(x: f32, y: f32, soak: f32) -> f32 {
    let u = vec2(x - 74., x - 196.)/vec2(58., 44.); let v = vec2(x - 30., x - 136.)/vec2(46., 42.);
    let a = 60.*exp(-u.x*u.x) + 25.*exp(-u.y*u.y) + 2.*sin(x*.071);
    let b = 25.*exp(-v.x*v.x) + 27.*exp(-v.y*v.y) + 1.4*sin(x*.093 + 2.);
    let k = vec2(a, b) + vec2(26., -20.)*(soak - .5);
    let w = smoothstep(vec2(-1.8), vec2(1.8), k - y)*clamp(vec2(y)/max(k, vec2(8.)), vec2(0.), vec2(1.));
    return (.17*w.x + .24*w.y)*(.80 + .40*soak);
}
fn effect(i: EffectInput) -> vec4<f32> {
    let p = i.uv*i.size; let s = i.size;
    let cloud = noise(p*vec2(.011, .015))*.62 + noise(p*vec2(.037, .052) + 9.)*.38;
    let splint = .5 + .5*cos(p.y*2.5133);
    let tie = 1. - smoothstep(.2, 1.3, abs(fract(p.x/31.) - .5)*31.);
    let hairs = max(fibre(p, 38., .3), fibre(p, 61., 5.7));
    var a = .048*(1. - cloud) + .006*splint + .011*tie + .075*hairs;
    if (i.params0.x > .5) {
        a += .045*hill(p, s.y - 176., 92., 2.) + .060*hill(p, s.y - 104., 66., 11.);
    }
    if (i.params0.x < .5 && s.y > 95.) {
        let w = far(s.x - p.x, s.y - p.y, cloud); let o = w + a*(1. - w);
        return vec4(mix(vec3(.11, .10, .085), vec3(.033, .040, .043), w/max(o, 1e-4)), o);
    }
    return vec4(vec3(.11, .10, .085), a);
}
