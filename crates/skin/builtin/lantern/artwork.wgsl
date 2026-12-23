// LANTERNS AT NIGHT: a lacquered board in a cinnabar wood frame, gilt lattice
// along the top, and a bracket on its right post that carries a pole. The two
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
// A half-round bar of colour c: x across it (-1 to 1), g the way out, lit from
// the upper left like every shadow in the skin.
fn round_bar(x: f32, g: vec2<f32>, c: vec3<f32>, gloss: vec3<f32>) -> vec3<f32> {
    let t = clamp(x, -1., 1.);
    let lit = max(dot(g, vec2(-.42, -.70))*t + .578*sqrt(1. - t*t), 0.);
    let hot = lit*lit*lit*lit;
    return c*mix(.16, 1.25, lit) + gloss*hot*hot;
}
fn effect(i: EffectInput) -> vec4<f32> {
    let p = i.uv*i.size; let s = i.size; let gilt = i.border.rgb; let red = i.accent.rgb;
    let shine = vec3(.40, .33, .19);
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
    c = mix(c, round_bar(rule/1.1, vec2(0., 1.), gilt, shine), aa(abs(rule) - .9)*span);
    // Key-fret corners inside the gilt bead.
    let f = half - 12.5 - abs(p - mid); let m = max(f.x, f.y); let n = min(f.x, f.y);
    let fret = min(max(abs(n - 5.5) - .1, m - 21.), max(max(abs(m - 10.5) - .1, n - 10.5), 5.5 - n));
    c = mix(c, gilt*.62, aa(fret*1.2 - .3)*step(mid.y, p.y)*.8);
    // Cinnabar over wood: grain runs with each rail and shows as wear.
    let run = select(p, p.yx, abs(d.y) > .7);
    let grain = noise(run*vec2(.05, .9));
    let wood = round_bar((d.x + 4.8)/6.2, d.yz, red*(.72 + .55*grain)*(1. + .7*fall*fall), vec3(.17, .09, .07));
    c = mix(c, wood, aa(-d.x - 9.6));
    c = mix(c, round_bar((d.x + 10.4)/1.3, d.yz, gilt, shine), aa(abs(d.x + 10.4) - 1.3));
    var alpha = aa(d.x);
    // The post at the right corner and the pole it holds.
    let post = rect(p, vec2(s.x - 14., 33.), vec2(3.6, 30.), 1.);
    let pole = rect(p, vec2(s.x - 120., 6.), vec2(108., 3.4), 1.);
    let grip = min(rect(p, vec2(s.x - 14., 6.), vec2(6., 5.4), 1.5).x, rect(p, vec2(s.x - 14., 56.), vec2(6., 3.), 1.5).x);
    let beam = min(post.x, pole.x);
    if (beam < 1. || grip < 1.) {
        let across = select(vec3((p.x - s.x + 14.)/3.6, 1., 0.), vec3((p.y - 6.)/3.4, 0., 1.), pole.x < post.x);
        let stick = round_bar(across.x, across.yz, red*(.80 + .4*noise(select(p.yx, p, pole.x < post.x)*vec2(.05, .9))), vec3(.17, .09, .07));
        c = mix(c, stick, aa(beam)); alpha = max(alpha, aa(beam));
        c = mix(c, round_bar((p.x - s.x + 14.)/6., vec2(1., 0.), gilt, shine), aa(grip)); alpha = max(alpha, aa(grip));
    }
    // Turned gilt end of the pole, and the rings the cords are tied to.
    let kv = p - vec2(s.x - 230., 6.); let kl = length(kv);
    let rings = min(max(abs(p.x - s.x + 84.) - 3., abs(p.y - 6.) - 4.2), max(abs(p.x - s.x + 168.) - 2.4, abs(p.y - 6.) - 4.2));
    c = mix(c, round_bar((p.y - 6.)/4.4, vec2(0., 1.), gilt, shine), aa(rings)); alpha = max(alpha, aa(rings));
    c = mix(c, round_bar(kl/5.4, kv/max(kl, .01), gilt, shine), aa(kl - 5.2)); alpha = max(alpha, aa(kl - 5.2));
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
