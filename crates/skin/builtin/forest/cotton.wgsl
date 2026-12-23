// Cotton paper laid over a component's own colour: tooth lit from the upper
// left, a few curled fibres. params0.x: 0 a sheet sunk in a mat, whose rim
// shades it; 1 the bare board behind the message log.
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
// Straight alpha over what is already in "b".
fn over(b: vec4<f32>, c: vec3<f32>, a: f32) -> vec4<f32> {
    let o = a + b.a*(1. - a);
    return vec4((c*a + b.rgb*b.a*(1. - a))/max(o, .0001), o);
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
    let p = i.uv*i.size; let s = i.size; let q = min(p, s - p); let e = min(q.x, q.y);
    let board = i.params0.x > .5; let dark = vec3(.045, .080, .040);
    let scale = select(vec2(.62, .80), vec2(1.0), board);
    let tooth = noise(p*scale) - noise(p*scale + vec2(.42, .58));
    var o = vec4(select(dark, vec3(1.), tooth > 0.), abs(tooth)*select(.050, .075, board));
    o = over(o, dark, (fibre(p, 31.) + fibre(p.yx + 9., 19.)*.6)*.11);
    if (board) {
        let sun = max(0., 1. - length(p/vec2(s.x*.9, 420.)));
        o = over(o, vec3(1., 1., .90), sun*sun*.30);
        return over(o, dark, .16*(1. - smoothstep(0., 16., e)));
    }
    // The mat's inner edge: shade on the lit side, a bright core opposite.
    let sheet = step(5., e); let lee = min(p.x, p.y); let far = min(s.x - p.x, s.y - p.y);
    o = over(o, dark, sheet*.17*(1. - smoothstep(5., 11., lee)));
    let bevel = 1. - smoothstep(.4, 1.1, abs(e - 5.3));
    return over(o, select(dark, vec3(1.), far < lee), bevel*select(.22, .75, far < lee));
}
