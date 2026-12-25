// A meter of points of light, lit as far as it has come. Static.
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
    let p = i.uv*i.size; let mid = i.size.y*.5;
    let n = max(1., floor(i.size.x/4.9)); let gap = i.size.x/n; let k = floor(p.x/gap);
    let on = step((k + .5)/n, i.progress); let h = hash(k, 3.);
    let y = mid + (h - .5)*min(1.8, i.size.y*.12);
    let r = min(mid, 5.2);
    let o = mote(length(p - vec2((k + .5)*gap, y)), mix(r*.75, r*(.85 + .15*h), on), mix(.55, 1., on));
    let head = length(p - vec2(clamp(i.progress*i.size.x, r, i.size.x - r), mid));
    return best(mote(head, mid, step(.001, i.progress)), o);
}
