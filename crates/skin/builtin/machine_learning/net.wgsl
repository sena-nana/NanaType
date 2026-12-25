// The network, alive: nodes drift round their places, activations run through
// it from left to right, and it grows past the window's right edge and fades.
// params0: x, y how far this layer reaches past the box on the right, and above
// and below; z how strong it is; w where the network starts, from the right
// edge. params1.x: where it has faded out. Under the dialogue's text and past
// its edge are two layers of one picture, so they share all but x.
// Each 32 px cell may hold one node, linked to its right, lower and diagonal
// neighbours; a pixel only needs the 3x3 cells around it. Four at a time.
const TAU = 6.2831853;
fn hash(p: vec2<f32>) -> f32 {
    var q = fract(p*vec2(.1031, .1030)); q += dot(q, q.yx + 33.33);
    return fract((q.x + q.y)*q.x);
}
// xy the node, z its strength, 0 where the cell is empty; w its own random.
fn node(c: vec2<f32>, left: f32, edge: vec2<f32>, phase: f32) -> vec4<f32> {
    let k = hash(c + 17.); let h = vec3(k, fract(k*17.3), fract(k*113.7));
    let at = (c + .5 + (h.xy - .5)*.72)*32.;
    let t = clamp(1. - at.x/left, 0., 1.);
    let live = step(h.z, mix(.40, .93, t))*step(left, at.x);
    // Whole turns a loop, so the wrap does not show.
    let n = 2. + floor(h.y*3.);
    let d = vec2(sin(TAU*(phase*n + h.z)), cos(TAU*(phase*(n + 1.) + h.x)))*3.6;
    let fade = (1. - smoothstep(4., edge.x, at.x))*(1. - smoothstep(2., 26., max(-at.y, at.y - edge.y)));
    return vec4(at + d, live*(.10 + .62*t*sqrt(t))*fade, fract(h.z*13.7));
}
fn pot(x: vec4<f32>, y: vec4<f32>, w: vec4<f32>) -> vec4<f32> { return x/250. + y/900. + w*.22; }
// The lit stretch behind an activation, at each place's own distance along.
fn trail(pot: vec4<f32>, phase: f32) -> vec4<f32> {
    let s = fract(phase*5. - pot); let t = max(vec4(0.), 1. - s*4.2);
    return t*t*smoothstep(vec4(0.), vec4(.02), s);
}
fn best(v: vec4<f32>) -> f32 { return max(max(v.x, v.y), max(v.z, v.w)); }
// Links a-b, c-d, e-f, g-h. x the thread, y what runs along it.
fn links(p: vec2<f32>, a: vec4<f32>, b: vec4<f32>, c: vec4<f32>, d: vec4<f32>, e: vec4<f32>, f: vec4<f32>, g: vec4<f32>, h: vec4<f32>, keep: vec4<f32>, phase: f32) -> vec2<f32> {
    let u = transpose(mat4x4(a, c, e, g)); let v = transpose(mat4x4(b, d, f, h));
    let x = v[0] - u[0]; let y = v[1] - u[1]; let qx = p.x - u[0]; let qy = p.y - u[1];
    let t = clamp((qx*x + qy*y)/(x*x + y*y), vec4(0.), vec4(1.));
    let rx = qx - x*t; let ry = qy - y*t; let r = sqrt(rx*rx + ry*ry);
    let k = min(u[2], v[2])*step(fract(u[3] + v[3]*1.7), keep);
    let s = trail(mix(pot(u[0], u[1], u[3]), pot(v[0], v[1], v[3]), t), phase)*step(fract(u[3]*5.3 + v[3]*3.1), vec4(.42));
    let near = max(vec4(0.), 1. - r*.17);
    return vec2(best((1. - smoothstep(vec4(.15), vec4(1.05), r))*k),
        best(s*((1. - smoothstep(vec4(.2), vec4(1.3), r)) + .35*near*near)*smoothstep(vec4(0.), vec4(.45), k)));
}
// x the bead, y its haze, z an activation passing, w the ring of a hub.
fn beads(p: vec2<f32>, a: vec4<f32>, b: vec4<f32>, c: vec4<f32>, d: vec4<f32>, phase: f32) -> vec4<f32> {
    let u = transpose(mat4x4(a, b, c, d)); let z = u[2];
    let x = p.x - u[0]; let y = p.y - u[1]; let q = sqrt(x*x + y*y); let r = 1.1 + 2.6*z;
    let bead = 1. - smoothstep(vec4(-.6), vec4(.6), q - r);
    let haze = max(vec4(0.), 1. - q/(r*4.)); let glow = max(vec4(0.), 1. - q/11.);
    let hub = step(vec4(.80), u[3])*step(vec4(.4), z)*(1. - smoothstep(vec4(.25), vec4(1.), abs(q - r - 3.2)));
    return vec4(best(bead*z), best(haze*haze*z),
        best(trail(pot(u[0], u[1], u[3]), phase)*(bead + .55*glow*glow)*smoothstep(vec4(0.), vec4(.5), z)), best(hub*z));
}
fn effect(i: EffectInput) -> vec4<f32> {
    let over = i.params0.xy; let edge = vec2(i.params1.x, i.size.y - over.y*2.);
    let p = i.uv*i.size - vec2(i.size.x - over.x, over.y); let left = -i.params0.w;
    if (p.x < left - 40.) { return vec4(0.); }
    let g = floor(p/32.); let t = i.phase;
    let a = node(g + vec2(-1., -1.), left, edge, t); let b = node(g + vec2(0., -1.), left, edge, t); let c = node(g + vec2(1., -1.), left, edge, t);
    let d = node(g + vec2(-1., 0.), left, edge, t); let e = node(g, left, edge, t); let f = node(g + vec2(1., 0.), left, edge, t);
    let j = node(g + vec2(-1., 1.), left, edge, t); let k = node(g + vec2(0., 1.), left, edge, t); let m = node(g + vec2(1., 1.), left, edge, t);
    let l = max(max(links(p, a, b, b, c, d, e, e, f, vec4(.90), t), links(p, j, k, k, m, a, d, d, j, vec4(.90, .90, .84, .84), t)),
        max(links(p, b, e, e, k, c, f, f, m, vec4(.84), t), links(p, a, e, b, f, d, k, e, m, vec4(.40), t)));
    let n = max(max(beads(p, a, b, c, d, t), beads(p, f, j, k, m, t)), beads(p, e, e, e, e, t));
    let lit = clamp(l.y + n.z, 0., 1.);
    let q = max(clamp(max(max(l.x*.66, n.x*1.25), max(n.w*.7, n.y*.16)), 0., 1.), lit*.95);
    return vec4(mix(i.accent.rgb, vec3(1.), clamp(lit*.8 + n.x*.12, 0., 1.)), q*i.params0.z);
}
