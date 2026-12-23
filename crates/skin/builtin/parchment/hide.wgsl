// The same calfskin laid over a component's or the log's own colour: grain,
// sparse follicles and a tanned margin, all as brown stain. params0.x: the
// width of the margin. Static.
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
fn over(b: vec4<f32>, c: vec3<f32>, a: f32) -> vec4<f32> {
    let o = a + b.a*(1. - a);
    return vec4((c*a + b.rgb*b.a*(1. - a))/max(o, .0001), o);
}
fn effect(i: EffectInput) -> vec4<f32> {
    let p = i.uv*i.size; let q = min(p, i.size - p); let e = min(q.x, q.y);
    let slow = noise(mat2x2(.0052, .0021, -.0034, .0105)*p);
    let grain = noise(mat2x2(.050, .058, -.018, .160)*p);
    let nap = noise(mat2x2(.61, .37, -.29, .74)*p);
    let g = mat2x2(.196, .052, -.066, .247)*p; let id = floor(g);
    let at = (fract(g) - vec2(.5) - .34*(vec2(hash(id + 3.1), hash(id + 17.7)) - .5))*vec2(4.9, 3.9);
    let pore = (1. - smoothstep(.25, .95, length(at)))*step(.42, hash(id + 41.));
    let ragged = noise(p*.062)*.6 + noise(p*.21 + 9.)*.4;
    let wide = i.params0.x*(.45 + 1.15*ragged);
    let near = exp(-e/wide);
    var o = vec4(i.border.rgb*vec3(1.3, 1.6, 1.), .060*slow + .045*grain + .030*nap + pore*(.06 + .10*near));
    o = over(o, vec3(.44, .22, .060), .40*near);
    return over(o, vec3(.150, .060, .020), .55*(1. - smoothstep(.2, 1. + .18*wide, e)));
}
