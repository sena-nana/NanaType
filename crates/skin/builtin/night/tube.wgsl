// The same tube bent round a component, 6px inside its edge, with its light on
// the component's own colour. Glow and glass only; the middle stays clear.
// params0.x: 1 fills it with argon, which burns violet; params0.y: 1 leaves the
// upper left run free for a label.
fn aa(d: f32) -> f32 { return 1. - smoothstep(-.65, .65, d); }
fn hash(p: vec2<f32>) -> f32 {
    var q = fract(p * vec2(.1031, .1030));
    q += dot(q, q.yx + 33.33);
    return fract((q.x + q.y) * q.x);
}
// Straight alpha over what is already in "b".
fn over(b: vec4<f32>, c: vec3<f32>, a: f32) -> vec4<f32> {
    let o = a + b.a*(1. - a);
    return vec4((c*a + b.rgb*b.a*(1. - a))/max(o, .0001), o);
}
fn plate(p: vec2<f32>, b: vec2<f32>, r: f32) -> vec3<f32> {
    let q = abs(p) - b + r; let m = max(q, vec2(0.)); let l = length(m);
    let side = select(vec2(0.,1.), vec2(1.,0.), q.x > q.y);
    let g = select(side, m/max(l, 1e-4), l > 0.);
    return vec3(l + min(max(q.x, q.y), 0.) - r, g*select(vec2(-1.), vec2(1.), p > vec2(0.)));
}
fn effect(i: EffectInput) -> vec4<f32> {
    let p = i.uv*i.size; let s = i.size;
    let accent = mix(i.accent.rgb, vec3(.275, .165, 1.), i.params0.x);
    let hook = mix(48., s.x*.66, i.params0.y);
    let ring = plate(p - s*.5, s*.5 - vec2(6.), 9.);
    let r = 1.8; let d = abs(ring.x);
    let tooth = hash(floor(p*1.4));
    var o = vec4(vec3(.55, .42, .80), .012*tooth);
    let pool = 16./(d*d + 16.);
    o = over(o, accent, (.27*pool + .020/(1. + d*d*.002))*(.89 + .22*tooth));
    // Two saddles, on opposite runs.
    let k = min(length(max(abs(p - vec2(hook, 6.)) - vec2(1.4, 1.8), vec2(0.))),
        length(max(abs(p - vec2(s.x - 48., s.y - 6.)) - vec2(1.4, 1.8), vec2(0.))));
    o = over(o, vec3(.004, .002, .007), .5*exp(-k*k*.10));
    let t = d/r;
    var gas = mix(accent*mix(1.05, .45, smoothstep(.4, 1., t)), mix(vec3(1., .80, .92), vec3(.86, .82, 1.), i.params0.x), .92*exp(-t*t*5.5));
    let lean = ring.x/r - .66*dot(ring.yz, vec2(-.51, -.86));
    gas = mix(gas, vec3(1., .93, .98), .6*exp(-lean*lean*20.));
    o = over(o, gas, aa(d - r + .2));
    let across = clamp(ring.x/3.2, -1., 1.);
    let lit = max(dot(ring.yz, vec2(-.51, -.86))*across*.8 + .6*sqrt(1. - across*across), 0.);
    return over(o, mix(vec3(.05, .04, .065), vec3(.62, .58, .70), lit), aa(k - 1.2));
}
