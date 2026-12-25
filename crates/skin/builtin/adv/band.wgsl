// The letterbox on a component: black that comes up out of the picture and
// goes back into it, under one bright wire. params0.x: how far the wire runs
// out past the band on the left; y how far down it lies; z 0 the band fades to
// the right, 1 at both ends; w 1 the band has a hard upper edge.
fn hash(p: vec2<f32>) -> f32 {
    var q = fract(p*vec2(.1031, .1030)); q += dot(q, q.yx + 33.33);
    return fract((q.x + q.y)*q.x);
}
fn effect(i: EffectInput) -> vec4<f32> {
    let p = i.uv*i.size; let u = i.uv.x; let y = i.params0.y; let ends = i.params0.z; let hard = i.params0.w;
    let rise = mix(smoothstep(0., i.size.y*.40, p.y), step(y, p.y), hard);
    let off = i.size.x - p.x; let right = smoothstep(0., 84., off); let both = smoothstep(0., 56., p.x)*smoothstep(0., 56., off);
    let side = mix(right*step(i.params0.x, p.x), both, ends);
    let black = rise*side*mix(.95, .90, max(ends, hard));
    let lead = smoothstep(0., .20, u); let tail = mix(1. - smoothstep(.55, 1., u), 1. - smoothstep(.30, 1., u), ends);
    let wire = clamp(1.15 - abs(p.y - y - .8), 0., 1.)*lead*mix(tail, 1., .25*(1. - smoothstep(.8, 1., u)));
    let glow = exp(-abs(p.y - y - .8)*.16)*lead*tail*.05;
    let ink = vec3(.0016, .0016, .0024) + .0016*(hash(p) - .5);
    let a = max(black, 0.); let w = max(wire, glow);
    let o = w + a*(1. - w);
    return vec4((vec3(.93, .95, 1.)*w + ink*a*(1. - w))/max(o, .0001), o);
}
