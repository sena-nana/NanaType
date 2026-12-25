// A seek bar being dragged: the line, and the knob where it has got. Static.
const BLUE = vec3(.0168, .418, .783);
fn aa(d: f32) -> f32 { return clamp(.5 - d, 0., 1.); }
fn slab(p: vec2<f32>, b: vec2<f32>, r: f32) -> f32 {
    let q = abs(p) - b + r; return length(max(q, vec2(0.))) + min(max(q.x, q.y), 0.) - r;
}
fn effect(i: EffectInput) -> vec4<f32> {
    let p = i.uv*i.size; let s = i.size; let x = clamp(i.progress*s.x, 9., s.x - 9.); let y = s.y - 11.;
    let track = slab(p - vec2(s.x*.5, y), vec2(s.x*.5, 3.), 3.); let d = p - vec2(x, y); let r = length(d);
    var c = mix(vec3(.716, .814, .880), BLUE, step(p.x, x)); var a = aa(track);
    let shade = exp(-max(length(d - vec2(0., 1.5)) - 8., 0.)*.5)*.28*(1. - aa(r - 9.));
    c = mix(c, vec3(.014, .023, .037), shade); a = max(a, shade);
    c = mix(c, vec3(1.), aa(r - 9.)); a = max(a, aa(r - 9.)); c = mix(c, BLUE, aa(r - 4.5));
    return vec4(c, a);
}
