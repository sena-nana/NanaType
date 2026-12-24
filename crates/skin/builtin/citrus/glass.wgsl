// The countdown's glass of soda: the level is what is left of the time.
// sample0: the glass filled to the top, sample1: the same glass empty. Static
// between steps. Drawn on a 112 x 200 sheet at any size.
fn aa(d: f32) -> f32 { return 1. - smoothstep(-.65, .65, d); }
fn cube(p: vec2<f32>, a: f32, h: f32) -> f32 {
    let v = vec2(cos(a)*p.x + sin(a)*p.y, cos(a)*p.y - sin(a)*p.x);
    let q = abs(v) - h + 4.; return length(max(q, vec2(0.))) + min(max(q.x, q.y), 0.) - 4.;
}
fn effect(i: EffectInput) -> vec4<f32> {
    let k = min(i.size.x/112., i.size.y/200.);
    let p = (i.uv - .5)*i.size/k + vec2(56., 100.); let uv = p/vec2(112., 200.);
    let on = step(max(abs(uv.x - .5), abs(uv.y - .5)), .5);
    let level = mix(191., 50., i.progress);
    let y = p.y - level - 2.4*sin(p.x*.13);
    let wet = aa(-y*k);
    var o = mix(sample1(uv), sample0(uv), wet)*vec4(1., 1., 1., on);
    // Inside the glass, whose sides draw in toward the foot.
    let wall = 12. + 12.*clamp((p.y - 42.)/144., 0., 1.);
    let inside = aa((abs(p.x - 57.) - 57. + wall + 1.5)*k)*step(p.y, 189.);
    let line = aa((abs(y) - 1.2)*k)*inside*step(.004, i.progress);
    o = vec4(mix(o.rgb, vec3(1., .92, .56), line), max(o.a, line));
    // Two cubes of ice ride on it while there is enough to float them.
    let float = smoothstep(.12, .22, i.progress);
    let a = cube(p - vec2(42., level + 16.), -.21, 11.5); let b = cube(p - vec2(74., level + 21.), .28, 10.);
    let d = min(a, b); let ice = (aa(d*k)*.36 + aa((abs(d) - .6)*k)*.45)*float*inside;
    return vec4(mix(o.rgb, vec3(1.), ice), max(o.a, ice));
}
