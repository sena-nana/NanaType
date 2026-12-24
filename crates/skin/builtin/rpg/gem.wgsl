// The page crystal as a timer: it goes dark row by row from the top. sample0:
// lit on the left half, spent on the right one, 40 rows. Static between steps.
fn effect(i: EffectInput) -> vec4<f32> {
    let row = floor(i.uv.y*40.);
    let on = step((1. - i.progress)*40., row + .001);
    let c = sample0(vec2(i.uv.x*.5 + select(.5, 0., on > .5), i.uv.y));
    // The edge that is going out burns brightest.
    let edge = on*step(row, (1. - i.progress)*40. + 1.)*step(.001, i.progress)*step(i.progress, .999);
    return vec4(mix(c.rgb, vec3(1.), edge*.7), c.a);
}
