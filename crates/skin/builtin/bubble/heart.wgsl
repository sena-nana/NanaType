// The jelly heart stuck on the bubble's corner. It rests until a line arrives,
// then squashes, springs and settles within .6s: the skin's only motion.
// Drawn in a 68px field that scales with the layer.
fn aa(d: f32) -> f32 { return 1. - smoothstep(-.65, .65, d); }
// Exact heart, one unit tall from its point at the origin, y up.
fn heart(v: vec2<f32>) -> f32 {
    let p = vec2(abs(v.x), v.y);
    let k = p - .5*max(p.x + p.y, 0.);
    let low = sqrt(min(dot(p - vec2(0., 1.), p - vec2(0., 1.)), dot(k, k)))*sign(p.x - p.y);
    return select(low, length(p - vec2(.25, .75)) - .3535534, p.x + p.y > 1.);
}
fn effect(i: EffectInput) -> vec4<f32> {
    let scale = i.size.x/68.;
    let k = clamp(i.line_age/.6, 0., 1.); let rest = (1. - k)*(1. - k);
    let swing = sin(k*15.707963)*rest;
    let ca = 1. - .5*(.24 + .13*swing)*(.24 + .13*swing); let sa = .24 + .13*swing;
    let v = i.uv*68. - vec2(34., 35. - 5.*abs(swing));
    let h = vec2(ca*v.x + sa*v.y, sa*v.x - ca*v.y)/vec2(1. + .11*swing, 1. - .13*swing);
    let d = heart(h/38. + vec2(0., .53))*38.;
    let plum = i.border.rgb; let pink = i.accent.rgb;
    let e = d*scale;
    // The same jelly as the bubble, held against the lamp.
    let lit = clamp(.55 - h.x*.018 + h.y*.022, 0., 1.);
    var c = mix(pink*vec3(.96, .55, .68), mix(vec3(1.), pink, .84), lit);
    let far = clamp((h.x*.4 - h.y)*.055 + .1, 0., 1.);
    let pool = (d + 6.2)*.36;
    c = mix(c, vec3(1., .70, .74), exp(-pool*pool)*far*.8);
    let spark = length((mat2x2(.80, .60, -.60, .80)*(h - vec2(-8.4, 7.6)))*vec2(.62, 1.35)) - 2.4;
    c = mix(c, vec3(1.), aa(spark)*.95);
    c = mix(plum, c, aa(e + 1.7*scale));
    c = mix(vec3(1.), c, aa(e - 1.2*scale));
    // White sticker rim, with a hair of shade where it lies on the bubble.
    let rim = aa(e - 4.6*scale);
    let shade = (1. - smoothstep(0., 3.5, e - 4.6*scale))*.20;
    return vec4(mix(plum, c, rim), max(rim, shade));
}
