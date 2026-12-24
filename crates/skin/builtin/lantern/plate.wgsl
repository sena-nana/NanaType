// The lacquered board without its bracket and lanterns, for narrow, short,
// portrait and single-line layouts. Static.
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
fn rect(p: vec2<f32>, c: vec2<f32>, h: vec2<f32>, r: f32) -> vec3<f32> {
    let v = p - c; let q = abs(v) - h + r; let sg = select(vec2(-1.), vec2(1.), v > vec2(0.));
    if (q.x > 0. && q.y > 0.) { let l = length(q); return vec3(l - r, q*sg/l); }
    return select(vec3(q.y - r, 0., sg.y), vec3(q.x - r, sg.x, 0.), q.x > q.y);
}
fn effect(i: EffectInput) -> vec4<f32> {
    let p = i.uv*i.size; let s = i.size; let gilt = i.border.rgb;
    // Tiny windows get a slimmer frame so 12px text insets still clear it.
    let k = clamp(min(s.x, s.y)/160., .6, 1.);
    let d = rect(p, s*.5, s*.5 - 3.*k, 4.);
    let sheen = noise(p*vec2(.011, .023) + 3.);
    var c = i.base.rgb*mix(vec3(1.15, .95, .90), vec3(.45, .38, .42), i.uv.y)*(.82 + .36*sheen);
    let fall = max(0., 1. - length((p - vec2(s.x - 16., 4.))/min(vec2(230.), s*vec2(.75, .9))));
    c += vec3(1., .30, .075)*fall*fall*(.10 + .03*sheen);
    c *= 1. - .5*smoothstep(-16.*k, -7.*k, d.x);
    c = mix(c, vec3(.462, .032, .028), aa(-d.x - 6.8*k));
    c = mix(c, gilt, aa(abs(d.x + 7.4*k) - .65));
    let alpha = aa(d.x);
    let drop = .32*(1. - smoothstep(-2., 3., d.x - 1.));
    let total = alpha + (1. - alpha)*drop;
    return vec4(c*alpha/max(total, 1e-4) + (hash(p) - .5)/510., total);
}
