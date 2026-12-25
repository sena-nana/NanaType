// A rainbow rubbed out from the right as the time runs out, leaving its pencil
// lines. bow.webp: drawn, then rubbed. Static.
fn hash(p: vec2<f32>) -> f32 {
    var q = fract(p*vec2(.1031, .1030)); q += dot(q, q.yx + 33.33);
    return fract((q.x + q.y)*q.x);
}
fn effect(i: EffectInput) -> vec4<f32> {
    let p = i.uv*i.size; let s = i.size; let v = i.progress;
    let q = p*vec2(152., 78.)/s; let d = q - vec2(76., 74.); let r = length(d);
    let band = clamp(floor((70. - r)/7.8), 0., 5.); let k = band - 3.*floor(band/3.);
    let at = 1. - atan2(max(-d.y, 0.), d.x)/3.14159265;
    // The rubber leaves a ragged end on every band.
    let edge = v*1.06 - k*.02 + .014*(hash(floor(vec2(r*.8, band))) - .5);
    let left = step(at, edge)*step(.004, v);
    let u = vec2(clamp(q.x, 0., 151.5)/304., clamp(q.y/78., 0., 1.));
    return mix(sample0(u + vec2(.5, 0.)), sample0(u), left);
}
