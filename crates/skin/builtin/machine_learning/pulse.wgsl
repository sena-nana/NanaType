// An activation running left to right through the network in artwork.wgsl: the
// only moving part of the skin. The nodes are that file's, measured from the
// top right corner; its hash, cell size and link odds decide them.
// The path is eight links long and a vec4 holds four side by side, from
// (ax, ay) to (bx, by). x the lit trail behind a pulse at "head", y its glow.
fn run(q: vec2<f32>, ax: vec4<f32>, ay: vec4<f32>, bx: vec4<f32>, by: vec4<f32>, head: f32) -> vec2<f32> {
    let vx = bx - ax; let vy = by - ay; let ux = q.x - ax; let uy = q.y - ay;
    let t = clamp((ux*vx + uy*vy)/(vx*vx + vy*vy), vec4(0.), vec4(1.));
    let dx = ux - vx*t; let dy = uy - vy*t;
    let d = sqrt(dx*dx + dy*dy);
    let lag = head - vec4(0., 1., 2., 3.) - t;
    let trail = step(vec4(0.), lag)*max(vec4(0.), 1. - lag*1.5);
    let lit = trail*trail*(1. - smoothstep(vec4(.2), vec4(1.5), d));
    let near = trail*max(vec4(0.), 1. - d*.16);
    let glow = near*near;
    return vec2(max(max(lit.x, lit.y), max(lit.z, lit.w)), max(max(glow.x, glow.y), max(glow.z, glow.w)));
}
fn effect(i: EffectInput) -> vec4<f32> {
    let q = i.uv*i.size - vec2(i.size.x, 0.);
    // Whole numbers of runs per loop. The pulse enters and leaves beyond the
    // ends of its path, so the wrap falls while nothing is lit.
    let head = fract(i.phase*3. + .40)*11. - .5;
    let m = max(run(q, vec4(-209.9, -180.9, -141.4, -114.5), vec4(41.0, 58.4, 49.7, 53.5),
            vec4(-180.9, -141.4, -114.5, -77.2), vec4(58.4, 49.7, 53.5, 53.9), head),
        run(q, vec4(-77.2, -82.8, -39.6, -17.5), vec4(53.9, 81.9, 90.8, 80.2),
            vec4(-82.8, -39.6, -17.5, 24.3), vec4(81.9, 90.8, 80.2, 120.0), head - 4.));
    let a = m.x + m.y*.38*(1. - m.x);
    return vec4(mix(i.accent.rgb, vec3(1.), m.x*.55), a*.95);
}
