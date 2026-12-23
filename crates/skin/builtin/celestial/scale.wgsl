// The graduated rule of a meter.
fn mark(x: f32, step: f32, w: f32) -> f32 {
    return 1. - smoothstep(w - .5, w + .5, abs(fract(x/step + .5) - .5)*step);
}
fn effect(i: EffectInput) -> vec4<f32> {
    let p = i.uv*i.size; let h = i.size.y;
    let low = smoothstep(h*.52, h*.52 + .6, p.y);
    let a = max(mark(p.x, 8., .3)*low*.6, mark(p.x, 40., .4)*.75);
    let shine = (1. - smoothstep(.1, .4, i.uv.y))*.22;
    let o = a + shine*(1. - a);
    return vec4(mix(vec3(.80, .60, .29), vec3(.0036, .0017, .0211), a/max(o, .0001)), o);
}
