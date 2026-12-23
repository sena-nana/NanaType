// A lacquered plaque in a half-round gilt moulding. Three octaves of one
// height field give broad tone, brushed grain and fine tooth; the slope comes
// from the noise itself, so no neighbour is sampled for it.
// Logical pixels throughout; linear, straight alpha out.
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
    return vec3(a + (b-a)*u.x + (c-a)*u.y + k*u.x*u.y,
        du * (vec2(b-a, c-a) + k*u.yx));
}
// Adds one octave to (height, gradient). `m` turns, stretches and scales; the
// gradient goes back through it by the chain rule.
fn octave(s: vec3<f32>, p: vec2<f32>, m: mat2x2<f32>, amp: f32) -> vec3<f32> {
    let n = noise(m * p);
    return s + amp * vec3(n.x - .5, n.yz * m);
}
// Rounded box: x the signed distance, yz the way out.
fn plate(p: vec2<f32>, b: vec2<f32>, r: f32) -> vec3<f32> {
    let q = abs(p) - b + r; let m = max(q, vec2(0.)); let l = length(m);
    let side = select(vec2(0.,1.), vec2(1.,0.), q.x > q.y);
    let g = select(side, m/max(l, 1e-4), l > 0.);
    return vec3(l + min(max(q.x,q.y),0.) - r, g*sign(p));
}
fn cover(d: f32) -> f32 { return 1. - smoothstep(-.65, .65, d); }
fn over(d: vec4<f32>, c: vec3<f32>, k: f32) -> vec4<f32> {
    let a = k + d.a*(1.-k);
    return vec4((c*k + d.rgb*d.a*(1.-k))/max(a, 1e-4), a);
}
fn effect(i: EffectInput) -> vec4<f32> {
    let s = i.size; let p = i.uv*s; let c = p - s*.5; let b = s*.5 - vec2(8.);
    let broad = octave(vec3(0.), p, mat2x2(.007,.003,-.004,.013), 1.);
    let grain = octave(broad, p, mat2x2(.010,.020,-.002,.420), .16);
    let h = octave(grain, p, mat2x2(.71,.41,-.41,.71), .07);
    // The moulding is 7px wide: its slope runs from one side to the other.
    let o = plate(c, b, 10.);
    let rim = smoothstep(-7.65, -6.35, o.x);
    let t = clamp((o.x + 7.)/7., 0., 1.);
    let slope = mix(h.yz, o.yz*(t*2. - 1.)*1.5, rim);
    let n = normalize(vec3(-slope, 1.));
    // Light from the upper left, eye straight on.
    let lit = max(dot(n, vec3(-.42,-.70,.578)), 0.);
    let nh = max(dot(n, vec3(-.236,-.394,.888)), 0.);
    let n2 = nh*nh; let n4 = n2*n2; let n16 = n4*n4*n4*n4;
    let e = 1. - n.z; let fresnel = e*e*(3. - 2.*e);
    // Shade leans cool and light leans warm; neither is a plain multiply.
    let fall = clamp(1. - length(c/s - vec2(-.22,-.45)), 0., 1.);
    let tone = clamp(.15 + .55*fall + .55*broad.x + .5*(lit - .578), 0., 1.);
    let lacquer = mix(i.base.rgb*vec3(.34,.36,.55), i.base.rgb*vec3(1.35,1.18,1.0), tone)
        + i.accent.rgb*(.05*n16*fall + .3*fresnel);
    let gilt = mix(i.border.rgb*vec3(.14,.11,.20), i.border.rgb*vec3(1.12,1.04,.86), lit)
        + vec3(1.,.93,.78)*n16*n16*.8;
    // The moulding shades the panel beside it; a hairline inlay follows it.
    let shade = 1. - .6*smoothstep(-15., -7., o.x);
    let inlay = 1. - smoothstep(.1, 1.1, abs(o.x + 12.));
    let panel = mix(lacquer*shade, i.border.rgb*(.35 + .6*fall), inlay*.75);
    let drop = 1. - smoothstep(-2., 8., plate(c - vec2(0.,2.), b, 10.).x);
    let art = over(vec4(vec3(0.), .5*drop), mix(panel, gilt, rim), cover(o.x));
    // Half a step of fixed noise hides banding in the dark falloff.
    return vec4(art.rgb + (hash(p) - .5)/510., art.a);
}
