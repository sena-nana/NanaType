// The star on the astrolabe's tilted orbit, one turn per loop with a fading
// wake: the only moving part of the skin. Its box ends at the plate's lower
// right corner, the dial's centre in artwork.wgsl, where the orbit runs off.
fn effect(i: EffectInput) -> vec4<f32> {
    let v = i.uv*i.size - i.size;
    let q = v - vec2(-60., -40.);
    // Into the ellipse's own axes, 120 by 46.
    let o = vec2(.8829*q.x - .4695*q.y, .4695*q.x + .8829*q.y);
    let t = i.phase*6.2831853 + 2.6; let at = vec2(cos(t), sin(t));
    let e = o - at*vec2(120., 46.); let l = length(e);
    let w = vec2(.8829*e.x + .4695*e.y, .8829*e.y - .4695*e.x);
    let a = sqrt(abs(w)/vec2(5.2, 7.5));
    let star = 1. - smoothstep(-.65, .65, (a.x + a.y - 1.)*3.7);
    let core = 1. - smoothstep(1., 2.3, l);
    let halo = max(0., 1. - l/9.);
    let u = o/vec2(120., 46.); let k = length(u);
    let d = k*(k - 1.)/max(length(u/vec2(120., 46.)), 1e-4);
    // Angle walked since the star passed, from cross and dot of unit vectors.
    let turn = fract(atan2(u.x*at.y - u.y*at.x, dot(u, at))*.1591549 + 1.);
    let wake = (1. - smoothstep(.3, 1.5, abs(d)))*max(0., 1. - turn*5.);
    let body = max(star, core);
    let m = max(body, max(wake*wake*.8, halo*halo*.45));
    // It sinks behind the plate's edge instead of being cut by it.
    let edge = smoothstep(2., 12., min(-v.x, -v.y));
    return vec4(mix(vec3(.80, .60, .29), vec3(1., .93, .78), max(body, halo*halo)), m*edge);
}
