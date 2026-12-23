// Halo: a glazed white porcelain card. Soft light pools at the upper left, the
// glaze rolls over at the rim and picks up a trace of pearl. Static.
// Logical pixels throughout; linear, straight alpha out.
// params0.x: corner radius.
fn hash(p: vec2<f32>) -> f32 {
    var q = fract(p * vec2(.1031, .1030));
    q += dot(q, q.yx + 33.33);
    return fract((q.x + q.y) * q.x);
}
fn aa(d: f32) -> f32 { return 1. - smoothstep(-.65, .65, d); }
fn effect(i: EffectInput) -> vec4<f32> {
    let p = i.uv*i.size; let s = i.size; let v = p - s*.5;
    let b = s*.5 - vec2(1.); let r = min(i.params0.x, min(b.x, b.y));
    let q = abs(v) - b + r; let m = max(q, vec2(0.)); let l = length(m);
    let d = l + min(max(q.x, q.y), 0.) - r;
    // Way out of the card, eased between the sides so the rim has no mitre.
    let w = max(q + 9., vec2(.001)); let g = normalize(w)*sign(v);
    let lit = dot(g, vec2(-.51, -.86));
    // Body: white under the light, a breath of blue away from it.
    let fall = clamp(length((p - vec2(s.x*.16, -20.))/vec2(s.x*.95, s.y + 90.)), 0., 1.);
    var c = mix(vec3(1.), vec3(.880, .938, .985), fall*fall*(3. - 2.*fall));
    // The glaze curves away over the last few pixels.
    let t = clamp(1. + d/9., 0., 1.); let roll = t*t;
    let turn = v.x/s.x*.55 + v.y/s.y*.8 + t*.35;
    let pearl = .5 + .5*cos(6.2832*(vec3(turn) + vec3(.02, .36, .64)));
    c = mix(c, c*(vec3(.80) + .20*pearl), roll*.85);
    c *= 1. - vec3(.17, .09, .035)*roll*clamp(.35 - lit, 0., 1.);
    // Highlight just inside the lit edge, then the thin foot of the glaze.
    c = mix(c, vec3(1.), (1. - smoothstep(.4, 2.6, abs(d + 3.)))*clamp(lit, 0., 1.)*.9);
    c = mix(c, vec3(.60, .80, .94), (1. - smoothstep(.2, 1.2, abs(d + .6)))*(.42 - .22*lit));
    return vec4(c + (hash(p) - .5)/510., aa(d));
}
