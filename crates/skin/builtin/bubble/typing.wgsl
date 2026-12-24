// Someone is typing: three dots that light in turn.
fn effect(i: EffectInput) -> vec4<f32> {
    let p = (i.uv - .5)*i.size + vec2(6., 2.); let n = clamp(floor(p.x/14. + 1.5), 0., 2.);
    let d = length(p - vec2((n - 1.)*14., 0.)) - 4.2;
    let t = fract(i.phase*10. - n*.16);
    let lit = 1. - .6*smoothstep(.0, .12, t)*(1. - smoothstep(.3, .5, t));
    return vec4(vec3(1.), (1. - smoothstep(-.6, .6, d))*lit);
}
