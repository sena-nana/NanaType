// A wire that is a meter, a spark where it has got. Static.
fn hair(d: f32, w: f32) -> f32 { return 1. - smoothstep(w - .5, w + .5, abs(d)); }
fn effect(i: EffectInput) -> vec4<f32> {
    let p = i.uv*i.size;
    let mid = i.size.y*.5; let x = p.x - i.progress*i.size.x; let y = p.y - mid;
    let lit = step(x, 0.); let live = step(.001, i.progress);
    let flare = max(0., 1. - length(vec2(x/26., y/1.7)))*live; let r = length(vec2(x, y));
    let glow = max(0., 1. - r/min(mid, 8.)); let core = (1. - smoothstep(1.8, 3., r))*live;
    return vec4(vec3(1.), max(max(hair(y, mix(.55, .95, lit))*mix(.30, 1., lit), flare), max(core, glow*glow*.6*live)));
}
