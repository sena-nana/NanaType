// A pencil line gone over in red as far as it has come. Static.
const ROSE = vec3(.584, .162, .107);
fn hash(p: vec2<f32>) -> f32 {
    var q = fract(p*vec2(.1031, .1030)); q += dot(q, q.yx + 33.33);
    return fract((q.x + q.y)*q.x);
}
fn effect(i: EffectInput) -> vec4<f32> {
    let p = i.uv*i.size; let s = i.size; let v = i.progress; let tooth = hash(floor(p*1.6));
    let y = p.y - s.y*.5; let wob = y - .8*sin(p.x*.05); let ends = smoothstep(0., 2., p.x)*smoothstep(0., 2., s.x - p.x);
    let done = step(p.x, v*s.x); let rail = (1. - smoothstep(1.2, 2.4, abs(wob)))*(.55 + .45*step(.35, tooth));
    let red = (1. - smoothstep(2.2, 3.8, abs(wob)))*step(.20, tooth);
    return vec4(mix(vec3(.694, .604, .468), ROSE, done), mix(rail*.8, red, done)*ends);
}
