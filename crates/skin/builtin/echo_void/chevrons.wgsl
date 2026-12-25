// A row of the menu's > marks. Those reached are written in full; the rest are
// faint, or with params0.x 1 not there at all.
fn effect(i: EffectInput) -> vec4<f32> {
    let p = i.uv*i.size; let step_x = 13.;
    let n = max(floor(i.size.x/step_x), 1.); let k = floor(p.x/step_x);
    let r = min(4.2, i.size.y*.5 - .7);
    let q = vec2(p.x - k*step_x - 3. - r, p.y - i.size.y*.5);
    let y = min(abs(q.y), r);
    let d = length(vec2(q.x + abs(q.y), 0.))*.7071 + max(abs(q.y) - y, 0.);
    let on = step(k + .5, ceil(i.progress*n - .001));
    let a = clamp(1.2 - d, 0., 1.)*step(k + .5, n)*mix(mix(.28, 0., i.params0.x), 1., on);
    return vec4(i.text.rgb, a);
}
