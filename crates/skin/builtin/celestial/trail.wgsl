// The meter's fill: a trail that brightens towards the star at its head.
fn effect(i: EffectInput) -> vec4<f32> {
    let p = i.uv*i.size; let s = i.size; let r = min(6., s.y*.5);
    let v = p - vec2(s.x - r, s.y*.5);
    let run = clamp(p.x/max(s.x - r, 1.), 0., 1.);
    let hair = (1. - smoothstep(.5, 1.3, abs(v.y)))*step(v.x, 0.)*run*(.25 + .75*run);
    let a = sqrt(abs(v)/r);
    let star = 1. - smoothstep(-.6, .6, (a.x + a.y - 1.)*r*.6);
    let halo = max(1. - length(v)/r, 0.);
    let o = max(max(hair, star), halo*halo*.5);
    return vec4(mix(vec3(1., .72, .34), vec3(1., .93, .76), max(star, hair*run)), o);
}
