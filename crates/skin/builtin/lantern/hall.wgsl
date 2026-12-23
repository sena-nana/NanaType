// The message log's wall: dark lacquer, lamplight from the upper right, and
// the shadow of a window lattice in it that dissolves on the way down. Static.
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
fn effect(i: EffectInput) -> vec4<f32> {
    let p = i.uv*i.size; let s = i.size; let q = min(p, s - p); let e = min(q.x, q.y);
    let sheen = noise(p*vec2(.008, .016) + 3.);
    let v = p - vec2(s.x - 66., 30.);
    let fall = max(0., 1. - length(v/vec2(s.x*.95, min(520., s.y*.85))));
    // Lozenges stretched along the slant of the light; blur grows with throw.
    let u = vec2(p.x + p.y*.30, p.y*.62)/46.;
    let w = abs(fract(vec2(u.x + u.y, u.x - u.y)) - .5);
    let throwing = clamp(p.y/300., 0., 1.);
    let bar = 1. - smoothstep(.03 + .02*throwing, .10 + .20*throwing, min(w.x, w.y));
    let lit = fall*fall*(.125 + .05*sheen);
    var o = vec4(vec3(1., .30, .075), lit*(1. - .42*bar*(1. - throwing*.6)));
    let gloss = max(0., 1. - length((p - vec2(12.))/vec2(s.x*.55, 90.)));
    o = over(o, vec3(1., .62, .48), gloss*gloss*(.02 + .04*sheen));
    return over(o, vec3(.003, .001, .001), .55*(1. - smoothstep(4., 26., e)));
}
