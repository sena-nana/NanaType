// Points of light round a face: two rings turning against each other.
const GOLD = vec3<f32>(1., .765, .407);
fn hash(n: f32, s: f32) -> f32 {
    var q = fract(vec2(n, s)*vec2(.1031, .1030)); q += dot(q, q.yx + 33.33);
    return fract((q.x + q.y)*q.x);
}
// A mote "d" away: a white heart in a gold halo of radius "r".
fn mote(d: f32, r: f32, a: f32) -> vec4<f32> {
    let g = max(0., 1. - d/r); let core = 1. - smoothstep(r*.16, r*.16 + 1., d);
    let q = max(core, g*g*.75);
    return vec4(mix(GOLD, vec3(1., .94, .78), core), q*a);
}
fn best(a: vec4<f32>, b: vec4<f32>) -> vec4<f32> { return select(b, a, a.a > b.a); }
fn effect(i: EffectInput) -> vec4<f32> {
    let p = i.uv*i.size;
    let v = p - i.size*.5; let turn = atan2(v.y, v.x)/6.2831853 + .5; let r = length(v);
    let a = fract(turn + i.phase)*15.; let b = fract(turn - i.phase + .02)*11.;
    let ka = hash(floor(a), 5.); let kb = hash(floor(b), 9.);
    let da = length(vec2((fract(a) - .5 - (ka - .5)*.4)*6.2831853*r/15., r - i.size.x*(.40 + .055*ka)));
    let db = length(vec2((fract(b) - .5 - (kb - .5)*.4)*6.2831853*r/11., r - i.size.x*(.41 + .055*kb)));
    let ta = .65 + .35*sin(6.2831853*(i.phase*5. + ka)); let tb = .65 + .35*sin(6.2831853*(i.phase*4. + kb));
    return best(mote(da, 2.4 + 2.2*ka, ta), mote(db, 2.2 + 2.4*kb, tb));
}
