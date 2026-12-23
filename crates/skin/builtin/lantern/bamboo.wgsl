// The bamboo ribs of a lantern along a meter.
fn effect(i: EffectInput) -> vec4<f32> {
    let p = i.uv*i.size; let pitch = clamp(i.size.y*1.1, 7., 11.);
    let x = abs(fract(p.x/pitch) - .5)*pitch;
    let rib = (1. - smoothstep(-.1, .9, pitch*.5 - x))*.72;
    let belly = clamp((1. - x/(pitch*.5))*(1. - abs(i.uv.y - .42)*1.9), 0., 1.)*.3;
    let o = rib + belly*(1. - rib);
    return vec4(mix(vec3(1., .68, .31), vec3(.012, .0017, .0008), rib/max(o, .0001)), o);
}
