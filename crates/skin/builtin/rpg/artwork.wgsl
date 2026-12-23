// RPG: the message window, drawn on the font's own 2px grid. A stepped corner,
// a silver moulding lit from the upper left, and enamel shaded in flat steps
// joined by an ordered dither. Static: the page crystal is crystal.wgsl.
fn rgb(r: f32, g: f32, b: f32) -> vec3<f32> { return pow(vec3(r, g, b)/255., vec3(2.2)); }
// 4x4 ordered threshold, -.5 to .5.
fn bayer(c: vec2<f32>) -> f32 {
    let a = floor(fract(c*.5)*2.); let b = floor(fract(floor(c*.5)*.5)*2.);
    let lo = a.x*2. + a.y*3. - a.x*a.y*4.; let hi = b.x*2. + b.y*3. - b.x*b.y*4.;
    return (lo*4. + hi + .5)/16. - .5;
}
fn effect(i: EffectInput) -> vec4<f32> {
    let p = i.uv*i.size; let s = i.size;
    // Cells counted from the nearest edges, so both far corners stay whole.
    let far = p > s*.5;
    let k = floor(min(p, s - p)*.5);
    // params0.x: 1 portrait, 2 compact, 3 single line; params0.y: no corner
    // tooling, where the text runs close to the frame.
    let cut = select(3., 2., i.params0.x > 1.5);
    let edge = min(k.x, k.y); let diag = k.x + k.y - cut;
    let level = min(edge, diag);
    // Upper and left runs face the light; the lower right ones turn away.
    let away = select(select(far.y, far.x, k.x < k.y), far.x && far.y, diag < edge);

    // Enamel: nine flat steps, lightest at the top, plus two diagonal gleams.
    let c = floor(p*.5);
    let run = 1. - clamp((p.y - 8.)/max(s.y - 16., 1.), 0., 1.);
    let slant = fract((c.x + c.y - s.x*.36)/max(s.x*.5, 1.))*s.x*.5;
    let gleam = step(i.params0.x, .5)*step(slant, 26.)*(1. - step(16., slant)*step(slant, 20.))*step(s.x*.36, c.x + c.y);
    let tone = clamp(floor(run*8. + .5 + bayer(c)*.95 + gleam*.8), 0., 8.)/8.;
    var o = mix(rgb(15., 27., 100.), rgb(46., 68., 194.), tone);
    // The moulding throws a one-cell shadow on the enamel, longer at the top.
    let drop = select(select(5., 6., !away), 5., level > 6.);
    o = select(o, rgb(10., 19., 78.), level < drop);

    // A stamped bracket in three corners, one shade up from the enamel; the
    // crystal keeps the fourth.
    let arm = max(k.x, k.y);
    let tooled = step(i.params0.y, .5)*select(1., 0., far.x && far.y);
    let bracket = tooled*step(8., edge)*step(edge, 8.)*step(arm, 15.)*(1. - step(13., arm)*step(arm, 13.));
    let stud = tooled*step(10., k.x)*step(k.x, 10.)*step(10., k.y)*step(k.y, 10.);
    o = mix(o, rgb(104., 128., 236.), max(bracket, stud)*.55);

    // Moulding: outline, two cells of silver, a pale inner lip.
    let along = k.x + k.y;
    let shine = select(0., 1., !away && !far.x && !far.y && ((along > 11. && along < 21.) || (along > 23. && along < 27.)));
    let face = select(rgb(240., 244., 255.), rgb(190., 201., 238.), away);
    let bevel = select(mix(rgb(210., 219., 250.), vec3(1.), shine), rgb(140., 154., 212.), away);
    o = select(o, select(rgb(150., 166., 240.), rgb(74., 92., 196.), away), level < 4.);
    o = select(o, bevel, level < 3.);
    o = select(o, mix(face, vec3(1.), shine), level < 2.);
    o = select(o, rgb(5., 10., 51.), level < 1.);
    return vec4(o, select(1., 0., level < 0.));
}
