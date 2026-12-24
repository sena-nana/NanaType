// Cotton writing paper with a torn edge: soft pulp, mould wires and a line of
// bare fibre where it was pulled apart. params0.y: 1 = a letter, with ruled
// lines on the text pitch, a fold and a second sheet showing behind it;
// params0.z: px of the bottom right corner turned over. The wax seal lies on
// top (seal.wgsl). Static; logical pixels of the shape.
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
// Distance in from the tear along the nearest side. t is the way along each
// side, k tells the sheets apart: a slow pull and short snagged fibres.
fn pull(t: f32, k: f32) -> f32 { return 1.9*noise(vec2(t*.052, k)).x + 1.5*noise(vec2(t*.31, k + 5.)).x; }
fn torn(p: vec2<f32>, s: vec2<f32>, k: f32) -> f32 {
    let far = step(s*.5, p); let e = min(p, s - p);
    return min(e.x - pull(p.y, k + 3.*far.x), e.y - pull(p.x, k + 9. + 3.*far.y));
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
    // The front sheet lies a little inside; the one behind it sits askew.
    let two = want.y > .5 && s.y > 100.;
    let gap = select(.2, 4.6, two);
    let e = torn(p - gap, s - 2.*gap, 1.);
    var front = smoothstep(-.6, .6, e);
    // Bare fibre along the tear, paler than the face, then a fine brown rim.
    c = mix(c, vec3(1., .985, .95), .75*(1. - smoothstep(.8, 2.6, e)));
    c = mix(c, vec3(.57, .36, .21), .55*(1. - smoothstep(.2, 1.1, e)));
    let ear = want.z;
    if (ear > .5) {
        // Turned over: the corner is gone and its back lies on the sheet.
        let r = s - p; let cut = (r.x + r.y - ear)*.7071;
        front *= smoothstep(-.6, .6, cut);
        let back = smoothstep(-.6, .6, min(min(r.x, r.y) - 1.2, .0) + 1.)*step(r.x, ear)*step(r.y, ear);
        let shade = exp(-max(cut, 0.)*.10)*step(r.x, ear + 6.)*step(r.y, ear + 6.);
        c *= 1. - .10*shade;
        let flap = back*smoothstep(-.6, .6, cut);
        c = mix(c, mix(vec3(.90, .77, .59), vec3(.80, .63, .43), clamp(cut/ear*1.5, 0., 1.)), flap);
        let rim = min(abs(cut), min(abs(r.x - ear), abs(r.y - ear)));
        c = mix(c, vec3(.48, .28, .15), .45*flap*(1. - smoothstep(.2, 1.1, rim)));
    }
    if (!two) { return vec4(c, front); }
    let lean = vec2(p.x + (p.y - s.y*.5)*.006, p.y + (p.x - s.x*.5)*.0075);
    let under = smoothstep(-.6, .6, torn(lean - 1.6, s - 3.2, 23.));
    let dim = 1. - .22*exp(min(e, 0.)*.5);
    var b = vec3(.875, .745, .565)*dim*(.97 + .03*lint.x);
    return vec4(mix(b, c, front), max(front, under));
}
