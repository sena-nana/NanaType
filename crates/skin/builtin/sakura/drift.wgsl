// Three petals leaving the branch and falling past the sheet's right edge: the
// only moving part of the skin. They stay right of the reading area.
// Every vec3 holds the three petals side by side.
fn effect(i: EffectInput) -> vec4<f32> {
    let p = i.uv*i.size; let s = i.size;
    let t = i.phase*6.2831853; let s1 = sin(t); let c1 = cos(t);
    let s2 = 2.*s1*c1; let c2 = c1*c1 - s1*s1;
    // Each falls once a loop, a third apart, on its own swaying path.
    let f = fract(i.phase + vec3(.06, .40, .73));
    let y = p.y - f*(s.y + 24.) + 12.;
    let x = p.x - s.x + vec3(27., 20., 38.) + vec3(13., -10., -14.)*vec3(s2, c2, c2) + vec3(7., 6., -6.)*vec3(c1, s1, s2);
    // It turns as it tumbles; "open" is how much of its face shows.
    let rx = vec3(.86, .55, -.35) + vec3(.10, -.20, .20)*vec3(c2, s2, c2);
    let ry = vec3(.50, -.82, .90) + vec3(.20, 0., 0.)*s2;
    let open = .78 + vec3(.20, -.22, .20)*vec3(c2, s2, s2);
    let k = vec3(1., .8, .92);
    let u = (x*rx + y*ry)/(k*open); let v = (y*rx - x*ry)/k;
    let w = u/(4.4 - v*.1); let h = v/6.8;
    let n = v - 7.4;
    let body = (sqrt(w*w + h*h) - 1.)*4.6*open;
    let notch = (1. - sqrt(u*u*.25 + n*n*.137))*2.;
    let cover = 1. - smoothstep(vec3(-.6), vec3(.7), max(body, notch)*k);
    let m = cover*smoothstep(vec3(0.), vec3(.12), f)*(1. - smoothstep(vec3(.86), vec3(.98), f));
    // Deep pink at the stem, nearly white at the notch.
    let along = clamp(dot(h*.5 + .5, m)/max(m.x + m.y + m.z, 1e-4), 0., 1.);
    let pink = mix(i.accent.rgb*1.3, vec3(1., .82, .88), .40 + .45*along);
    return vec4(pink, max(max(m.x, m.y), m.z)*.96);
}
