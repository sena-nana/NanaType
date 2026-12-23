// The dialogue's newsprint and corner screens over a component's own colour:
// yellow dots with the black plate a pixel off, in the lower right corner.
fn aa(d: f32) -> f32 { return 1. - smoothstep(-.65, .65, d); }
fn hash(p: vec2<f32>) -> f32 {
    var q = fract(p * vec2(.1031, .1030));
    q += dot(q, q.yx + 33.33);
    return fract((q.x + q.y) * q.x);
}
fn noise(p: vec2<f32>) -> f32 {
    let i = floor(p); let f = p - i; let u = f*f*(3. - 2.*f);
    return mix(mix(hash(i), hash(i + vec2(1.,0.)), u.x),
        mix(hash(i + vec2(0.,1.)), hash(i + vec2(1.,1.)), u.x), u.y);
}
fn screen(p: vec2<f32>, tone: f32) -> f32 {
    let q = vec2(p.x + p.y, p.y - p.x)*.70710678/6.;
    let r = 3.6*sqrt(clamp(tone, 0., 1.));
    return aa(length(fract(q) - .5)*6. - r)*smoothstep(.35, .9, r);
}
fn effect(i: EffectInput) -> vec4<f32> {
    let p = i.uv*i.size; let far = i.size - p;
    // Low parts keep the screens inside their padding, clear of the text;
    // params0.x: an alert, whose right side is always free.
    let y = clamp(i.size.y*.55 - 58., 14., 84.);
    var reach = vec2(min(y*1.5, i.size.x*.4), y);
    if (i.params0.x > .5) { reach = min(i.size*vec2(.3, .85), vec2(130., 84.)); }
    let t = max(0., 1. - length(far/reach));
    let k = max(0., 1. - length(far/min(reach, vec2(34., 26.))));
    let yellow = screen(p + vec2(1.5, 1.1), t*.95); let black = screen(p, k*.6);
    // A trace of fibre in the paper, as ink.
    let pulp = noise(p*vec2(.12, .7))*noise(p*vec2(.9, .33));
    let dots = max(yellow, black);
    return vec4(mix(i.accent.rgb, i.border.rgb, max(black, 1. - dots)), max(dots, .035*pulp));
}
