// Pinnae of a fern along a meter: paired leaflets leaning towards the tip.
fn aa(d: f32, w: f32) -> f32 { return 1. - smoothstep(w - .5, w + .5, d); }
fn effect(i: EffectInput) -> vec4<f32> {
    let p = i.uv*i.size; let h = i.size.y;
    let v = abs(i.uv.y - .5)*2.;
    let pitch = max(h*.72, 5.);
    let x = fract((p.x + v*h*.42)/pitch) - .5;
    let gap = aa(abs(x)*pitch, .45)*smoothstep(.12, .3, v);
    let rib = aa(abs(p.y - h*.5), .3)*step(5., h);
    let vein = max(gap*.62, rib*.7);
    let light = (1. - smoothstep(0., .5, i.uv.y))*.16;
    let o = vein + light*(1. - vein);
    return vec4(mix(vec3(1.), vec3(.860, .876, .768), vein/max(o, .0001)), o);
}
