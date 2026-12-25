// A box being scribbled full, the crayon still on the paper. fill.webp: the
// scribble, then the crayon. Static.
fn hash(p: vec2<f32>) -> f32 {
    var q = fract(p*vec2(.1031, .1030)); q += dot(q, q.yx + 33.33);
    return fract((q.x + q.y)*q.x);
}
// A pencil line that is not quite straight, across y.
fn pencil(x: f32, y: f32, w: f32) -> f32 {
    return 1. - smoothstep(w - .5, w + .5, abs(y - .7*sin(x*.031) - .4*sin(x*.083 + 1.)));
}
fn effect(i: EffectInput) -> vec4<f32> {
    let p = i.uv*i.size; let s = i.size; let v = i.progress; let tooth = hash(floor(p*1.6));
    // The box stands under room for the crayon.
    let y = p.y - s.y + 21.; let x = p.x; let tip = clamp(v*s.x - 4., 0., s.x);
    let box = max(max(pencil(x, y - 1.5, .7), pencil(x + 40., y - 18.5, .7))*step(1., x)*step(x, s.x - 1.),
        max(pencil(y, x - 1.6, .7), pencil(y + 9., x - s.x + 2.2, .7))*step(1.5, y)*step(y, 18.5));
    var o = vec4(vec3(.521, .427, .305), box*.85*step(.12, tooth));
    let fill = sample0(vec2(fract(x/396.), clamp(y/74., 0., .27))); let f = fill.a*step(x, tip + 2.*sin(y*1.1))*step(0., y)*step(y, 19.8);
    o = vec4(mix(o.rgb, fill.rgb, f), max(o.a, f));
    // The crayon: its point is at (4, 62) in the picture.
    let c = vec2(x - tip + 4., y - 10. + 62.); let on = step(0., c.x)*step(c.x, 56.)*step(24., c.y)*step(c.y, 73.5);
    let k = sample0(clamp(c/vec2(396., 74.), vec2(0.), vec2(1.))); let a = k.a*on;
    return vec4(mix(o.rgb, k.rgb, a), max(o.a, a));
}
