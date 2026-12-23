// The charge meter, 28x12px on the 2px grid: three cells fill one at a time,
// a step a second. The loop starts full, which is how it rests.
const MID = vec3(.02956, .12214, .02956);
const LIGHT = vec3(.25818, .41254, .00478);
fn inbox(p: vec2<f32>, a: vec2<f32>, b: vec2<f32>) -> f32 {
    return step(a.x, p.x)*step(p.x, b.x)*step(a.y, p.y)*step(p.y, b.y);
}
fn effect(i: EffectInput) -> vec4<f32> {
    let p = i.uv*i.size;
    // Outline 24x10 without its corner pixels, and the terminal at its end.
    let v = abs(p - vec2(12., 5.));
    let body = step(v.x, 12.)*step(v.y, 5.)*(1. - step(10., v.x)*step(3., v.y));
    let hollow = step(v.x, 10.)*step(v.y, 3.);
    let ink = max(body*(1. - hollow), inbox(p, vec2(24., 2.), vec2(26., 8.)));
    // Cells are 4px wide with a 2px gap.
    let k = floor((p.x - 4.)/6.);
    let cell = inbox(p, vec2(4., 4.), vec2(20., 6.))*step(p.x - 4. - 6.*k, 4.)*step(0., k);
    let charge = floor(fract(i.phase*4. + .75)*4. + .01);
    let on = cell*step(k + .5, charge);
    return vec4(mix(LIGHT, MID, max(ink, on)), max(ink, cell));
}
