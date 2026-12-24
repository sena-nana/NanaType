// The goal as a row of petals: each one that has been reached is in colour.
fn effect(i: EffectInput) -> vec4<f32> {
    let p = i.uv*i.size; let r = min(i.size.y*.98, 24.);
    let n = max(round(i.size.x/(r*1.34)), 1.); let q = i.size.x/n;
    let cell = floor(p.x/q); let d = (p - vec2((cell + .5)*q, i.size.y*.5))/r;
    let g = vec2(.4695*d.x + .8829*d.y, .4695*d.y - .8829*d.x) + vec2(0., -.46);
    let uv = (vec2(g.x/.62, g.y) + vec2(1., 1.1))/vec2(2., 1.3);
    let c = sample0(uv)*vec4(1., 1., 1., step(max(abs(uv.x - .5), abs(uv.y - .5)), .5));
    let on = smoothstep(cell, cell + .35, i.progress*n);
    return mix(vec4(.72, .33, .46, c.a*.30), c, on);
}
