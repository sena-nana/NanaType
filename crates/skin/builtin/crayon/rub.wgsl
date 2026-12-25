// What a countdown or a meter does to a drawing. params0.x: 0 a rainbow rubbed
// out from the right, leaving its pencil lines (bow.webp: drawn, then rubbed);
// 1 a box being scribbled full, the crayon still on the paper (fill.webp: the
// scribble, then the crayon); 2 one line gone over in red; 3 a patch
// of yellow under some words (gold.webp). Static.
const ROSE = vec3(.584, .162, .107);
fn hash(p: vec2<f32>) -> f32 {
    var q = fract(p*vec2(.1031, .1030)); q += dot(q, q.yx + 33.33);
    return fract((q.x + q.y)*q.x);
}
// A pencil line that is not quite straight, across y.
fn pencil(x: f32, y: f32, w: f32) -> f32 {
    return 1. - smoothstep(w - .5, w + .5, abs(y - .7*sin(x*.031) - .4*sin(x*.083 + 1.)));
}
fn effect(i: EffectInput) -> vec4<f32> {
    let p = i.uv*i.size; let s = i.size; let v = i.progress;
    if (i.params0.x < .5) {
        let q = p*vec2(152., 78.)/s; let d = q - vec2(76., 74.); let r = length(d);
        let band = clamp(floor((70. - r)/7.8), 0., 5.); let k = band - 3.*floor(band/3.);
        let at = 1. - atan2(max(-d.y, 0.), d.x)/3.14159265;
        // The rubber leaves a ragged end on every band.
        let edge = v*1.06 - k*.02 + .014*(hash(floor(vec2(r*.8, band))) - .5);
        let left = step(at, edge)*step(.004, v);
        let u = vec2(clamp(q.x, 0., 151.5)/304., clamp(q.y/78., 0., 1.));
        return mix(sample0(u + vec2(.5, 0.)), sample0(u), left);
    }
    if (i.params0.x > 2.5) { return sample0(i.uv); }
    let tooth = hash(floor(p*1.6));
    if (i.params0.x > 1.5) {
        let y = p.y - s.y*.5; let wob = y - .8*sin(p.x*.05); let ends = smoothstep(0., 2., p.x)*smoothstep(0., 2., s.x - p.x);
        let done = step(p.x, v*s.x); let rail = (1. - smoothstep(1.2, 2.4, abs(wob)))*(.55 + .45*step(.35, tooth));
        let red = (1. - smoothstep(2.2, 3.8, abs(wob)))*step(.20, tooth);
        return vec4(mix(vec3(.694, .604, .468), ROSE, done), mix(rail*.8, red, done)*ends);
    }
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
