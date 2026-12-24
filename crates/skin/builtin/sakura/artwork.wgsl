// Sakura: a pane of frosted glass whose frost thins toward the blossom. Near
// the text the branch behind it is only a pink haze; at the corner it comes
// out in front of the pane and over its rim. Static; falling petals are their
// own small program (drift.wgsl).
// params0.x: 0 the full plate, 1 portrait, 2 compact; both leave the branch out.
// Logical pixels throughout; linear, straight alpha out.
fn aa(d: f32) -> f32 { return 1. - smoothstep(-.65, .65, d); }
fn hash(p: vec2<f32>) -> f32 {
    var q = fract(p * vec2(.1031, .1030));
    q += dot(q, q.yx + 33.33);
    return fract((q.x + q.y) * q.x);
}
fn rect(p: vec2<f32>, b: vec2<f32>, r: f32) -> f32 {
    let q = abs(p) - b + r; return length(max(q, vec2(0.))) + min(max(q.x, q.y), 0.) - r;
}
fn effect(i: EffectInput) -> vec4<f32> {
    let p = i.uv*i.size; let s = i.size; let accent = i.accent.rgb;
    let full = i.params0.x < .5;
    let lo = select(vec2(2.), vec2(4., 24.), full);
    let hi = select(s - vec2(2., 4.), s - vec2(36., 6.), full);
    let mid = (lo + hi)*.5; let half = (hi - lo)*.5; let r = select(14., 20., full);
    let edge = rect(p - mid, half, r); let u = (p - lo)/(hi - lo);

    // 0 at the lower left, 1 at the upper right: how far the frost has thinned.
    let t = clamp((u.x - .4*(u.y - .7))/1.16, 0., 1.);
    let thin = smoothstep(.40, 1., t);
    var c = mix(vec3(1., .930, .955), mix(i.base.rgb, accent, .07), clamp(t*.9 + u.y*.2, 0., 1.));
    c += (hash(floor(p*1.5)) - .5)*.035*(1. - .7*thin);
    var body = mix(.945, select(.86, .60, full), thin);
    // Light caught in the thickness of the glass, all round.
    let glow = 1. - smoothstep(0., 13., -edge);
    c = mix(c, vec3(1.), glow*.42); body = mix(body, .97, glow*.35);

    var ink = vec4(0.); var near = 0.;
    if (full) {
        let w = p - vec2(s.x + 26., 126.);
        let uv = (vec2(762., 248.) + mat2x2(1.7349, .1213, -.1213, 1.7349)*w)/vec2(768., 264.);
        let on = step(max(abs(uv.x - .5), abs(uv.y - .5)), .5);
        ink = sample0(uv)*vec4(1., 1., 1., on); let mist = sample1(uv)*vec4(1., 1., 1., on);
        // In front of the pane at the corner and wherever it crosses the rim.
        near = max(smoothstep(.66, .82, t), 1. - smoothstep(3., 20., -edge));
        let haze = mist.a*(1. - near)*.62;
        c = mix(c, mist.rgb, haze); body = max(body, haze);
    }
    // The rim: white, brightest to the upper left.
    let lit = clamp(1. - .35*u.y - .15*u.x, 0., 1.);
    let line = aa(abs(edge + .9) - .7)*lit;
    c = mix(c, vec3(1.), line); body = max(body, line*.96);
    c = mix(c, mix(i.border.rgb, accent, .1), aa(abs(edge + .2) - .3)*.45);

    let inside = aa(edge); var alpha = inside*body;
    let fall = rect(p - mid - vec2(0., 4.), half, r);
    let shade = (1. - smoothstep(-3., 9., fall))*.16*(1. - inside);
    c = mix(mix(accent, vec3(.05, .01, .03), .3), c, inside/max(inside + shade, 1e-4));
    alpha += shade;
    let a = ink.a*near; let o = a + alpha*(1. - a);
    c = mix(c, ink.rgb, a/max(o, 1e-4)); alpha = o;
    return vec4(c + (hash(p) - .5)/510., alpha);
}
