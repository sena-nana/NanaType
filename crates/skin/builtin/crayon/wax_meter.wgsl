// The scribbled surface of a meter: bare paper between the strokes and in the
// pits of its tooth. Static.
fn hash(p: vec2<f32>) -> f32 {
    var q = fract(p * vec2(.1031, .1030));
    q += dot(q, q.yx + 33.33);
    return fract((q.x + q.y) * q.x);
}
// Value noise: x the value, yz its gradient.
fn noise(p: vec2<f32>) -> vec3<f32> {
    let i = floor(p); let f = p - i;
    let u = f*f*(3. - 2.*f); let du = 6.*f*(1. - f);
    let a = hash(i); let b = hash(i + vec2(1.,0.));
    let c = hash(i + vec2(0.,1.)); let k = a - b - c + hash(i + vec2(1.,1.));
    return vec3(a + (b-a)*u.x + (c-a)*u.y + k*u.x*u.y, du*(vec2(b-a, c-a) + k*u.yx));
}
// The paper's tooth: x the height, y how much the lamp at the upper left sees.
fn tooth(p: vec2<f32>) -> vec2<f32> {
    let m = mat2x2(.57, .31, -.31, .57); let f = mat2x2(1.02, -.44, .44, 1.02);
    let a = noise(m*p); let b = noise(f*p + 11.);
    let slope = .62*(a.yz*m) + .34*(b.yz*f);
    return vec2(.62*a.x + .38*b.x, dot(slope, vec2(-.515, -.857)));
}
fn effect(i: EffectInput) -> vec4<f32> {
    let p = i.uv*i.size; let t = tooth(p);
    let zig = abs(fract((p.x + p.y*.9 + .8*sin(p.y*.9))/4.8) - .5)*2.;
    return vec4(vec3(1., .965, .863), clamp(.50*smoothstep(.62, .84, zig) + .42*(1. - smoothstep(.30, .44, t.x)), 0., .72));
}
