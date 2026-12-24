// A widget is a slice of the tank: its upper edge is the water's own surface,
// clear air above it, light fading with depth below. Static; logical pixels.
fn material(i: MaterialInput) -> vec4<f32> {
    let p = i.position; let s = i.size; let v = clamp(p.y/s.y, 0., 1.);
    var c = mix(vec3(.0109, .1221, .1559), vec3(.0044, .0529, .0742), smoothstep(0., .5, v));
    c = mix(c, vec3(.0033, .0395, .0578), smoothstep(.45, 1., v));
    // Two swells that never line up; the second is the back wall's waterline.
    let y = 8. + 1.5*sin(p.x*.058) + .9*sin(p.x*.121 + 1.7);
    let back = 11.4 + 1.2*sin(p.x*.071 + 2.4) + .7*sin(p.x*.153);
    let d = p.y - y;
    let near = exp(-max(d, 0.)*.22);
    c += vec3(.02, .13, .14)*near;
    c = mix(c, vec3(.15, .62, .60), .60*(1. - smoothstep(.2, 1.1, abs(p.y - back))));
    c = mix(c, vec3(.56, .93, .88), .92*(1. - smoothstep(.5, 1.5, abs(d - .6))));
    return vec4(c, smoothstep(-.6, .6, d));
}
