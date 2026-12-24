// The countdown's frond: it fades from the tip as the time runs out. The
// second picture holds, leaf by leaf, how much time must be left for it to be
// green. Static between steps.
fn effect(i: EffectInput) -> vec4<f32> {
    let leaf = sample0(i.uv); let last = sample1(i.uv).r;
    let green = smoothstep(last - .03, last + .03, i.progress);
    let a = leaf.a*mix(.26, 1., green);
    let shade = sample0(i.uv - vec2(1.6, 2.6)/i.size).a*.20*green*(1. - a);
    return vec4(mix(vec3(.02, .045, .025), leaf.rgb, a/max(a + shade, 1e-4)), a + shade);
}
