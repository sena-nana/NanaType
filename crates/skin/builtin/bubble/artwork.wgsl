// Candy sticker: a thick slab of pink jelly in a plum outline, with a
// colour-block shadow set off to the lower right. Static; the heart on its
// corner is its own program (heart.wgsl).
// params0.x: 0 the full bubble, 1 portrait, 2 compact, 3 single line; only the
// full one has a tail.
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
fn tri(p: vec2<f32>, a: vec2<f32>, b: vec2<f32>, c: vec2<f32>) -> f32 {
    let e0 = b - a; let e1 = c - b; let e2 = a - c;
    let v0 = p - a; let v1 = p - b; let v2 = p - c;
    let pq0 = v0 - e0*clamp(dot(v0, e0)/dot(e0, e0), 0., 1.);
    let pq1 = v1 - e1*clamp(dot(v1, e1)/dot(e1, e1), 0., 1.);
    let pq2 = v2 - e2*clamp(dot(v2, e2)/dot(e2, e2), 0., 1.);
    let sg = sign(e0.x*e2.y - e0.y*e2.x);
    let d = min(min(vec2(dot(pq0, pq0), sg*(v0.x*e0.y - v0.y*e0.x)), vec2(dot(pq1, pq1), sg*(v1.x*e1.y - v1.y*e1.x))), vec2(dot(pq2, pq2), sg*(v2.x*e2.y - v2.y*e2.x)));
    return -sqrt(d.x)*sign(d.y);
}
// A pocket of air: lit rim below, a dark one above, a spark at the upper left.
fn air(c: vec3<f32>, v: vec2<f32>, r: f32, pink: vec3<f32>) -> vec3<f32> {
    let d = length(v); let ring = 1. - smoothstep(.3, 1.3, abs(d - r + .6));
    let low = clamp(.5 + .5*(v.x*.5 + v.y*.86)/r, 0., 1.);
    var o = mix(c, mix(pink, vec3(1.), low), ring*mix(.45, .9, low));
    return mix(o, vec3(1.), aa(length(v + r*.34) - r*.18)*.9);
}
fn effect(i: EffectInput) -> vec4<f32> {
    let p = i.uv*i.size; let s = i.size;
    let full = i.params0.x < .5; let single = i.params0.x > 2.5;
    let plum = i.border.rgb; let pink = i.accent.rgb;
    var lo = select(vec2(3.), vec2(18., 22.), full);
    var hi = select(s - vec2(9.), s - vec2(36., 28.), full);
    var off = select(5., 8., full); var ink = select(3., 4.5, full);
    if (single) { lo = vec2(3., 2.); hi = s - vec2(7., 6.); off = 4.; ink = 2.5; }
    let mid = (lo + hi)*.5; let half = (hi - lo)*.5;
    let r = min(select(20., 30., full), min(half.x, half.y));
    let slab = rect(p - mid, half, r);
    var d = slab; var block = rect(p - mid - off, half, r);
    if (full) {
        // A short rounded tail sweeping down to the left. Its shadow is the hull
        // of two copies, from a quarter of the way along to the full offset, so
        // that no dark gap opens between the two.
        let a = vec2(lo.x + 86., hi.y - 8.); let b = vec2(lo.x + 132., hi.y - 8.); let c = vec2(lo.x + 64., hi.y + 17.);
        let n = off*.25;
        d = min(d, tri(p, a, b, c) - 3.5);
        block = min(block, min(min(tri(p, a + n, b + n, b + off), tri(p, a + n, b + off, c + off)), tri(p, a + n, c + off, c + n)) - 3.5);
    }

    // Jelly: "in" is the depth from the outline. Thin edges hold more colour;
    // light enters at the upper left and gathers inside the far side.
    let in = max(-slab - ink, 0.);
    let u = clamp((p - lo)/(hi - lo), vec2(0.), vec2(1.));
    let toward = clamp((u.x - .5)*half.x/half.y*.30 + (u.y - .42)*1.7, 0., 1.);
    let room = clamp(half.y/46., .35, 1.);
    var c = mix(vec3(1.), pink, .115 + .16*u.y);
    c = mix(c, mix(vec3(1.), pink, .78), exp(-in*.17/room)*(.42 + .30*toward));
    let pool = (in - 9.*room)/(6.5*room);
    c = mix(c, vec3(1., .93, .93), exp(-pool*pool)*toward*.72);
    // The long soft highlight follows the outline round the upper left corner
    // and thins out along the top; a bead closes it on each side.
    let run = 1. - smoothstep(20., min(300., half.x), p.x - lo.x - r);
    let fall = 1. - smoothstep(0., min(64., half.y*.9), p.y - lo.y - r);
    let g = abs(in - 7.*room) - mix(.7, 3., run*fall)*room;
    c = mix(c, vec3(1.), (1. - smoothstep(-1.2, 1.6, g))*sqrt(run)*fall*.92*step(slab, -ink));
    if (full) {
        c = mix(c, vec3(1.), aa(length(p - vec2(lo.x + 11.5, lo.y + 106.)) - 2.2)*.9);
        c = air(c, p - vec2(s.x - 62., s.y*.5 + 2.), 4.2, pink);
        c = air(c, p - vec2(s.x - 53., s.y*.5 - 12.), 2.4, pink);
        c = air(c, p - vec2(s.x - 57., s.y*.5 + 19.), 1.8, pink);
    }
    // Plum outline, a touch lighter where the lamp grazes it.
    let graze = clamp(.75 - u.x*.35 - u.y, 0., 1.);
    c = mix(c, mix(plum, pink, .10*graze), 1. - aa(d + ink));
    let inside = aa(d);
    let cast_off = mix(mix(vec3(1.), pink, .60), pink, .10 + .14*u.y);
    c = mix(cast_off, c, inside) + (hash(p) - .5)/510.;
    return vec4(c, max(inside, aa(block)));
}
