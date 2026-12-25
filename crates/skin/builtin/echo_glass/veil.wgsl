// Black that comes up out of the picture and melts away at both sides.
// params0.x 1: the black stands as high as the time that is left.
fn hash(p: vec2<f32>) -> f32 {
    var q = fract(p*vec2(.1031, .1030)); q += dot(q, q.yx + 33.33);
    return fract((q.x + q.y)*q.x);
}
fn effect(i: EffectInput) -> vec4<f32> {
    let p = i.uv*i.size;
    let top = i.params0.x*(1. - i.progress)*.82;
    let t = clamp((i.uv.y - top)/(1. - top), 0., 1.);
    let rise = mix(t/.62*.72, .72 + (t - .62)/.38*.28, step(.62, t));
    let side = smoothstep(0., 52., p.x)*smoothstep(0., 52., i.size.x - p.x);
    return vec4(0., 0., 0., clamp(rise*side + (hash(p) - .5)*.006*step(.01, rise*side), 0., 1.));
}
