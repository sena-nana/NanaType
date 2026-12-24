// The goal as an experience gauge of twenty cells on the 2px grid. The skin
// hangs the crystal at its end. Static between steps.
fn rgb(r: f32, g: f32, b: f32) -> vec3<f32> { return pow(vec3(r, g, b)/255., vec3(2.2)); }
fn effect(i: EffectInput) -> vec4<f32> {
    let p = floor(i.uv*i.size*.5)*2.; let s = floor(i.size*.5)*2. - vec2(12., 0.);
    let y = p.y - (s.y - 14.)*.5;
    let e = min(min(p.x, s.x - 2. - p.x), min(y, 12. - y));
    let cell = (s.x - 12.)/20.; let n = floor((p.x - 6.)/cell); let x = p.x - 6. - n*cell;
    let on = step(n + x/cell, i.progress*20. - .001)*step(x, cell - 2.01);
    var bar = select(select(rgb(255., 176., 58.), rgb(255., 190., 80.), fract(n*.5) < .25), rgb(255., 240., 176.), y < 6.);
    bar = mix(rgb(10., 17., 80.), bar, on);
    var c = select(rgb(4., 9., 60.), rgb(143., 156., 232.), e > 1.);
    c = select(c, bar, e > 3.);
    return vec4(c, step(0., e));
}
