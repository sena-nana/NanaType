// The current striking: one white pulse runs down the top of the tube within
// 0.6s of a new line and leaves before the time is up. Clear otherwise.
// The strip is 24px tall, centred on the tube, and ends at the shell's right.
fn effect(i: EffectInput) -> vec4<f32> {
    let p = i.uv*i.size;
    let t = i.line_age/.6;
    // The bend starts 28px before the shell's edge; nothing is drawn on it.
    let end = i.size.x - 28.;
    let head = -30. + (end + 230.)*t*(.55 + .45*t);
    let back = head - p.x;
    // Hot front, then a tail that ripples as the gas settles.
    let tail = exp(-max(back, 0.)*.014)*smoothstep(-8., 3., back);
    let ripple = .82 + .18*sin(back*.19)*sin(back*.071 + t*31.);
    let e = tail*ripple*(1. - t*t*t*t);
    let d = p.y - i.size.y*.5;
    let core = exp(-d*d*.15); let halo = exp(-d*d*.028);
    let keep = smoothstep(0., 10., p.x)*(1. - smoothstep(end - 6., end + 6., p.x));
    let a = clamp(e*(1.1*core + .6*halo), 0., 1.)*keep*step(t, 1.);
    return vec4(mix(mix(i.accent.rgb, vec3(.42, .30, 1.), .45), vec3(1., .95, 1.), core), a);
}
