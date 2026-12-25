// Two slow swells along the foot of the clock's card, its lower corners rounded
// with it. An ornament: even on purpose, so it is not read as a chart. Static.
const BLUE = vec3(.0168, .418, .783);
fn swell(p: vec2<f32>, foot: f32, high: f32, long: f32, shift: f32) -> f32 {
    return clamp(p.y - foot + high*sin(p.x*6.2831853/long + shift) + .5, 0., 1.);
}
fn effect(i: EffectInput) -> vec4<f32> {
    let p = i.uv*i.size; let s = i.size;
    let far = swell(p, s.y*.36, s.y*.15, 118., 1.9); let near = swell(p, s.y*.58, s.y*.13, 86., 0.);
    let c = vec2(max(abs(p.x - s.x*.5) - s.x*.5 + 13., 0.), max(p.y - s.y + 13., 0.));
    return vec4(BLUE, max(far*.14, near*.30)*clamp(13.5 - length(c), 0., 1.));
}
