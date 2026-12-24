// Caustics by the refracted wavefront: light through a small patch of surface
// spreads over an area equal to the determinant of the ray map, so brightness
// is one over it. The heights are sines, so the second derivatives are exact.
fn bend(q: vec2<f32>, k: vec2<f32>, a: f32, w: f32) -> vec3<f32> {
    let h = -a*sin(dot(q, k) + w);
    return h*vec3(k.x*k.x, k.y*k.y, k.x*k.y);
}
fn effect(i: EffectInput) -> vec4<f32> {
    let s = i.uv*i.size;
    let t = i.phase*6.2831853;
    // The sandy floor runs away from the viewer.
    let k = clamp(s.y/i.size.y, 0., 1.);
    let z = 1./(.66 + .34*k);
    var q = vec2((s.x - i.size.x*.5)*z*.050, z*7.4);
    q = q + .35*vec2(sin(q.y*.9 + t), cos(q.x*.7 - t));
    let b = bend(q, vec2(1.10, .35), .42, t*2.) + bend(q, vec2(-.62, 1.16), .40, -t*3.)
        + bend(q, vec2(.45, -1.58), .22, t*4.) + bend(q, vec2(-1.92, -.52), .15, t*3.)
        + bend(q, vec2(1.75, 1.90), .085, -t*5.) + bend(q, vec2(-2.35, 2.10), .055, t*6.);
    let J = (1. + b.x)*(1. + b.y) - b.z*b.z;
    let I = 1./(.16 + abs(J));
    let web = smoothstep(1.15, 3.6, I);
    let hot = smoothstep(3.4, 5.6, I);
    let c = mix(vec3(.10, .52, .50), vec3(.52, .92, .86), hot);
    let a = (web*.22 + hot*.12)*smoothstep(0., .55, k)*smoothstep(20., 60., s.x)*smoothstep(20., 60., i.size.x - s.x);
    return vec4(c, a*(.55 + .45*smoothstep(.25, .8, i.uv.x)));
}
