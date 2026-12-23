// The same laid paper laid over a component's own colour: wire marks, fibre
// and the gutter beside its spine, all as faint ink.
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
fn effect(i: EffectInput) -> vec4<f32> {
    let p = i.uv*i.size;
    let cloud = noise(p*vec2(.013, .021));
    let fibre = noise(mat2x2(.06, .31, -.02, .93)*p);
    let laid = .5 + .5*cos(p.y*1.5708);
    let chain = 1. - smoothstep(.3, 1.6, abs(fract((p.x - 5.)/58.) - .5)*58.);
    let gutter = exp(-max(p.x - 5., 0.)*.23)*step(5., p.x);
    let a = .018*cloud + .016*fibre + .008*laid + .012*chain + .15*gutter;
    return vec4(i.border.rgb, a);
}
