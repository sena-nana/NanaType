// The countdown as a trail of blocks winding through 13 by 17 cells; it gets
// shorter from its end. Static between steps.
fn rgb(r: f32, g: f32, b: f32) -> vec3<f32> { return pow(vec3(r, g, b)/255., vec3(2.2)); }
fn effect(i: EffectInput) -> vec4<f32> {
    let k = i.size.y/152.; let p = floor(i.uv*i.size/k);
    let ink = rgb(15., 56., 15.); let mid = rgb(48., 98., 48.); let pale = rgb(139., 172., 15.);
    let q = p - 8.; let c = floor(q/8.); let u = q - c*8.;
    let inside = step(0., min(c.x, c.y))*step(c.x, 12.)*step(c.y, 16.);
    // Even rows run across, alternating; odd rows hold the one cell that turns.
    let lane = floor(c.y*.5); let back = step(.5, fract(lane*.5)); let turn = step(.5, fract(c.y*.5));
    let at = lane*14. + mix(mix(c.x, 12. - c.x, back), 13., turn);
    let path = inside*mix(1., step(abs(c.x - 12.*(1. - back)), .5), turn);
    let n = max(round(i.progress*125.), 0.);
    let on = path*step(at, n - .5); let head = on*step(n - 1.5, at);
    let core = step(2., min(u.x, u.y))*step(max(u.x, u.y), 5.);
    let alternate = step(fract(at*.5), .25);
    var o = pale;
    let pip = step(3., min(u.x, u.y))*step(max(u.x, u.y), 4.);
    o = mix(o, mid, path*(1. - on)*pip*alternate);
    o = mix(o, ink, on);
    o = mix(o, mix(pale, rgb(196., 217., 74.), head), on*core*max(alternate, head));
    let e = min(min(p.x, 119. - p.x), min(p.y, 151. - p.y));
    return vec4(mix(ink, o, step(3., e)), step(0., e));
}
