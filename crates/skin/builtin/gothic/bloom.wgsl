// The countdown's glass rose: it comes apart from the outside in as the time
// runs out. sample1 holds, petal by petal, how much time must be left for it
// to be in place. Static between steps.
fn effect(i: EffectInput) -> vec4<f32> {
    let c = sample0(i.uv); let last = sample1(i.uv);
    let held = smoothstep(last.r - .012, last.r + .012, i.progress + .012);
    // Past the petals there is only their glow, which dies down with them.
    let on = mix(i.progress*i.progress*i.progress, held, last.a);
    return vec4(c.rgb, c.a*on);
}
