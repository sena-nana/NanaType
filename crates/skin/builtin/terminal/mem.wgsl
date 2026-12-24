// The countdown as memory being freed: 11 by 17 cells go out in a ragged run
// from the top, the ones being cleared brightest. Static between steps.
fn hash(n: f32) -> f32 { return fract(sin(n*127.1 + 935.1)*43758.55); }
fn effect(i: EffectInput) -> vec4<f32> {
    let k = i.size.y/146.; let p = i.uv*i.size/k; let amber = i.accent.rgb;
    let e = min(min(p.x, 98. - p.x), min(p.y, 146. - p.y));
    let q = p - 6.; let c = floor(q/8.); let u = q - c*8.;
    let inside = step(0., min(c.x, c.y))*step(c.x, 10.)*step(c.y, 16.);
    let n = c.y*11. + c.x; let at = (n + hash(n)*26.4)/213.4;
    let gone = 1. - i.progress; let on = step(gone + .0001, at); let near = step(gone - .05, at)*(1. - on)*step(.001, i.progress);
    let full = step(max(u.x, u.y), 6.)*inside;
    let dot = step(max(abs(u.x - 3.), abs(u.y - 3.)), 1.)*inside;
    let frame = step(0., e)*step(e, 1.);
    var o = vec4(amber*.18, dot);
    o = mix(o, vec4(1., .86, .56, 1.), near*full);
    o = mix(o, vec4(amber*.8, 1.), on*full);
    return mix(o, vec4(amber*.27, 1.), frame);
}
