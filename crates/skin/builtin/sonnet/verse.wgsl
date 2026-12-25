// Lines of verse that turn to light a letter at a time. params0.x: 0 the
// countdown, fourteen lines spent one after another with the next one waiting
// below; 1 the goal, one line lit as far as the total has come.
// Still between steps; what leaves the letters is dust.wgsl. The lettering is
// a mask, drawn at twice its size in logical pixels.
const GOLD = vec3<f32>(1., .765, .407);
const PAPER = vec3<f32>(1., .94, .82);
fn hash(p: vec2<f32>) -> f32 {
    var q = fract(p*vec2(.1031, .1030)); q += dot(q, q.yx + 33.33);
    return fract((q.x + q.y)*q.x);
}
fn over(b: vec4<f32>, c: vec3<f32>, a: f32) -> vec4<f32> {
    let o = a + b.a*(1. - a); return vec4((c*a + b.rgb*b.a*(1. - a))/max(o, .0001), o);
}
// Row "n" of fourteen, "k" the size it is set at; y runs down from its top.
fn tap(p: vec2<f32>, n: f32, k: f32) -> f32 {
    let q = p/k; let y = clamp(q.y, .5, 35.5);
    let on = step(0., q.y)*step(q.y, 36.)*step(0., q.x)*step(q.x, 300.);
    return sample0(vec2(clamp(q.x/300., 0., 1.), (n*36. + y)/504.)).a*on;
}
// Four taps: at normal scale each pixel covers more than one texel.
fn row(p: vec2<f32>, n: f32, k: f32) -> f32 {
    let e = vec2(.24, -.24);
    return (tap(p + e.xx, n, k) + tap(p + e.xy, n, k) + tap(p + e.yx, n, k) + tap(p + e.yy, n, k))*.25;
}
fn vow(p: vec2<f32>) -> f32 {
    return sample0(clamp(p/vec2(408., 48.), vec2(0.), vec2(1.))).a*step(p.x, 408.)*step(0., p.y)*step(p.y, 48.);
}
fn effect(i: EffectInput) -> vec4<f32> {
    let p = i.uv*i.size; let grain = hash(floor(p*1.25) + 9.);
    if (i.params0.x > .5) {
        let q = p - vec2(0., i.size.y - 48.); let f = 7. + 392.*i.progress;
        let ink = vow(q); let shade = vow(q - vec2(0., 1.2));
        let lit = 1. - smoothstep(f - 5., f + 5., q.x + (grain - .5)*7.);
        let fresh = lit*smoothstep(f - 90., f, q.x);
        var o = vec4(.010, .006, .003, shade*.55);
        o = over(o, mix(PAPER, GOLD, lit*.75), ink*mix(.58, 1., lit));
        o = over(o, vec3(1., .93, .74), ink*fresh*.55);
        let spot = max(0., 1. - length((q - vec2(f, 25.))*vec2(1., .8))/13.);
        return over(o, GOLD, spot*spot*.75*step(.002, i.progress));
    }
    // Each line has a fourteenth of the time; its last letter goes just before.
    let run = min((1. - i.progress)*14., 13.9999); let n = floor(run); let t = run - n;
    let q = p - vec2(0., i.size.y - 64.); let f = t*304.;
    let ink = row(q, n, 1.); let shade = row(q - vec2(0., 1.2), n, 1.);
    let keep = smoothstep(f - 5., f + 5., q.x + (grain - .5)*9.);
    let come = smoothstep(grain*.5, grain*.5 + .5, clamp(t*22. + step(n, .5), 0., 1.));
    let live = step(.0005, i.progress);
    let warm = 1. - smoothstep(f, f + 42., q.x);
    var o = vec4(.010, .006, .003, shade*keep*come*.6*live);
    o = over(o, mix(PAPER, GOLD, warm*.8), ink*keep*come*live);
    let next = q - vec2(0., 28.);
    let after = step(n, 12.5)*live;
    o = over(o, vec3(.010, .006, .003), row(next - vec2(0., 1.), n + 1., .8)*.35*after);
    o = over(o, PAPER, row(next, n + 1., .8)*.78*after);
    let spot = max(0., 1. - length((q - vec2(f, 20.))*vec2(1., .9))/11.);
    return over(o, GOLD, spot*spot*.55*live);
}
