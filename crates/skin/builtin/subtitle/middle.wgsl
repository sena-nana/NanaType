// What is left of the time, closing in from both ends on the middle of the bar.
fn slab(p: vec2<f32>, b: vec2<f32>, r: f32) -> f32 {
    let q = abs(p) - b + r; return length(max(q, vec2(0.))) + min(max(q.x, q.y), 0.) - r;
}
fn effect(i: EffectInput) -> vec4<f32> {
    let half = i.size*.5; let p = i.uv*i.size - half; let w = half.x*i.progress;
    let r = min(half.y, w);
    let a = clamp(.5 - slab(p, vec2(max(w, .01), half.y), r), 0., 1.)*step(.0001, i.progress);
    return vec4(vec3(1., .474, .0242), a);
}
