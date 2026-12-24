// A wooden ruler for the goal: grass has grown up to the red mark, beyond it
// there is only a pencil sketch.
fn effect(i: EffectInput) -> vec4<f32> {
    let x = i.uv.x*i.size.x; let at = i.progress*(i.size.x - 1.6) + .8;
    let c = mix(sample1(i.uv), sample0(i.uv), 1. - smoothstep(-.5, .5, x - at));
    let mark = (1. - smoothstep(.3, 1.2, abs(x - at)))*step(.50, i.uv.y);
    return vec4(mix(c.rgb, vec3(.39, .055, .025), mark), max(c.a, mark));
}
