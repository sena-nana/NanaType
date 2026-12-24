// The goal as an arrow with speed lines, in a slanted track. Static between steps.
fn aa(d: f32) -> f32 { return 1. - smoothstep(-.65, .65, d); }
fn hash(n: f32) -> f32 { return fract(sin(n*91.7 + 3.1)*437.58); }
fn streak(p: vec2<f32>, row: f32, end: f32) -> f32 {
    let x = p.x + hash(row)*70.; let cell = floor(x/70.); let u = fract(x/70.);
    let lo = .1 + .3*hash(cell + row*7.); let hi = lo + .3 + .4*hash(cell*3. + row);
    let w = clamp((u - lo)/(hi - lo), 0., 1.);
    return aa(abs(p.y) - (1.5 - 1.4*w))*step(lo, u)*step(u, hi)*step(p.x, end - 6.);
}
fn effect(i: EffectInput) -> vec4<f32> {
    let s = i.size; let p = i.uv*s; let ink = i.border.rgb; let h = s.y;
    let lean = (h - p.y)*.28; let d = max(max(lean - p.x + 1., p.x - s.x + h*.28 - lean + 1.), abs(p.y - h*.5) - h*.5 + .5);
    let g = (fract(vec2(p.x + p.y, p.x - p.y)/6.) - .5)*4.2;
    var c = mix(vec3(1.), vec3(.52), aa(length(g) - 1.1));
    let tip = i.progress*(s.x - 6.) + 7. - abs(p.y - h*.5)*1.25; let end = p.x - tip;
    let on = step(.001, i.progress);
    let row = floor(p.y/3.6);
    let lines = streak(vec2(p.x, p.y - (row + .5)*3.6), row, tip);
    c = mix(c, mix(i.accent.rgb, ink, lines), aa(end)*on);
    c = mix(c, ink, aa(abs(end) - 1.5)*on);
    return vec4(mix(ink, c, aa(d + 2.6)), aa(d));
}
