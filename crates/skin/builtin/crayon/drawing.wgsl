// A child's drawing in wax crayon: four sides, a sun and a flower, with the
// paper's tooth showing wherever the hand was light. params0.x: 1 leaves the
// drawing out, 2 shrinks it into the bottom corners. Static.
// Logical pixels throughout; linear, straight alpha out. paper.wgsl holds the
// same page for message bubbles.
const SUN = vec3(.760, .380, .066);
const LEAF = vec3(.140, .300, .165);
const ROSE = vec3(.600, .150, .105);
const SKY = vec3(.130, .310, .480);
fn aa(d: f32) -> f32 { return 1. - smoothstep(-.65, .65, d); }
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
fn sides(c0: vec3<f32>, t: vec2<f32>, p: vec2<f32>, s: vec2<f32>, inset: f32, w: f32) -> vec3<f32> {
    let low = p.y > s.y*.5; let far = p.x > s.x*.5; let gap = inset + w*2.2;
    let v = select(vec2(s.y - gap - p.y, p.x - inset), vec2(p.y - gap, s.x - inset - p.x), far);
    var c = wax(c0, t, select(LEAF, SKY, far), line(v.x, v.y, s.y - 2.*gap, w, select(4.1, 2.2, far)));
    let h = select(vec2(p.x - gap, p.y - inset), vec2(s.x - gap - p.x, s.y - inset - p.y), low);
    c = wax(c, t, select(SUN, ROSE, low), line(h.x, h.y, s.x - 2.*gap, w, select(.7, 3.3, low)));
    return c;
}
fn oval(p: vec2<f32>, r: vec2<f32>) -> f32 { return 1. - smoothstep(.86, 1.06, length(p/r)); }
// Back-and-forth filling: q is turned so x runs along the crayon's travel.
fn filled(q: vec2<f32>, k: f32) -> f32 {
    return .46 + .30*sin(q.y*2.05 + q.x*.12 + k);
}
fn seg(p: vec2<f32>, a: vec2<f32>, b: vec2<f32>, w: f32) -> f32 {
    let v = b - a; let h = clamp(dot(p - a, v)/dot(v, v), 0., 1.);
    return (1. - smoothstep(w - .8, w + .7, length(p - a - v*h)))*(.86 - .28*h);
}
fn sun(c: vec3<f32>, t: vec2<f32>, q: vec2<f32>) -> vec3<f32> {
    let r = length(q)*(1. + .04*sin(q.x*.35)); let turned = vec2(q.x*.82 + q.y*.57, q.y*.82 - q.x*.57);
    let ring = (1. - smoothstep(.7, 2., abs(r - 13.)))*.80;
    // Eight rays from one, every other one shorter.
    let turn = atan2(q.y, q.x)/6.283185*8. + .15; let id = floor(turn + .5); let a = (turn - id)*.785398;
    let ray = seg(vec2(cos(a), sin(a))*r, vec2(17.6, 0.), vec2(22. + 2.4*cos(id*3.14159), .7*sin(id*1.7)), 1.25);
    return wax(c, t, SUN, max(filled(turned, 1.)*step(r, 13.), max(ring, ray)));
}
// Rooted at the origin, growing up to a bloom at (-7, -76).
fn flower(c0: vec3<f32>, t: vec2<f32>, q: vec2<f32>) -> vec3<f32> {
    let bend = q.x + 7.*q.y*q.y/4900.;
    let stem = (1. - smoothstep(.9, 2.2, abs(bend)))*step(-68., q.y)*(1. - smoothstep(-2., 2., q.y));
    let l1 = q - vec2(-13., -26.); let l2 = q - vec2(9., -42.);
    let a = vec2(l1.x*.95 + l1.y*.31, l1.y*.95 - l1.x*.31); let b = vec2(l2.x*.93 - l2.y*.36, l2.y*.93 + l2.x*.36);
    let leaf = max(oval(a, vec2(12.5, 5.))*filled(a, 2.), oval(b, vec2(11.5, 4.6))*filled(b, 5.));
    var c = wax(c0, t, LEAF*(1. - .3*stem), max(stem*.80, leaf));
    // Five petals folded from one, filled outward from the heart.
    let f = q - vec2(-7., -76.); let turn = (atan2(f.x, -f.y)/6.283185)*5.; let id = floor(turn + .5);
    let k = (turn - id)*1.256637; let r = length(f); let e = vec2(sin(k), cos(k))*r;
    let d = length((e - vec2(0., 11.5))/vec2(7.4, 9.4)); let rim = 1. - smoothstep(.05, .17, abs(d - .93));
    let petal = (1. - smoothstep(.88, 1.05, d))*(.50 + .26*sin(e.x*2.1 + id*1.9));
    let heart = SUN*(1. - .45*(1. - smoothstep(.4, 1.5, abs(r - 5.2))));
    let bloom = mix(vec3(.700, .210, .165), ROSE, rim);
    return wax(c, t, select(bloom, heart, r < 6.2), select(max(petal, rim*.68), .72 + .14*sin(f.x*2.2 + f.y), r < 6.2));
}
fn effect(i: EffectInput) -> vec4<f32> {
    let p = i.uv*i.size; let s = i.size;
    let compact = i.params0.x > .5 && i.params0.x < 1.5; let narrow = i.params0.x > 1.5;
    // Drawing paper: warm white with a lit tooth.
    let t = tooth(p);
    var c = i.base.rgb*(.985 + .030*t.y + .012*(t.x - .5));
    // Small plates keep the sides out of the text's way.
    let tight = narrow || s.y < 80.;
    c = sides(c, t, p, s, select(11.5, 6.5, tight), select(2.7, 2.1, tight));
    let portrait = s.y > s.x;
    if (!compact && (narrow || portrait || s.x > 420.)) {
        let k = select(1., .48, narrow);
        let sky = select(select(vec2(s.x - 63., 43.), vec2(43., s.y - 75.), portrait), vec2(34., s.y - 38.), narrow);
        let root = select(select(vec2(s.x - 66., s.y - 32.), vec2(s.x - 50., s.y - 26.), portrait), vec2(s.x - 32., s.y - 16.), narrow);
        // Coordinates shrink but the tooth does not: it is the same paper.
        c = sun(c, t, (p - sky)/k);
        c = flower(c, t, (p - root)/k);
        c = wax(c, t, SKY, seg(p, vec2(32., s.y - 25.), vec2(70., s.y - 31.), 1.7)*.70*smoothstep(1., 2., abs(p.x - 52.)));
    }
    let q = abs(p - s*.5) - s*.5 + vec2(7.);
    return vec4(c, aa(length(max(q, vec2(0.))) + min(max(q.x, q.y), 0.) - 6.5));
}
