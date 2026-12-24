// The goal as one's own message growing across the track. Its tail hangs below
// the bar, so the bar keeps to the upper 18 parts of 25. Static between steps.
fn aa(d: f32) -> f32 { return 1. - smoothstep(-.6, .6, d); }
fn pill(p: vec2<f32>, a: f32, b: f32, r: f32) -> f32 {
    return length(vec2(max(abs(p.x - (a + b)*.5) - (b - a)*.5 + r, 0.), p.y)) - r;
}
fn effect(i: EffectInput) -> vec4<f32> {
    let k = i.size.y/25.; let w = i.size.x/k;
    let p = i.uv*i.size/k - vec2(0., 10.);
    let track = pill(p, 1., w - 1., 9.);
    let end = mix(28., w - 11., i.progress);
    var gel = pill(p, 1., end, 9.);
    // The lower corner is square and runs out into a curved tail.
    let q = p - vec2(end, 9.);
    let tail = max(max(q.y - 4. + .14*(9. - q.x), -q.y - 11.), max(q.x - 9.*smoothstep(-11., 4., q.y)*smoothstep(-11., 4., q.y), -q.x - 12.));
    gel = min(gel, tail);
    let on = step(.001, i.progress);
    let plum = i.border.rgb;
    var c = mix(plum, vec3(1.), aa((track + 2.6)*k));
    var a = aa(track*k);
    var pink = mix(vec3(1., .40, .58), vec3(.89, .10, .28), clamp(i.uv.y*1.3, 0., 1.));
    let shine = aa((abs(p.y + 4.4) - 1.1)*k)*smoothstep(8., 10., p.x)*(1. - smoothstep(24., 28., p.x));
    pink = mix(pink, vec3(1.), shine*.75);
    c = mix(c, mix(plum, pink, aa((gel + 2.4)*k)), aa(gel*k)*on);
    return vec4(c, max(a, aa(gel*k)*on));
}
