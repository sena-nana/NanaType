// One stroke of a loaded brush: a round wet head, bristles that starve one by
// one, and a few hairs still touching at the end. Static.
fn hash(n: f32) -> f32 { return fract(sin(n*91.7 + 3.1)*437.58); }
fn soft(x: f32) -> f32 { let i = floor(x); let f = x - i; return mix(hash(i), hash(i + 1.), f*f*(3. - 2.*f)); }
fn effect(i: EffectInput) -> vec4<f32> {
    let p = i.uv*i.size; let s = i.size; let u = i.uv.x;
    let y = p.y - s.y*.5 - .5*sin(u*5. + .4);
    let hw = s.y*.33*(1. - .42*u)*sqrt(clamp((p.x + .8*soft(p.y*.9))/3.2, .02, 1.));
    let rough = (soft(p.x*.21 + 7.*step(0., y)) - .5)*(.6 + .8*u);
    let body = 1. - smoothstep(-.5, .5, abs(y) - hw - rough);
    let row = floor(y/.9); let hair = soft(p.x*.045 + row*17.3)*.6 + hash(row)*.4;
    let dry = smoothstep(.30, 1., u);
    let left = mix(1., smoothstep(dry*.86, dry*.86 + .14, hair), smoothstep(.28, .45, u));
    return vec4(vec3(.0085, .0083, .0078), body*left);
}
