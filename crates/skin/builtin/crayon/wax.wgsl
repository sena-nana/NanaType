// Wax crayon on a component. params0.x: 0 the four sides and the paper's
// tooth, laid over its own colour; 1 the scribbled surface of a meter. params0.y:
// how far down the right side starts, clear of the log's search. Static.
const SUN = vec3(.760, .380, .066);
const LEAF = vec3(.140, .300, .165);
const ROSE = vec3(.600, .150, .105);
const SKY = vec3(.130, .310, .480);
fn hash(p: vec2<f32>) -> f32 {
    var q = fract(p * vec2(.1031, .1030));
    q += dot(q, q.yx + 33.33);
    return fract((q.x + q.y) * q.x);
}
// Value noise: x the value, yz its gradient.
fn noise(p: vec2<f32>) -> vec3<f32> {
    let i = floor(p); let f = p - i;
    let u = f*f*(3. - 2.*f); let du = 6.*f*(1. - f);
    let a = hash(i); let b = hash(i + vec2(1.,0.));
    let c = hash(i + vec2(0.,1.)); let k = a - b - c + hash(i + vec2(1.,1.));
    return vec3(a + (b-a)*u.x + (c-a)*u.y + k*u.x*u.y, du*(vec2(b-a, c-a) + k*u.yx));
}
// The value alone, for the drag marks inside a line.
fn streak(p: vec2<f32>) -> f32 {
    let i = floor(p); let f = p - i; let u = f*f*(3. - 2.*f);
    return mix(mix(hash(i), hash(i + vec2(1.,0.)), u.x),
        mix(hash(i + vec2(0.,1.)), hash(i + vec2(1.,1.)), u.x), f.y);
}
// The paper's tooth: x the height, y how much the lamp at the upper left sees.
fn tooth(p: vec2<f32>) -> vec2<f32> {
    let m = mat2x2(.57, .31, -.31, .57); let f = mat2x2(1.02, -.44, .44, 1.02);
    let a = noise(m*p); let b = noise(f*p + 11.);
    let slope = .62*(a.yz*m) + .34*(b.yz*f);
    return vec2(.62*a.x + .38*b.x, dot(slope, vec2(-.515, -.857)));
}
// Wax catches on the tooth first and fills the pits only under pressure; a
// thick layer keeps the tooth's relief as a dull shine.
fn wax(c: vec3<f32>, t: vec2<f32>, pigment: vec3<f32>, press: f32) -> vec3<f32> {
    let k = smoothstep(.98 - press, 1.30 - press, t.x + .22)*smoothstep(0., .12, press);
    let body = pigment*(1. - .20*press*press) + (pigment*.5 + .10)*t.y*.62*press;
    return mix(c, max(body, vec3(0.)), k*.94);
}
// Pressure of a hand-drawn line. x along it, y across, both in pixels: it is
// leaned on at the start, gone over a second time, and lifts at the end.
fn line(x: f32, y: f32, len: f32, w: f32, k: f32) -> f32 {
    let bow = 1.1*sin(x*.021 + k) + .5*sin(x*.067 + k*2.3);
    let grain = streak(vec2(x*.045 + k*5., y*1.25 + k));
    let ends = smoothstep(-1.5, 2.5, x)*(1. - smoothstep(len - 1., len + 3., x));
    let lift = 1. - .45*smoothstep(len*.62, len, x);
    let lean = .22*exp(-max(x, 0.)/16.);
    let first = 1. - smoothstep(w - 1.3, w + .7, abs(y - bow));
    let again = 1. - smoothstep(w*.7 - 1., w*.7 + .6, abs(y + .6*bow - w*.55*sin(x*.013 + k)));
    let back = smoothstep(len*.06, len*.12, x)*(1. - smoothstep(len*.70, len*.80, x));
    return ends*lift*(first*(.44 + .34*grain + lean) + again*back*.24);
}
// Four sides, one crayon each, drawn clockwise so every end meets a start.
fn sides(c0: vec3<f32>, t: vec2<f32>, p: vec2<f32>, s: vec2<f32>, inset: f32, w: f32, hold: f32) -> vec3<f32> {
    let low = p.y > s.y*.5; let far = p.x > s.x*.5; let gap = inset + w*2.2;
    let v = select(vec2(s.y - gap - p.y, p.x - inset), vec2(p.y - gap, s.x - inset - p.x), far);
    let rest = select(0., hold, far);
    var c = wax(c0, t, select(LEAF, SKY, far), line(v.x - rest, v.y, s.y - 2.*gap - rest, w, select(4.1, 2.2, far)));
    let h = select(vec2(p.x - gap, p.y - inset), vec2(s.x - gap - p.x, s.y - inset - p.y), low);
    c = wax(c, t, select(SUN, ROSE, low), line(h.x, h.y, s.x - 2.*gap, w, select(.7, 3.3, low)));
    return c;
}
fn effect(i: EffectInput) -> vec4<f32> {
    let p = i.uv*i.size; let s = i.size; let t = tooth(p);
    if (i.params0.x > .5) {
        // Bare paper between the strokes and in the pits.
        let zig = abs(fract((p.x + p.y*.9 + .8*sin(p.y*.9))/4.8) - .5)*2.;
        return vec4(vec3(1., .965, .863), clamp(.50*smoothstep(.62, .84, zig) + .42*(1. - smoothstep(.30, .44, t.x)), 0., .72));
    }
    let c = i.base.rgb*(.978 + .030*t.y + .012*(t.x - .5));
    return vec4(sides(c, t, p, s, 5.5, 1.75, i.params0.y), 1.);
}
