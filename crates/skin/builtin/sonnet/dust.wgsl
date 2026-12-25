// What rises from the letters verse.wgsl is spending or lighting. params0.x as
// there; the two agree on where the edge between lit and unlit runs.
const GOLD = vec3<f32>(1., .765, .407);
fn hash(p: vec2<f32>) -> f32 {
    var q = fract(p*vec2(.1031, .1030)); q += dot(q, q.yx + 33.33);
    return fract((q.x + q.y)*q.x);
}
// Motes leaving the letters at x = "f": each column of a layer holds one,
// which rises from the line, sways and goes out. x its core, y its glow.
fn motes(p: vec2<f32>, f: f32, base: f32, layer: f32, phase: f32) -> vec2<f32> {
    let w = 8.; let c = floor(p.x/w + layer*.37);
    let h = hash(vec2(c, layer*7. + 3.)); let k = fract(h*57.3); let m = fract(h*191.7);
    let l = fract(phase*(7. + layer) + k);
    let at = vec2((c + .5 - layer*.37)*w + (m - .5)*2. + sin(l*5. + k*6.2832)*1.4, base - 4. + 10.*(m - .5) - l*(12. + 15.*h));
    let near = smoothstep(f - 46., f - 6., at.x)*(1. - smoothstep(f + 2., f + 8., at.x));
    let d = length(p - at); let r = .55 + .65*h;
    let a = (1. - l)*smoothstep(0., .10, l)*near;
    let g = max(0., 1. - d/3.8);
    return vec2(1. - smoothstep(r - .3, r + .5, d), g*g*.5)*a;
}
fn effect(i: EffectInput) -> vec4<f32> {
    let goal = step(.5, i.params0.x); let run = min((1. - i.progress)*14., 13.9999);
    let f = mix((run - floor(run))*304., 7. + 392.*i.progress, goal);
    let q = i.uv*i.size - vec2(0., i.size.y - mix(64., 48., goal));
    let base = mix(22., 28., goal);
    // Most of the box is nowhere near the edge.
    if (q.x < f - 52. || q.x > f + 14.) { return vec4(0.); }
    let d = max(max(motes(q, f, base, 0., i.phase), motes(q, f, base, 1., i.phase)),
        max(motes(q, f, base, 2., i.phase), motes(q, f, base, 3., i.phase)))*step(.0005, i.progress);
    let a = max(d.x, d.y);
    return vec4(mix(GOLD, vec3(1., .92, .72), d.x), a);
}
