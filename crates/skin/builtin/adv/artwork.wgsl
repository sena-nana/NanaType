// ADV: a cinema letterbox. The black mask comes up out of the picture along
// one unbroken curve, and a drawn metal wire marks where the lines begin; the
// name stands above it and nothing ever crosses it. Static.
// Logical pixels throughout; linear, straight alpha out.
fn hash(p: vec2<f32>) -> f32 {
    var q = fract(p * vec2(.1031, .1030));
    q += dot(q, q.yx + 33.33);
    return fract((q.x + q.y) * q.x);
}
fn effect(i: EffectInput) -> vec4<f32> {
    let p = i.uv*i.size; let s = i.size;
    // params0.x: 1 name above the wire, in small windows; 2 no name, wire at
    // the edge. Small masks have no soft top, so the name never floats.
    let small = i.params0.x > .5;
    let wire = select(66., select(40., 3., i.params0.x > 1.5), small);
    let rise = p.y/17.;
    let soft = 1. - exp(-rise*sqrt(rise));
    let depth = 1. - i.uv.y;
    var a = select(soft, 1., small)*(.955 - .075*depth*depth);

    // Light runs along the wire and thins out toward both ends.
    let u = i.uv.x*2. - 1.;
    let ends = clamp((1. - abs(u))/.30, 0., 1.); let taper = ends*ends*(3. - 2.*ends);
    let glint = .74 + .26*cos((i.uv.x - .24)*9.4);
    // The mask is cool black; the wire's light grazes the top of it.
    let y = p.y - wire;
    var c = mix(vec3(.0040, .0040, .0056), vec3(.0013, .0013, .0018), smoothstep(0., 1., i.uv.y));
    c += vec3(.0100, .0104, .0118)*taper*glint*exp(-max(y, 0.)*.055)*step(0., y);
    // Lit above, shaded below, with a hair of shadow on the mask.
    let top = clamp(1.05 - abs(y - .5), 0., 1.); let low = clamp(1.05 - abs(y - 1.5), 0., 1.);
    let k = clamp(top + .62*low, 0., 1.)*taper*mix(.62, .96, glint);
    c *= 1. - .6*taper*exp(-(y - 3.)*(y - 3.)*.5);
    c = mix(c, mix(vec3(.30, .31, .35), vec3(.92, .94, 1.), top), k/max(a + k*(1. - a), .001));
    a = a + k*(1. - a);
    // Fixed grain on both: the curve is long enough to band without it.
    let n = hash(p) - .5;
    return vec4(max(c + n/420., vec3(0.)), clamp(a + n*.010*step(a, .99)*step(.003, a), 0., 1.));
}
