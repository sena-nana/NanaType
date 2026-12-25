// Points of light. params0.x: 0 a meter, lit as far as it has come; 1 fourteen
// of them, one a line of the verse, going out in order; 2 a ring round a face.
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
    if (i.params0.x > 1.5) {
        // Two rings turning against each other.
        let v = p - i.size*.5; let turn = atan2(v.y, v.x)/6.2831853 + .5; let r = length(v);
        let a = fract(turn + i.phase)*15.; let b = fract(turn - i.phase + .02)*11.;
        let ka = hash(floor(a), 5.); let kb = hash(floor(b), 9.);
        let da = length(vec2((fract(a) - .5 - (ka - .5)*.4)*6.2831853*r/15., r - i.size.x*(.40 + .055*ka)));
        let db = length(vec2((fract(b) - .5 - (kb - .5)*.4)*6.2831853*r/11., r - i.size.x*(.41 + .055*kb)));
        let ta = .65 + .35*sin(6.2831853*(i.phase*5. + ka)); let tb = .65 + .35*sin(6.2831853*(i.phase*4. + kb));
        return best(mote(da, 2.4 + 2.2*ka, ta), mote(db, 2.2 + 2.4*kb, tb));
    }
    if (i.params0.x > .5) {
        // Three quatrains and a couplet, parted by wider gaps.
        let gap = i.size.x/16.5; let u = p.x/gap - .5;
        let s = step(4.35, u) + step(9., u) + step(13.65, u);
        let n = clamp(round(u - s*.65), 0., 13.);
        let at = n + .65*(step(3.5, n) + step(7.5, n) + step(11.5, n));
        let run = (1. - i.progress)*14.; let left = clamp(n + 1. - run, 0., 1.);
        return mote(length(vec2((u - at)*gap, p.y - mid)), mix(3.6, min(5.5, mid), left), mix(.55, .65 + .35*left, step(.001, left)));
    }
    let n = max(1., floor(i.size.x/4.9)); let gap = i.size.x/n; let k = floor(p.x/gap);
    let on = step((k + .5)/n, i.progress); let h = hash(k, 3.);
    let y = mid + (h - .5)*min(1.8, i.size.y*.12);
    let r = min(mid, 5.2);
    let o = mote(length(p - vec2((k + .5)*gap, y)), mix(r*.75, r*(.85 + .15*h), on), mix(.55, 1., on));
    let head = length(p - vec2(clamp(i.progress*i.size.x, r, i.size.x - r), mid));
    return best(mote(head, mid, step(.001, i.progress)), o);
}
