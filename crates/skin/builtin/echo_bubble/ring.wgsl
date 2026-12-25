// The bubble whose border is the countdown: from the middle of the top edge,
// clockwise, dark for what is left and pale for what has gone.
const HALF_PI = 1.5707963;
fn aa(d: f32) -> f32 { return clamp(.5 - d, 0., 1.); }
fn slab(p: vec2<f32>, b: vec2<f32>, r: f32) -> f32 {
    let q = abs(p) - b + r; return length(max(q, vec2(0.))) + min(max(q.x, q.y), 0.) - r;
}
fn effect(i: EffectInput) -> vec4<f32> {
    let half = (i.size - 8.)*.5; let q = i.uv*i.size - half; let d = slab(q, half, 15.);
    // How far along the middle of the border this point is, within one quarter.
    let core = half - 15.; let a = abs(q); let e = a - core; let bend = 13.*HALF_PI;
    let corner = core.x + 13.*atan2(max(e.x, 0.), max(e.y, .0001));
    let along = select(select(core.x + bend + core.y - a.y, a.x, e.y > e.x), corner, min(e.x, e.y) > 0.);
    let quarter = core.x + bend + core.y;
    let right = select(along, 2.*quarter - along, q.y > 0.);
    let at = select(right, 4.*quarter - right, q.x < 0.);
    let left = i.progress*4.*quarter;
    let ink = mix(vec3(.686), vec3(.0908), clamp(left - at + .5, 0., 1.)*step(.0001, i.progress));
    let box = aa(d); let shadow = aa(slab(q - 8., half, 15.));
    let under = shadow*(1. - box); let all = box + under;
    return vec4((mix(ink, vec3(1.), aa(d + 4.))*box + .2462*under)/max(all, .0001), all);
}
