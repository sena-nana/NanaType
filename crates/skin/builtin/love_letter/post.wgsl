// What a gift arrives in. params0.x: 0 = the front of an open envelope, whose
// flap and letter stand above it; 1 = a stamp with a perforated edge. Static.
fn line(d: f32, w: f32) -> f32 { return 1. - smoothstep(w - .5, w + .6, abs(d)); }
fn rect(p: vec2<f32>, b: vec2<f32>, r: f32) -> f32 {
    let q = abs(p) - b + r; return length(max(q, vec2(0.))) + min(max(q.x, q.y), 0.) - r;
}
fn seam(p: vec2<f32>, a: vec2<f32>, b: vec2<f32>) -> f32 {
    let u = b - a; let t = clamp(dot(p - a, u)/dot(u, u), 0., 1.); return length(p - a - u*t);
}
fn material(i: MaterialInput) -> vec4<f32> {
    let p = i.position; let s = i.size; let m = s*.5;
    if (material_param(0u).x > .5) {
        let e = min(p, s - p); let edge = min(e.x, e.y);
        // Holes sit on the edge itself, a whole number to each side.
        let n = max(round(s/7.), vec2(1.)); let step = s/n;
        let q = (fract(p/step) - .5)*step;
        let hole = min(length(vec2(q.x, e.y)), length(vec2(q.y, e.x))) - 2.1;
        var c = mix(vec3(1., .982, .922), mix(vec3(.397, .037, .078), vec3(.209, .014, .036), p.y/s.y), smoothstep(4.5, 5.5, edge));
        c = mix(c, vec3(1., .91, .79), .45*line(edge - 7.6, .35));
        return vec4(c, smoothstep(-.6, .6, hole));
    }
    // The front starts lower than the box: the letter shows in between.
    let top = 7.5; let d = rect(p - vec2(m.x, (s.y + top)*.5), vec2(m.x, (s.y - top)*.5) - .4, 3.);
    let fold = min(seam(p, vec2(1., s.y), vec2(s.x*.34, s.y*.44)), seam(p, vec2(s.x - 1., s.y), vec2(s.x*.66, s.y*.44)));
    var c = vec3(.921, .823, .665)*(1.01 - .03*p.y/s.y);
    c = mix(c, vec3(.610, .434, .254), max(.32*line(fold, .3), .8*line(d + .5, .4)));
    return vec4(c, 1. - smoothstep(-.6, .6, d));
}
