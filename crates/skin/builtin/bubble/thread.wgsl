// The countdown as a chat: the less time is left, the more messages have come
// in and pushed the older ones up. sample0: six rows, sent on the left half and
// still being typed on the right one. Static between steps.
fn effect(i: EffectInput) -> vec4<f32> {
    let k = i.size.y/188.;
    let sent = min(floor((1. - i.progress)*6. + .001), 6.);
    let last = min(sent, 5.);
    let p = vec2((i.uv.x*i.size.x - .5*i.size.x)/k + 59., (1. - i.uv.y)*188. - 2.);
    let up = floor(p.y/30.); let row = last - up;
    let on = step(0., up)*step(0., row)*step(0., p.x)*step(p.x, 118.);
    let typing = select(0., 118., up < .5 && sent < 5.5);
    let c = sample0(vec2((p.x + typing)/236., (row + 1. - fract(p.y/30.))/6.));
    return vec4(c.rgb, c.a*on);
}
