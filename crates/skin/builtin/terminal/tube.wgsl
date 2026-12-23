// The screen's glass over a component's own colour. params0.x: 0 the glass,
// 1 a meter set in block characters.
fn hash(p: vec2<f32>) -> f32 {
    var q = fract(p * vec2(.1031, .1030));
    q += dot(q, q.yx + 33.33);
    return fract((q.x + q.y) * q.x);
}
// Straight alpha over what is already in "b".
fn over(b: vec4<f32>, c: vec3<f32>, a: f32) -> vec4<f32> {
    let o = a + b.a*(1. - a);
    return vec4((c*a + b.rgb*b.a*(1. - a))/max(o, .0001), o);
}
fn effect(i: EffectInput) -> vec4<f32> {
    let p = i.uv*i.size; let s = i.size; let dark = vec3(.0020, .0014, .0008);
    if (i.params0.x > .5) {
        let pitch = clamp(s.y*.8, 5., 8.);
        let x = fract(p.x/pitch)*pitch;
        return over(vec4(vec3(1., .86, .52), .20*step(p.y, 1.)), dark, step(x, 1.2));
    }
    let q = (i.uv - vec2(.46, .44))*2.;
    let dome = clamp(1. - dot(q*q, vec2(.42, .50)), 0., 1.);
    let scan = cos(p.y*1.5708 - .7854);
    let mask = cos(p.x*2.0944 + 3.1416*floor(fract(p.y*.125)*2.));
    let lit = .0125*dome*dome*(1. + .20*scan + .13*mask + .12*(hash(floor(p)) - .5));
    var o = vec4(i.accent.rgb, lit);
    // The pale window reflection, cut by the dome.
    let lens = length((p - vec2(s.x*.10, -min(s.y*.62, 130.)))/vec2(s.x*.62, min(s.y*1.30, 270.)));
    o = over(o, vec3(1., .88, .74), .0056*(1. - smoothstep(.93, 1.03, lens))*clamp(1. - p.y/min(s.y*.66, 140.), 0., 1.));
    // Glass turns away at the frame, and the frame's light runs along the turn.
    let e = min(p, s - p); let d = min(e.x, e.y);
    o = over(o, dark, .62*(1. - smoothstep(0., 11., d)));
    return over(o, i.accent.rgb, .014*exp(-(d - 5.)*(d - 5.)*.16));
}
