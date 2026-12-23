// Three dots that hop in turn beside the LIVE badge while a line is being
// typed, and rest once it is complete: the skin's only motion.
fn effect(i: EffectInput) -> vec4<f32> {
    let p = i.uv*i.size; let typing = 1. - step(.999, i.reveal);
    let t = i.phase*6.2831853*14.;
    let wave = max(vec3(0.), sin(t - vec3(0., .9, 1.8)));
    let hop = wave*wave*typing;
    let x = p.x - i.size.x*.5 - vec3(-7., 0., 7.); let y = p.y - i.size.y*.5 - 1.5 + hop*4.;
    let d = sqrt(x*x + y*y) - 2.;
    let m = (1. - smoothstep(vec3(-.6), vec3(.6), d))*(.45 + .5*hop + .12*typing);
    return vec4(i.accent.rgb*vec3(.8, .72, .82), max(m.x, max(m.y, m.z)));
}
