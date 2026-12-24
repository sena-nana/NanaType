// The dialogue's soda label for a component: a mint rim with halftone dots,
// cut on the slant at the right, cream paper in it, and the yellow band along
// the cut. params0.x: how far the cut leans, logical pixels. Static.
fn lin(c: vec3<f32>) -> vec3<f32> { return pow(c/255., vec3(2.2)); }
fn aa(d: f32) -> f32 { return 1. - smoothstep(-.65, .65, d); }
fn label(p: vec2<f32>, s: vec2<f32>, lean: f32, r: f32) -> f32 {
    // Distance past the slanted side; it runs from the upper right corner in.
    let cut = (p.x - s.x + lean*p.y/s.y)*s.y/length(vec2(s.y, lean));
    let q = vec2(max(-p.x, cut), max(-p.y, p.y - s.y)) + r;
    return length(max(q, vec2(0.))) + min(max(q.x, q.y), 0.) - r;
}
fn effect(i: EffectInput) -> vec4<f32> {
    let p = i.uv*i.size; let s = i.size; let u = i.uv;
    let lean = min(i.params0.x, s.y*.22);
    let d = label(p - vec2(.5), s - vec2(1.), lean, 12.);
    let e = label(p - vec2(6.), s - vec2(12.), lean*(s.y - 12.)/s.y, 9.);
    var c = lin(vec3(124., 196., 174.));
    // Halftone in the rim.
    let g = fract(p/6. + vec2(0., floor(p.x/6.)*.5)) - .5;
    c = mix(c, lin(vec3(92., 172., 148.)), aa((length(g) - .22)*6.)*.55);
    c = mix(c, lin(vec3(93., 181., 155.)), 1. - smoothstep(0., 2.4, -d));
    var paper = mix(lin(vec3(255., 253., 240.)), lin(vec3(255., 238., 188.)), clamp((u.x + u.y)*.5, 0., 1.));
    let x = p.x - s.x + 6. + lean*p.y/s.y;
    paper = mix(paper, lin(vec3(255., 201., 60.)), aa(abs(x + 11. - (u.y - .5)*-6.) - 5.));
    paper = mix(paper, vec3(1.), aa(abs(e + .6) - 1.));
    c = mix(c, lin(vec3(70., 150., 125.)), (1. - smoothstep(0., 4., e))*.35);
    c = mix(c, paper, aa(e));
    return vec4(c, aa(d));
}
