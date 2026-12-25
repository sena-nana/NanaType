// The goal as a tube with the bubble's thick border and hard shadow.
fn aa(d: f32) -> f32 { return clamp(.5 - d, 0., 1.); }
fn pill(p: vec2<f32>, a: vec2<f32>, b: vec2<f32>) -> f32 {
    let r = (b.y - a.y)*.5; let y = (a.y + b.y)*.5;
    return length(p - vec2(clamp(p.x, a.x + r, max(b.x - r, a.x + r)), y)) - r;
}
fn effect(i: EffectInput) -> vec4<f32> {
    let p = i.uv*i.size; let e = i.size - 5.; let w = e.x - 10.;
    let shape = max(aa(pill(p, vec2(0.), e)), aa(pill(p, vec2(5.), i.size)));
    let hollow = aa(pill(p, vec2(5.), e - 5.));
    let full = step(.0001, i.progress)*aa(pill(p, vec2(5.), vec2(5. + w*i.progress, e.y - 5.)) - 1.5);
    return vec4(mix(vec3(.2462), vec3(1.), hollow*(1. - full)), shape);
}
