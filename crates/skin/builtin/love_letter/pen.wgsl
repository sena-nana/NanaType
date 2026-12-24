// One line drawn with a soft nib: it swells, thins and lifts off at the end.
// Static.
fn effect(i: EffectInput) -> vec4<f32> {
    let p = i.uv*i.size; let s = i.size; let x = p.x;
    let y = s.y*.5 + 1.1*sin(x*.05) + .5*sin(x*.13 + 1.);
    let w = (1.35 + .6*sin(x*.045 + 1.) + .35*sin(x*.12))*min(1., (s.x - x)/14. + .18)*smoothstep(0., 3., x + 1.);
    // Ink runs a shade darker where the nib was slow.
    let slow = .5 + .5*sin(x*.045 + 1.);
    let c = mix(vec3(.27, .022, .050), vec3(.150, .009, .026), slow);
    return vec4(c, 1. - smoothstep(w - .5, w + .5, abs(p.y - y)));
}
