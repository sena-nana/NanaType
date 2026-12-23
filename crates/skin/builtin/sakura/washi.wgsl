// The dialogue's washi laid over a component's own colour: kozo fibres and a
// blush at two corners. The middle stays plain for the text.
fn hash(p: vec2<f32>) -> f32 {
    var q = fract(p * vec2(.1031, .1030));
    q += dot(q, q.yx + 33.33);
    return fract((q.x + q.y) * q.x);
}
// Value noise in x, its gradient in yz.
fn noise(p: vec2<f32>) -> vec3<f32> {
    let i = floor(p); let f = p - i; let u = f*f*(3. - 2.*f); let du = 6.*f*(1. - f);
    let a = hash(i); let b = hash(i + vec2(1.,0.)) - a; let c = hash(i + vec2(0.,1.)) - a;
    let d = hash(i + vec2(1.,1.)) - a - b - c;
    return vec3(a + b*u.x + c*u.y + d*u.x*u.y, du*vec2(b + d*u.y, c + d*u.x));
}
fn fibre(p: vec2<f32>, m: mat2x2<f32>, w: f32) -> f32 {
    let n = noise(m*p);
    let slope = max(length(n.yz*m), .004);
    let gap = noise(m*p*2.3 + 17.).x;
    return (1. - smoothstep(w*.4, w + .7, abs(n.x - .5)/slope))*smoothstep(.45, .72, gap);
}
// Straight alpha over what is already in "b".
fn over(b: vec4<f32>, c: vec3<f32>, a: f32) -> vec4<f32> {
    let o = a + b.a*(1. - a);
    return vec4((c*a + b.rgb*b.a*(1. - a))/max(o, .0001), o);
}
fn effect(i: EffectInput) -> vec4<f32> {
    let p = i.uv*i.size; let s = i.size; let accent = i.accent.rgb;
    let cloud = noise(p*vec2(.017, .023)).x - .5;
    // The washes keep to the corners of a tall panel and shrink with a low one.
    let reach = clamp(s.y*.62, 40., 128.);
    let near = length((p - vec2(24., s.y + 14.))*vec2(.5, 1.)) + cloud*reach*.36;
    let far = length((p - vec2(s.x - 16., -12.))*vec2(.5, 1.)) + cloud*reach*.36;
    let blush = 1. - smoothstep(reach*.15, reach, near); let haze = 1. - smoothstep(reach*.15, reach, far);
    var o = vec4(mix(vec3(1., .78, .86), accent, .22), blush*.34 + haze*.40);
    o = over(o, vec3(1., .985, .98), fibre(p, mat2x2(.0058, .013, -.0036, .031), .5)*.6);
    return over(o, mix(accent, vec3(.42, .30, .22), .5), fibre(p + 90., mat2x2(.0074, -.016, .0042, .034), .25)*.11);
}
