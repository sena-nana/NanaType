// A round window with a lattice set on its corner. The panes behind it go dark
// one by one, clockwise from the top. Static between steps.
fn aa(d: f32) -> f32 { return 1. - smoothstep(-.65, .65, d); }
fn effect(i: EffectInput) -> vec4<f32> {
    let k = i.size.y/134.; let p = (i.uv - .5)*i.size/k; let r = length(p);
    let gilt = i.border.rgb; let red = vec3(.462, .032, .028);
    let c = p/13.435; let g = vec2(c.x + c.y, c.y - c.x)*.5; let n = round(g);
    let mid = vec2(n.x - n.y, n.x + n.y)*13.435; let q = p - mid; let d = abs(q.x) + abs(q.y);
    let centre = step(abs(n.x) + abs(n.y), .5);
    let turn = fract(atan2(mid.x, -mid.y)/6.2831853 + 1.);
    let on = mix(step(1. - i.progress, turn + .0001), 1., centre)*step(.001, i.progress);
    let warm = mix(mix(vec3(1., .69, .25), vec3(.93, .38, .06), clamp(r/34., 0., 1.)), vec3(.68, .13, .02), clamp(r/28. - 1.2, 0., 1.));
    var o = vec3(.010, .004, .002);
    o = mix(o, mix(vec3(.033, .010, .005), warm, on), aa((d - 11.2)*.7071));
    o = mix(o, vec3(1., .87, .51), aa((d - 5.)*.7071)*on*.75);
    let ring = abs(r - 60.5) - 4.6;
    o = mix(o, red, aa(ring));
    o = mix(o, gilt, max(aa(abs(r - 56.) - .65), aa(abs(r - 65.) - .65)));
    return vec4(o, aa(r - 65.7));
}
