// A book cover: dark cloth with gold leaf laid in two rules along the top and
// bottom, and a few flakes left where the leaf was trimmed. The middle stays
// plain for the text.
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
// Straight alpha over what is already in "b".
fn over(b: vec4<f32>, c: vec3<f32>, a: f32) -> vec4<f32> {
    let o = a + b.a*(1. - a);
    return vec4((c*a + b.rgb*b.a*(1. - a))/max(o, .0001), o);
}
fn effect(i: EffectInput) -> vec4<f32> {
    let p = i.uv*i.size; let s = i.size; let gold = i.accent.rgb;
    // Cloth: crossed threads, uneven yarn, and a warm lamp at the upper left.
    let weave = cos(p.x*2.0944)*cos(p.y*2.0944);
    let slub = noise(p*vec2(.09, .9)) + noise(p*vec2(.9, .07)) - 1.;
    var o = vec4(vec3(.62, .52, .60), max(0., .012 + .009*weave + .012*slub));
    let lamp = max(0., 1. - length(p*vec2(1./min(s.x*.8, 340.), 1./min(s.y*1.1, 230.))));
    o = over(o, gold*vec3(1., .86, .70), lamp*lamp*.045);
    let e = min(min(p.x, s.x - p.x), min(p.y, s.y - p.y));
    o = over(o, vec3(.003, .002, .004), .34*(1. - smoothstep(0., 16., e)));

    // Trimmings: torn flakes, along the margin by two opposite corners.
    let cell = floor(p/17.); let k = hash(cell + 5.); let m = hash(cell + 61.);
    let far = min(length((p - vec2(s.x, 0.))*vec2(.62, 1.)), length((p - vec2(0., s.y))*vec2(.62, 1.)));
    let near = 1. - smoothstep(12., clamp(s.y*.62, 34., 120.), far);
    let v = p - (cell + .25 + .5*vec2(m, fract(m*7.3)))*17.;
    let turn = vec2(v.x*.8 + v.y*(k - .5), v.y*.8 - v.x*(m - .5));
    let flake = max(abs(turn.x), abs(turn.y)*1.7) + abs(turn.x + turn.y)*.35 - (.35 + 1.15*fract(k*9.1));
    let lit = .55 + .9*fract(k*23.7);
    o = over(o, gold*lit, (1. - smoothstep(-.35, .55, flake))*step(k, near*.62)*(1. - smoothstep(11., 15., e))*.85);

    // Two rules at each end. The leaf is crinkled, so it glints in patches and
    // wears thin here and there; it dims away from the lamp.
    let y = min(p.y, s.y - p.y);
    let rule = (1. - smoothstep(.35, 1.05, abs(y - 4.7)));
    let hair = (1. - smoothstep(.1, .8, abs(y - 7.7)))*.55;
    let crinkle = noise(vec2(p.x*.075, p.y*.6)); let grain = noise(p*vec2(.9, 1.3));
    let glint = smoothstep(.62, .95, crinkle*.7 + grain*.3);
    let sheen = mix(1.12, .74, clamp(i.uv.x*.6 + i.uv.y*.5, 0., 1.));
    let worn = 1. - .55*smoothstep(.60, .80, noise(vec2(p.x*.13 + 9., p.y*.4)))*grain;
    o = over(o, vec3(.004, .003, .004), (1. - smoothstep(.2, 1.1, abs(y - 6.0)))*.45);
    let leaf = mix(gold*(.55 + .55*crinkle + .18*grain)*sheen, vec3(1., .90, .66), glint*.8);
    return over(o, leaf, max(rule, hair)*worn);
}
