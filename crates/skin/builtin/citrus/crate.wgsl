// The message log's lining: cream wrapper with a faint diagonal stripe, and
// the light of a slice thrown into the lower right corner. Static.
fn effect(i: EffectInput) -> vec4<f32> {
    let p = i.uv*i.size; let s = i.size; let q = min(p, s - p);
    let twill = abs(fract((p.x + p.y)/44.) - .5)*44.*.707;
    let band = 1. - smoothstep(7., 8.2, twill);
    // The slice stands half outside the panel: rind, pith and segments.
    let v = p - s + vec2(34., 60.); let rad = min(s.x*.62, 250.); let l = length(v)/rad;
    let seg = .5 - abs(fract(atan2(v.y, v.x)*1.9098593 + .5) - .5);
    let flesh = smoothstep(.03, .10, seg*l)*smoothstep(.08, .16, l)*(1. - smoothstep(.80, .84, l));
    let rind = smoothstep(.88, .93, l)*(1. - smoothstep(.97, 1.03, l));
    let glow = max(0., 1. - l*.62);
    let a = band*.075 + (flesh*.20 + rind*.17)*(1. - .35*l) + glow*glow*.16;
    let shade = .10*(1. - smoothstep(0., 14., min(q.x, q.y)));
    let warm = mix(vec3(.93, .64, .20), vec3(1., .46, .03), clamp((flesh + rind + glow)*.8, 0., 1.));
    let o = shade + a*(1. - shade);
    return vec4(mix(warm, vec3(.42, .24, .05), shade/max(o, 1e-4)), o);
}
