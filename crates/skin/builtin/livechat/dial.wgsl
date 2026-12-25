// The ring of light round a face that is about to go live: what is left of the
// countdown. With no face to put over it, a play button. Static.
const TAU = 6.2831853;
fn aa(d: f32) -> f32 { return clamp(.5 - d, 0., 1.); }
fn effect(i: EffectInput) -> vec4<f32> {
    let q = i.uv*i.size - i.size*.5; let r = length(q); let k = i.size.y/132.;
    let shade = exp(-max(length(q - vec2(0., 2.)) - 58.*k, 0.)*.32)*.16;
    var c = mix(vec3(.0137, .0232, .0369), vec3(1.), aa(r - 59.*k)); var a = max(shade, aa(r - 59.*k));
    let turn = atan2(q.x, -q.y)/TAU; let at = turn + step(turn, 0.); let v = i.progress;
    c = mix(c, vec3(.768, .847, .896), aa(abs(r - 53.*k) - 3.5*k));
    let tip = vec2(sin(v*TAU), -cos(v*TAU))*53.*k; let caps = min(length(q - tip), length(q + vec2(0., 53.*k))) - 3.5*k;
    let arc = max(aa(abs(r - 53.*k) - 3.5*k)*step(at, v), aa(caps))*step(.004, v);
    c = mix(c, mix(vec3(1., .107, .202), vec3(1., .254, .107), i.uv.x), arc);
    c = mix(c, vec3(.745, .896, .956), aa(r - 44.*k));
    let t = q/k + vec2(4., 0.); let play = max(-t.x - 8., abs(t.y)*.866 + t.x*.5 - 13.) - 3.;
    return vec4(mix(c, vec3(.0168, .418, .783), aa(play*k)), a);
}
