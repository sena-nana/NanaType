// The dialogue's lacquer laid over a component's own colour: a gloss at the
// upper left, lamplight from the upper right, shade toward the frame, and gilt
// lozenges along the cinnabar rim. The middle stays plain for the text.
fn aa(d: f32, w: f32) -> f32 { return 1. - smoothstep(w - .5, w + .5, d); }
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
// Straight alpha over what is already in "b".
fn over(b: vec4<f32>, c: vec3<f32>, a: f32) -> vec4<f32> {
    let o = a + b.a*(1. - a);
    return vec4((c*a + b.rgb*b.a*(1. - a))/max(o, .0001), o);
}
fn effect(i: EffectInput) -> vec4<f32> {
    let p = i.uv*i.size; let s = i.size; let q = min(p, s - p);
    let across = q.y < q.x; let e = min(q.x, q.y); let board = step(6., e);
    let run = select(p.y - s.y*.5, p.x - s.x*.5, across);
    let sheen = noise(p*vec2(.011, .026) + 3.);
    let fall = max(0., 1. - length((p - vec2(s.x - 14., 4.))/vec2(min(260., s.x*.62), min(170., s.y*.95))));
    var o = vec4(vec3(1., .30, .075), board*fall*fall*(.11 + .05*sheen));
    let gloss = max(0., 1. - length((p - vec2(8.))/vec2(min(190., s.x*.5), min(60., s.y*.6))));
    o = over(o, vec3(1., .62, .48), board*gloss*gloss*(.03 + .05*sheen));
    o = over(o, vec3(.004, .001, .001), board*.45*(1. - smoothstep(6., 22., e)));
    // Wood grain in the rim, under the gilding.
    let grain = noise(vec2(run*.05, e*1.1 + select(0., 9., across)));
    o = over(o, vec3(.05, .004, .003), (1. - board)*.5*grain);
    let open = smoothstep(9., 11., max(q.x, q.y));
    let x = abs(fract(run/9. + .5) - .5)*9.; let y = abs(e - 3.2);
    let gilt = max(aa(abs(x*.62 + y - 1.7), .28)*.9, aa(length(vec2(4.5 - x, y)), .5)*.8);
    return over(o, i.border.rgb*1.15, gilt*open);
}
