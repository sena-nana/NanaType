// LANTERNS AT NIGHT: a lacquered board with a flat cinnabar edge, a gilt band
// along the top, and a bracket drawn as one red line. The two
// lanterns on the pole are their own small program (lamp.wgsl); here is only
// the light they throw. Static.
// Logical pixels throughout; linear, straight alpha out.
const LAMP = vec3(1., .30, .075);
fn aa(d: f32) -> f32 { return 1. - smoothstep(-.65, .65, d); }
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
fn rect(p: vec2<f32>, c: vec2<f32>, h: vec2<f32>, r: f32) -> vec3<f32> {
    let v = p - c; let q = abs(v) - h + r; let sg = select(vec2(-1.), vec2(1.), v > vec2(0.));
    if (q.x > 0. && q.y > 0.) { let l = length(q); return vec3(l - r, q*sg/l); }
    return select(vec3(q.y - r, 0., sg.y), vec3(q.x - r, sg.x, 0.), q.x > q.y);
}
fn effect(i: EffectInput) -> vec4<f32> {
    let p = i.uv*i.size; let s = i.size; let gilt = i.border.rgb; let red = vec3(.462, .032, .028);
    // The box sits below 56px of headroom where the lanterns hang.
    let mid = vec2(s.x*.5, (s.y + 52.)*.5); let half = vec2(s.x*.5 - 6., (s.y - 60.)*.5);
    let d = rect(p, mid, half, 5.);
    let k = clamp((p - mid + half)/(2.*half), vec2(0.), vec2(1.));
    let sheen = noise(p*vec2(.009, .021) + 3.);
    // Lacquer: near black at the lower left, deep brown under the lanterns.
    var c = i.base.rgb*mix(vec3(1.15, .95, .90), vec3(.45, .38, .42), k.y);
    c *= .82 + .36*sheen;
    c += vec3(.030, .017, .013)*(1. - smoothstep(0., .5, length(vec2(k.x*1.3 - .16, k.y*.8 - .1))))*(.5 + .5*sheen);
    let fall = max(0., 1. - length((p - vec2(s.x - 88., 104.))/vec2(330., 210.)));
    c += LAMP*fall*fall*(.095 + .035*sheen);
    c *= 1. - .55*smoothstep(-24., -9., d.x);
    // A carved lattice between two gilt rules, its cut faces lit from above.
    let span = aa(abs(p.x - s.x*.5) - s.x*.5 + 21.);
    let q = vec2(abs(fract((p.x - s.x*.5)/12.)*12. - 6.), p.y - 73.);
    let cross = (q.x + abs(q.y) - 6.)*.7071;
    let band = aa(abs(q.y) - 6.6)*span;
    c = mix(c, c*.45, band);
    let glow = .62 + 1.1*fall*fall;
    c = mix(c, gilt*glow*select(.62, .34, q.y*cross > 0.), (1. - smoothstep(.15, 1.25, abs(cross)))*band);
    c = mix(c, gilt*glow*.9, (1. - smoothstep(.2, 1.3, q.x*.8 + abs(q.y)))*band);
    let rule = p.y - 81.4;
    c = mix(c, gilt, aa(abs(rule) - .65)*span);
    // Key-fret corners inside the gilt bead.
    let f = half - 12.5 - abs(p - mid); let m = max(f.x, f.y); let n = min(f.x, f.y);
    let fret = min(max(abs(n - 5.5) - .1, m - 21.), max(max(abs(m - 10.5) - .1, n - 10.5), 5.5 - n));
    c = mix(c, gilt*.62, aa(fret*1.2 - .3)*step(mid.y, p.y)*.8);
    // A flat cinnabar edge and one gilt line inside it.
    c = mix(c, red, aa(-d.x - 9.6));
    c = mix(c, gilt, aa(abs(d.x + 10.2) - .65));
    var alpha = aa(d.x);
    // The bracket the lanterns hang from: a flat line with gilt down its middle.
    let post = rect(p, vec2(s.x - 14., 30.), vec2(3.6, 27.6), 0.).x;
    let pole = rect(p, vec2(s.x - 122., 6.), vec2(111.6, 3.6), 0.).x;
    let beam = min(post, pole);
    c = mix(c, red, aa(beam)); alpha = max(alpha, aa(beam));
    let line = min(max(abs(p.x - s.x + 14.), max(p.y - 57., 6. - p.y)), max(abs(p.y - 6.), max(p.x - s.x + 14., s.x - 230. - p.x)));
    c = mix(c, gilt, aa(line - .65)*aa(beam));
    // Lamplight in the air above the box, and the box's own shadow.
    // Low windows hang smaller lanterns, and the light follows.
    let near = select(vec3(84., 82., 74.), vec3(56., 52., 46.), s.y <= 204.);
    let air = max(0., 1. - length((p - vec2(s.x - 84., near.x))/near.yz));
    let air2 = max(0., 1. - length((p - vec2(s.x - 168., 50.))/vec2(50., 44.)));
    let halo = .42*air*air*(3. - 2.*air) + .30*air2*air2*(3. - 2.*air2);
    let drop = .42*(1. - smoothstep(-3., 5., rect(p, mid + vec2(0., 2.), half, 5.).x));
    c = mix(c, vec3(1., .42, .15), halo*.55*alpha);
    let under = max(halo*step(p.y, 60.), drop);
    let total = alpha + (1. - alpha)*under;
    let shade = select(vec3(0.), vec3(1., .42, .15), halo > drop);
    return vec4(mix(shade, c, alpha/max(total, 1e-4)) + (hash(p) - .5)/510., total);
}
