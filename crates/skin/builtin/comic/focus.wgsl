// Focus lines that close in on the number as time runs out, on yellow for the
// last third, with a rumble that grows. sample0: the rumble, yellow over black.
// The layer reaches 10 px past the panel on every side. Static between steps.
fn aa(d: f32) -> f32 { return 1. - smoothstep(-.65, .65, d); }
fn hash(n: f32) -> f32 { return fract(sin(n*91.7 + 3.1)*437.58); }
fn side(p: vec2<f32>, a: vec2<f32>, b: vec2<f32>) -> f32 {
    let e = normalize(b - a); return (p.x - a.x)*e.y - (p.y - a.y)*e.x;
}
fn over(b: vec4<f32>, c: vec4<f32>) -> vec4<f32> {
    let o = c.a + b.a*(1. - c.a);
    return vec4((c.rgb*c.a + b.rgb*b.a*(1. - c.a))/max(o, .0001), o);
}
fn rumble(p: vec2<f32>, at: vec2<f32>, size: f32, col: f32, row: f32) -> vec4<f32> {
    let u = (p - at)/size + .5; let on = step(max(abs(u.x - .5), abs(u.y - .5)), .495);
    return sample0((clamp(u, vec2(0.), vec2(1.)) + vec2(col, row))/vec2(3., 2.))*vec4(1., 1., 1., on);
}
fn effect(i: EffectInput) -> vec4<f32> {
    let s = i.size - 20.; let p = i.uv*i.size - 10.; let v = i.progress; let late = step(v, .35);
    let ink = i.border.rgb; let yellow = i.accent.rgb;
    let d = max(max(side(p, vec2(3., 4.), vec2(s.x - 7., 2.5)), side(p, vec2(s.x - 7., 2.5), vec2(s.x - 9., s.y - 8.))), max(side(p, vec2(s.x - 9., s.y - 8.), vec2(2.5, s.y - 6.)), side(p, vec2(2.5, s.y - 6.), vec2(3., 4.))));
    let c = p - vec2(s.x*.46, s.y*.52);
    let turn = atan2(c.y, c.x)/6.2831853 + .5; let cell = floor(turn*104.);
    let start = 1. + .42*hash(cell + 11.); let reach = length(c/vec2(80. + 62.*v, 44. + 40.*v));
    let past = max(reach - start, 0.);
    let off = abs(fract(turn*104.) - .3 - .4*hash(cell + 5.));
    let line = aa((off - min(.05 + past*.17, .13 + .2*hash(cell + 23.)))*length(c)*.0604);
    let field = mix(vec3(1.), yellow, late);
    var o = vec4(mix(field, ink, line*step(.001, past)), aa(d + 2.6));
    let row = late; let grow = 1. - v;
    o = over(o, rumble(p, vec2(s.x - 52., 34.), 44. + 40.*grow, 0., row));
    o = over(o, rumble(p, vec2(s.x - 30., 84. ), 36. + 36.*grow, 1., row));
    return over(o, rumble(p, vec2(s.x - 40., 130.), 30. + 32.*grow, 2., row));
}
