// Three glow-worms wandering round the pressed fern: the only moving part of
// the skin. Each fades in and out on its own beat; the layer stops short of
// the text, the label and the mat.
fn worm(p: vec2<f32>, at: vec2<f32>, r: f32, lit: f32) -> vec2<f32> {
    let l = length(p - at)/r;
    let halo = max(0., 1. - l*.25);
    return vec2(halo*halo*.80, 1. - smoothstep(.55, 1.1, l))*lit;
}
fn effect(i: EffectInput) -> vec4<f32> {
    let p = i.uv*i.size; let c = i.size*.5; let t = i.phase*6.2831853;
    let s1 = sin(t); let c1 = cos(t); let s2 = 2.*s1*c1; let c2 = 1. - 2.*s1*s1;
    let g = worm(p, c + vec2(33.*c1 + 5.*s2, -28. + 13.*s2), 3.1, .60 + .40*c2)
        + worm(p, c + vec2(-24. + 11.*s2, 18. + 20.*s1), 2.6, .5 + .5*sin(3.*t + 1.))
        + worm(p, c + vec2(26. + 13.*s1, 31. - 9.*c2), 2.8, .5 - .5*sin(2.*t + .6));
    let o = clamp(g.x + g.y, 0., 1.);
    return vec4(mix(vec3(.52, .74, .03), vec3(1., 1., .62), clamp(g.y, 0., 1.)), o*.92);
}
