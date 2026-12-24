// The countdown's capsule: what is left of the time stands in it as a blue
// powder. Static between steps. Drawn on a 132 x 176 sheet at any size.
fn aa(d: f32) -> f32 { return 1. - smoothstep(-.65, .65, d); }
fn hash(p: vec2<f32>) -> f32 {
    var q = fract(p * vec2(.1031, .1030));
    q += dot(q, q.yx + 33.33);
    return fract((q.x + q.y) * q.x);
}
fn cap(q: vec2<f32>, h: f32, r: f32) -> f32 { return length(vec2(q.x, max(abs(q.y) - h, 0.))) - r; }
fn effect(i: EffectInput) -> vec4<f32> {
    let k = min(i.size.x/132., i.size.y/176.); let p = (i.uv - .5)*i.size/k;
    // Leaning twenty-two degrees.
    let m = mat2x2(.9272, -.3746, .3746, .9272); let q = m*p;
    let d = cap(q, 40., 34.); let inside = aa(d*k);
    let top = 74. - 148.*i.progress;
    let full = aa((top - q.y)*k);
    var c = mix(vec3(.90, .950, 1.), mix(vec3(.266, .631, 1.), vec3(.016, .240, .720), clamp((q.y - top)/110. + q.x/160. + .2, 0., 1.)), full);
    c = mix(c, vec3(1.), aa((abs(q.y - top - 2.5) - 2.2)*k)*.5*step(.001, i.progress));
    c += (hash(floor(q*2.)) - .5)*.13*full;
    c = mix(c, vec3(1.), (1. - smoothstep(0., 13., -d))*.55);
    // A long highlight down the lit side, and the rim.
    c = mix(c, vec3(1.), (1. - smoothstep(-1., 3.5, cap(q - vec2(-17., -16.), 33., 4.)))*.6);
    c = mix(c, vec3(1.), aa((abs(d + .9) - .75)*k));
    let shade = (1. - smoothstep(-6., 11., cap(m*(p - vec2(1., 7.)), 40., 34.)))*.24*(1. - inside);
    return vec4(mix(vec3(.02, .15, .38), c, inside/max(inside + shade, 1e-4)), inside*mix(.90, 1., full) + shade);
}
