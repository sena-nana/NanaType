// Night plate: plain indigo, a gilt edge and stars. The Milky Way is only a
// drift of finer stars, no colour, and it thins out under the text. The dial
// that covers the right corner is its own small program (dial.wgsl); nothing
// here depends on time.
// params0.x: 1 the responsive plate, 2 the stars alone, laid over a
// component's own colour. params0.w: the single line.
// Logical pixels throughout; linear, straight alpha out.
fn aa(d: f32) -> f32 { return 1. - smoothstep(-.65, .65, d); }
fn spot(c: vec2<f32>) -> f32 { return fract(sin(dot(c, vec2(127.1, 311.7)))*43758.5453); }
fn noise(q: vec2<f32>) -> f32 {
    let c = floor(q); let f = q - c; let w = f*f*(3. - 2.*f);
    return mix(mix(spot(c), spot(c + vec2(1., 0.)), w.x), mix(spot(c + vec2(0., 1.)), spot(c + vec2(1., 1.)), w.x), w.y);
}
// One star at most in each cell: x is its light, y its hue.
fn stars(s: vec2<f32>, cell: f32, share: f32, big: f32) -> vec2<f32> {
    let c = floor(s/cell);
    let d = s - (c + .1 + .8*vec2(spot(c + 1.7), spot(c + 4.1)))*cell;
    let k = spot(c + 9.2); let r = length(d);
    let core = 1. - smoothstep(big*(.3 + .5*k), big*(.3 + .5*k) + .8, r);
    let halo = max(1. - r/(big*5.), 0.);
    return vec2(step(1. - share, spot(c + 7.3))*(core + halo*halo*.28)*(.35 + .65*k), spot(c + 2.9));
}
fn effect(i: EffectInput) -> vec4<f32> {
    let p = i.uv*i.size; let s = i.size; let gold = i.accent.rgb;
    let v = dot(p - vec2(s.x - 150., s.y*.52), vec2(.436, .90));
    let band = exp(-v*v/5408.)*smoothstep(.22, .62, noise(p*.021 + 40.));
    let seen = mix(.41, 1., smoothstep(.34, .78, i.uv.x));
    let a = stars(vec2(p.x*.83 + p.y*.56, p.y*.83 - p.x*.56), 8., .07 + .42*band, .42);
    let b = stars(vec2(p.x*.94 - p.y*.34, p.y*.94 + p.x*.34) + 13., 31., .34, .85);
    let warm = vec3(1., .80, .52); let cool = vec3(.68, .76, 1.);
    let la = a.x*.34*seen; let lb = b.x*.80*seen;
    let ca = mix(cool, warm, step(.65, a.y)); let cb = mix(cool, warm, step(.60, b.y));
    if (i.params0.x > 1.5) {
        let l = clamp(max(la, lb)*.62, 0., 1.);
        return vec4(select(ca, cb, lb > la), l);
    }
    let own = i.params0.x < .5; let single = i.params0.w > .5;
    let lo = select(vec2(select(4., 3., single)), vec2(6., 16.), own);
    let hi = s - select(vec2(select(4., 3., single)), vec2(20., 12.), own);
    let mid = (lo + hi)*.5; let half = (hi - lo)*.5; let k = (p - lo)/(hi - lo);
    let q = abs(p - mid) - half + 7.;
    let d = length(max(q, vec2(0.))) + min(max(q.x, q.y), 0.) - 7.;
    var c = mix(vec3(.0225, .0145, .108), vec3(.0060, .0045, .026), smoothstep(.1, 1., k.x*.45 + k.y*.75));
    c += (ca*la + cb*lb)*aa(d + 5.);
    // The edge catches the light upper left and dims towards the lower right.
    let lit = clamp(1. - (k.x*.5 + k.y*.5)*1.5, 0., 1.) + .35*smoothstep(.8, 1., k.x*.5 + k.y*.5);
    c = mix(c, gold, (1. - smoothstep(.0, .8, abs(d + 5.)))*.22*(1. - i.params0.w));
    c = mix(c, mix(gold*.45, vec3(1., .82, .50), clamp(lit, 0., 1.)), aa(abs(d + .7) - .7));
    let face = aa(d);
    let u = abs(p - vec2(0., 4.) - mid) - half + 10.;
    let sh = select(0., .40*(1. - smoothstep(-4., 8., length(max(u, vec2(0.))) - 10.)), own);
    let total = face + (1. - face)*sh;
    return vec4(c*face/max(total, 1e-4) + (spot(p) - .5)/510., total);
}
