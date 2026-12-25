// Fourteen points of light, one a line of the verse, going out in order.
// Three quatrains and a couplet, parted by wider gaps. Static.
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
fn effect(i: EffectInput) -> vec4<f32> {
    let p = i.uv*i.size; let mid = i.size.y*.5;
    let gap = i.size.x/16.5; let u = p.x/gap - .5;
    let s = step(4.35, u) + step(9., u) + step(13.65, u);
    let n = clamp(round(u - s*.65), 0., 13.);
    let at = n + .65*(step(3.5, n) + step(7.5, n) + step(11.5, n));
    let run = (1. - i.progress)*14.; let left = clamp(n + 1. - run, 0., 1.);
    return mote(length(vec2((u - at)*gap, p.y - mid)), mix(3.6, min(5.5, mid), left), mix(.55, .65 + .35*left, step(.001, left)));
}
