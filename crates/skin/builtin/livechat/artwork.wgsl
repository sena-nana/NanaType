// A frosted white card with a thin breath of blue light round its edge and one
// hairline under the header that joins the name and the on-air badge. Static;
// the typing dots are their own program (typing.wgsl).
// params0.x: 0 the full card, 1 portrait with the header at the foot, 2
// compact, 3 single line; params0.y: no header at all.
// Logical pixels throughout; linear, straight alpha out.
fn aa(d: f32) -> f32 { return 1. - smoothstep(-.65, .65, d); }
fn hash(p: vec2<f32>) -> f32 {
    var q = fract(p * vec2(.1031, .1030));
    q += dot(q, q.yx + 33.33);
    return fract((q.x + q.y) * q.x);
}
fn effect(i: EffectInput) -> vec4<f32> {
    let p = i.uv*i.size; let s = i.size; let accent = i.accent.rgb;
    let full = i.params0.x < .5; let portrait = i.params0.x > .5 && i.params0.x < 1.5;
    // The full card points its upper left corner at the avatar.
    let r = select(17., select(17., 3.5, p.x < s.x*.5 && p.y < s.y*.5), full);
    let b = s*.5 - vec2(.5); let q = abs(p - s*.5) - b + r;
    let edge = length(max(q, vec2(0.))) + min(max(q.x, q.y), 0.) - r;
    let in = max(-edge, 0.);

    // Milk glass: white in the middle, blue where the light grazes the rim,
    // a little more of it along the top left.
    let lean = clamp(1. - i.uv.y*.55 - i.uv.x*.30, .30, 1.);
    var tint = .012 + .20*exp(-in*.34)*lean + .055*exp(-in*.075)*lean;
    if (i.params0.y < .5 && i.params0.x < 2.5) {
        let y = select(p.y, s.y - 20. - p.y, portrait); let foot = 38.;
        // The header is a paler pool that ends at the hairline.
        tint += .050*(1. - smoothstep(foot - .6, foot + .6, y))*mix(.75, 1., clamp(y/foot, 0., 1.));
        let ends = smoothstep(14., 60., p.x)*smoothstep(14., 60., s.x - p.x);
        tint += (1. - smoothstep(.1, .95, abs(y - foot)))*.16*ends;
    }
    tint += (hash(floor(p*2.)) - .5)*.009;
    var c = mix(vec3(1.), accent, clamp(tint, 0., 1.));
    // Cut edge: a white bevel inside a pale line.
    c = mix(c, vec3(1.), (1. - smoothstep(.2, 1.2, abs(in - 1.7)))*.85*lean);
    c = mix(c, mix(i.border.rgb, accent, .10), 1. - smoothstep(.35, 1.25, in));
    return vec4(c + (hash(p) - .5)/510., aa(edge));
}
