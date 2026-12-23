// Machine learning: a lavender node network laid over a graphite plate, dense
// at the right and thinning out behind the text, plus four viewfinder
// brackets. Static; the pulses that travel two of its paths are their own
// program (pulse.wgsl), which repeats the node positions it needs.
// Logical pixels throughout; linear, straight alpha out.
// The grid hangs from the top right corner, so those paths stay put whatever
// the window's size. Each cell may hold one node, linked to its right, lower
// and diagonal neighbours; a pixel only needs the 3x3 cells around it.
const CELL = 32.;
fn hash(p: vec2<f32>) -> f32 {
    var q = fract(p * vec2(.1031, .1030));
    q += dot(q, q.yx + 33.33);
    return fract((q.x + q.y) * q.x);
}
// xy: position from the top right corner; z: strength, 0 where the cell is
// empty; w: a per-node random used to thin out links. span: where the network
// starts, where it is densest, and the last place a node may stand.
fn node(c: vec2<f32>, span: vec3<f32>) -> vec4<f32> {
    let k = hash(c + 17.); let h = vec3(k, fract(k*17.3), fract(k*113.7));
    let at = (c + .5 + (h.xy - .5)*.72)*CELL;
    let t = clamp((at.x - span.x)/(span.y - span.x), 0., 1.);
    let live = step(h.z, mix(.40, .93, t))*step(span.x, at.x)*step(at.x, span.z);
    return vec4(at, live*(.10 + .62*t*sqrt(t)), fract(h.z*13.7));
}
fn link(p: vec2<f32>, a: vec4<f32>, b: vec4<f32>, keep: f32) -> f32 {
    let v = b.xy - a.xy; let q = p - a.xy;
    let d = length(q - v*clamp(dot(q, v)/dot(v, v), 0., 1.));
    return (1. - smoothstep(.2, 1.1, d))*min(a.z, b.z)*step(fract(a.w + b.w*1.7), keep);
}
fn blob(p: vec2<f32>, a: vec4<f32>) -> vec2<f32> {
    let d = length(p - a.xy); let r = 1.3 + 2.7*a.z;
    return vec2(1. - smoothstep(-.6, .6, d - r), max(0., 1. - d/(r*3.2)))*a.z;
}
fn rect(p: vec2<f32>, b: vec2<f32>, r: f32) -> f32 {
    let q = abs(p) - b + r; return length(max(q, vec2(0.))) + min(max(q.x, q.y), 0.) - r;
}
fn effect(i: EffectInput) -> vec4<f32> {
    let p = i.uv*i.size; let s = i.size; let accent = i.accent.rgb;
    let portrait = s.y > s.x; let small = s.x < 500.;
    // Brushed plate, lit from the upper left.
    let brush = hash(vec2(floor(p.y*2.), 3.)) - .5;
    var c = i.base.rgb*(1.14 - .30*i.uv.y + .05*brush);
    // A vertical nameplate owns the right rail in portrait.
    let right = select(0., -60., portrait);
    let wide = s.x + right;
    let left = right - wide*select(.70, select(.40, .60, portrait), small || portrait);
    let span = vec3(left, right, select(CELL, right, portrait));
    // Lavender haze round the dense end.
    let hv = p - vec2(wide - min(90., wide*.25), s.y*.5);
    let haze = max(0., 1. - length(hv)/min(300., s.x*.55));
    c += accent*haze*haze*.075;
    let q = p - vec2(s.x, 0.);
    // Nothing lives left of the span: whole columns skip the network.
    if (q.x > left - CELL) {
        let g = floor(q/CELL);
        let a = node(g + vec2(-1., -1.), span); let b = node(g + vec2(0., -1.), span); let d = node(g + vec2(1., -1.), span);
        let e = node(g + vec2(-1., 0.), span); let f = node(g, span); let h = node(g + vec2(1., 0.), span);
        let j = node(g + vec2(-1., 1.), span); let k = node(g + vec2(0., 1.), span); let m = node(g + vec2(1., 1.), span);
        var l = max(max(link(q, a, b, .90), link(q, b, d, .90)), max(link(q, e, f, .90), link(q, f, h, .90)));
        l = max(l, max(max(link(q, j, k, .90), link(q, k, m, .90)), max(link(q, a, e, .84), link(q, e, j, .84))));
        l = max(l, max(max(link(q, b, f, .84), link(q, f, k, .84)), max(link(q, d, h, .84), link(q, h, m, .84))));
        l = max(l, max(max(link(q, a, f, .40), link(q, b, h, .40)), max(link(q, e, k, .40), link(q, f, m, .40))));
        var n = max(max(max(blob(q, a), blob(q, b)), max(blob(q, d), blob(q, e))), max(blob(q, f), blob(q, h)));
        n = max(n, max(blob(q, j), max(blob(q, k), blob(q, m))));
        c += accent*n.y*n.y*.10;
        // A small window has text running over all of it.
        let calm = select(1., .6, small && !portrait);
        c = mix(c, accent, l*.56*calm);
        c = mix(c, mix(accent, vec3(1.), .10*n.x), n.x*calm);
    }
    // Viewfinder brackets, dropped where the plate has no room for them.
    if (!small) {
        let low = s.y < 80.; let inset = select(8., 6., low); let arm = select(16., 9., low);
        let m = min(p, s - p) - inset;
        // The portrait nameplate owns the top right corner.
        let taken = select(0., 1., portrait && p.x > s.x*.5 && p.y < s.y*.5);
        let inner = step(0., min(m.x, m.y))*step(max(m.x, m.y), arm);
        c = mix(c, accent, inner*step(min(m.x, m.y), 2.)*(1. - taken)*.72);
    }
    // Machined edge: the seam, then a lip lit along the top.
    let edge = rect(p - s*.5, s*.5, 6.);
    let lip = mix(i.border.rgb*2.2, i.border.rgb*.8, smoothstep(0., .7, i.uv.y));
    c = mix(c, lip, 1. - smoothstep(.6, 1.5, abs(edge + .7)));
    return vec4(c + (hash(p) - .5)/510., 1. - smoothstep(-.65, .65, edge + .3));
}
