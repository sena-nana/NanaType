// The enamel plate without its instrument, for narrow, short, portrait and
// single-line layouts. params0.y: portrait, with a brass quadrant in the free
// corner under the text. params0.w: the single line. Static.
fn aa(d: f32) -> f32 { return 1. - smoothstep(-.65, .65, d); }
fn line(d: f32, w: f32) -> f32 { return 1. - smoothstep(w - .5, w + .6, abs(d)); }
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
fn plate(p: vec2<f32>, c: vec2<f32>, h: vec2<f32>, r: f32) -> vec3<f32> {
    let v = p - c; let q = abs(v) - h + r; let sg = select(vec2(-1.), vec2(1.), v > vec2(0.));
    if (q.x > 0. && q.y > 0.) { let l = length(q); return vec3(l - r, q*sg/l); }
    return select(vec3(q.y - r, 0., sg.y), vec3(q.x - r, sg.x, 0.), q.x > q.y);
}
fn brass(x: f32, g: vec2<f32>, gold: vec3<f32>) -> vec3<f32> {
    let t = clamp(x, -1., 1.);
    let lit = max(dot(g, vec2(-.42, -.70))*t + .578*sqrt(1. - t*t), 0.);
    let hot = lit*lit*lit*lit;
    return gold*mix(vec3(.10, .09, .16), vec3(1.05), lit) + vec3(.42, .36, .24)*hot*hot;
}
fn effect(i: EffectInput) -> vec4<f32> {
    let p = i.uv*i.size; let s = i.size; let gold = i.accent.rgb; let base = i.base.rgb;
    let single = i.params0.w > .5; let m = select(4., 3., single); let bar = select(1.7, 1.3, single);
    let d = plate(p, s*.5, s*.5 - m, 12.);
    let cloud = noise(p*vec2(.013, .019))*.62 + noise(p*vec2(.037, .045) + 7.)*.38;
    var c = mix(base*vec3(1.25, 1.35, 1.75), base*vec3(.62, .72, 1.02), smoothstep(0., 1.25, i.uv.x*.55 + i.uv.y*.75));
    c *= (.84 + .34*cloud)*(1. - .5*smoothstep(-12., -2., d.x));
    if (i.params0.y > .5) {
        let v = p - s + m; let r = length(v); let r0 = min(56., s.y*.1);
        let g = v/max(r, .01); let a = atan2(v.y, v.x)*r0/7.; let fan = g.x*.51 + g.y*.86;
        c *= 1. - .5*(1. - smoothstep(-2., 9., r - r0));
        var q = gold*(.34 + .5*fan*fan)*(.85 + .3*noise(vec2(r*2.6, 3.)));
        q = mix(q, base*.35, line((a - round(a))*7.*r/r0, .2)*aa(r0 - 6. - r)*.8);
        q = mix(q, brass((r - r0 + 1.4)/1.4, g, gold), aa(r0 - 2.6 - r));
        let face = base*mix(vec3(1.4, 1.6, 2.4), vec3(.5, .6, .9), smoothstep(0., 1., r/(r0 - 9.)));
        q = mix(q, mix(face, gold, line(r - r0*.5, .2)*.5), aa(r - r0 + 9.));
        c = mix(c, q, aa(r - r0));
    }
    c = mix(c, gold, line(d.x + 2.*bar + 3.2, .1)*.28*(1. - i.params0.w));
    c = mix(c, brass((d.x + bar)/bar, d.yz, gold), aa(abs(d.x + bar) - bar));
    let a = aa(d.x);
    return vec4(c + (hash(p) - .5)/510., a);
}
