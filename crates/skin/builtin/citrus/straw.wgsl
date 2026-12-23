// The diagonal stripes and shine of a drinking straw along a meter.
fn effect(i: EffectInput) -> vec4<f32> {
    let p = i.uv*i.size; let h = i.size.y; let pitch = max(h*1.5, 9.); let w = max(h*.22, 1.1);
    let d = abs(fract((p.x + p.y)/pitch) - .5)*pitch*.707;
    let band = (1. - smoothstep(w - .5, w + .5, d))*.5;
    let light = (1. - smoothstep(.1, .42, i.uv.y))*.3;
    let shade = smoothstep(.62, 1., i.uv.y)*.16;
    let o = max(band, light) + shade;
    return vec4(mix(vec3(1., .98, .885), vec3(.30, .13, .01), shade/max(o, 1e-4)), o);
}
