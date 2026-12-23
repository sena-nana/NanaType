// Cotton writing paper: soft pulp, mould wires, a heart in the watermark, a
// fold where it went into its envelope, ruled lines on the text pitch and a
// poured wax seal. params: x 1 = seal (left off narrow sheets), y 1 = a letter,
// with the ruling, fold and watermark. Static; logical pixels of the shape.
const LAMP = vec3(-.42, -.70, .578);
fn aa(d: f32) -> f32 { return 1. - smoothstep(-.65, .65, d); }
fn hash(p: vec2<f32>) -> f32 {
    var q = fract(p * vec2(.1031, .1030));
    q += dot(q, q.yx + 33.33);
    return fract((q.x + q.y) * q.x);
}
// Value noise: x the value, yz its gradient.
fn noise(p: vec2<f32>) -> vec3<f32> {
    let i = floor(p); let f = p - i;
    let u = f*f*(3. - 2.*f); let du = 6.*f*(1. - f);
    let a = hash(i); let b = hash(i + vec2(1.,0.));
    let c = hash(i + vec2(0.,1.)); let k = a - b - c + hash(i + vec2(1.,1.));
    return vec3(a + (b-a)*u.x + (c-a)*u.y + k*u.x*u.y, du*(vec2(b-a, c-a) + k*u.yx));
}
// Heart of unit size around its middle, y down: x the distance, yz outward.
fn heart(v: vec2<f32>) -> vec3<f32> {
    let p = vec2(abs(v.x), .62 - v.y); let m = vec2(select(-1., 1., v.x > 0.), -1.);
    if (p.x + p.y > 1.) {
        let d = p - vec2(.25, .75); let l = length(d);
        return vec3(l - .35355, d*m/max(l, 1e-4));
    }
    let a = p - vec2(0., 1.); let b = p - vec2(.5*max(p.x + p.y, 0.));
    let e = select(b, a, dot(a, a) < dot(b, b)); let l = length(e); let s = sign(p.x - p.y);
    return vec3(l*s, e*s*m/max(l, 1e-4));
}
// Straight alpha: the seal and the shadow it drops on the paper.
fn seal(p: vec2<f32>) -> vec4<f32> {
    let r = length(p); if (r > 46.) { return vec4(0.); }
    let out = p/max(r, .01); let ang = atan2(p.y, p.x);
    // Poured, not cut: broad lobes where the wax ran.
    let lobe = 32. + 2.1*sin(ang*3. + .6) + 1.5*sin(ang*5. + 2.4) + .8*sin(ang*8. + 1.1);
    let flow = noise(p*.13 + 4.);
    // The collar swells between the die's edge and the wax's own.
    let t = clamp((r - 22.)/(lobe - 22.), 0., 1.);
    var slope = out*(t*2. - .82)*1.65*smoothstep(0., .10, t) + flow.yz*.16;
    // The die leaves a wall, a dished floor and a beaded ring.
    let wall = (1. - smoothstep(.2, 2.4, abs(r - 21.4)));
    slope -= out*wall*1.5;
    let bead = r - 17.6; slope += out*clamp(bead, -1.4, 1.4)*.62*(1. - smoothstep(1., 1.8, abs(bead)));
    // A heart stands up from the floor.
    let h = heart(p/13.5); let hd = h.x*13.5;
    slope += h.yz*1.35*(1. - smoothstep(.3, 1.7, abs(hd + .9)));
    let n = normalize(vec3(slope, 1.));
    let lit = max(dot(n, LAMP), 0.); let nh = max(dot(n, vec3(-.236, -.394, .888)), 0.);
    let n2 = nh*nh; let n4 = n2*n2; let n8 = n4*n4; let n32 = n8*n8*n8*n8;
    // Thin wax glows redder; the floor sits in shade.
    let deep = mix(1., .74, aa(r - 21.))*mix(1., 1.22, aa(hd));
    var c = mix(vec3(.052, .0035, .012), vec3(.420, .036, .075), lit*lit*1.25)*deep;
    c += vec3(.16, .010, .016)*smoothstep(.62, 1., t) + vec3(.90, .56, .54)*(n32*.50 + n8*.045);
    c *= 1. - .30*(1. - smoothstep(0., 1.6, lobe - r));
    let body = aa(r - lobe);
    let shade = .46*(1. - smoothstep(-5., 7., length(p - vec2(1.6, 3.)) - lobe));
    let a = body + (1. - body)*shade;
    return vec4((c*body + vec3(.055, .012, .018)*(1. - body)*shade)/max(a, 1e-4), a);
}
fn material(i: MaterialInput) -> vec4<f32> {
    let p = i.position; let s = i.size; let want = material_param(0u);
    // Pulp: slow clouds and short cotton lint, lit across the tooth.
    let m = mat2x2(.31, .52, -.47, .20);
    let cloud = noise(p*vec2(.013, .019)); let lint = noise(m*p);
    let tooth = dot(lint.yz*m, LAMP.xy);
    let laid = cos(p.y*2.0944);
    let wire = 1. - smoothstep(.2, 2.2, abs(fract((p.x - 24.)/46.) - .5)*46.);
    var tone = 1. - .030*(1. - cloud.x) - .012*lint.x + .020*tooth + .0055*laid - .0125*wire;
    // Thinner pulp reads as a pale heart inside a darker line.
    if (want.y > .5 && s.y > 150.) {
        let k = clamp(min(s.x, s.y)*.27, 34., 78.);
        let d = heart((p - vec2(select(s.x*.5, s.x - 214., s.x > 520.), s.y*.5))/k).x*k;
        tone += .012*aa(d) - .044*(1. - smoothstep(.4, 2., abs(d))) - .028*(1. - smoothstep(.3, 1.6, abs(d + 5.)));
    }
    var c = i.color.rgb*mix(vec3(1., .965, .905), vec3(1.), clamp(tone*8. - 6.9, 0., 1.))*tone;
    if (want.y > .5) {
        // Rules sit under each 51.2px line of the body; css keeps a quote to
        // exactly one line, so the body lands on them either way.
        let k = clamp(round((p.y - 92.)/51.2), 0., floor((s.y - 106.)/51.2)); let ry = 92. + k*51.2;
        let run = smoothstep(22., 25., p.x)*(1. - smoothstep(s.x - 25., s.x - 22., p.x));
        let rule = (1. - smoothstep(.25, 1.05, abs(p.y - ry)))*run*step(92., s.y - 12.);
        c = mix(c, vec3(.66, .43, .43), rule*(.62 + .30*noise(vec2(p.x*.09, k*7.)).x));
        // Folded in under a ruled line, clear of the writing.
        let fy = 92. + 51.2*floor((s.y*.62 - 92.)/51.2 + .5) + 4.5;
        let f = p.y - fy - .5*sin(p.x*.013);
        let fold = step(170., s.y)*step(190., s.x);
        c *= 1. - fold*(.050*exp(-max(f, 0.)*.30)*smoothstep(-.6, .6, f) - .018*exp(min(f, 0.)*.22)*smoothstep(.6, -.6, f));
        c = mix(c, vec3(1.), fold*.30*(1. - smoothstep(.1, .8, abs(f)))*step(.42, lint.x));
    }
    if (want.x > .5 && s.x > 520. && s.y > 150.) {
        let w = seal(p - vec2(s.x - 70., s.y - 52.)); c = mix(c, w.rgb, w.a);
    }
    // Deckle: the sheet's rim is a touch warmer.
    let e = min(min(p.x, s.x - p.x), min(p.y, s.y - p.y));
    c *= mix(vec3(1.), vec3(.955, .905, .86), exp(-e*.22)*.75);
    return vec4(c, 1.);
}
