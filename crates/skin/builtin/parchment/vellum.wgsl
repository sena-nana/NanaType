// A calfskin sheet, scorched where it was cut and blind-stamped with two
// fillets and a sprig in each corner. params0.x: 0 book plate, 1 portrait,
// 2 compact, 3 single line; .y draws the book plate that many times larger
// than it is shown, so a component carries the whole border in miniature. Static.
// Logical pixels throughout; linear, straight alpha out.
const SCORCH = vec3(.150, .060, .020);
const LAMP = vec2(-.515, -.857);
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
// Rounded box: x the signed distance, yz the way out.
fn plate(p: vec2<f32>, b: vec2<f32>, r: f32) -> vec3<f32> {
    let q = abs(p) - b + r; let m = max(q, vec2(0.)); let l = length(m);
    let side = select(vec2(0.,1.), vec2(1.,0.), q.x > q.y);
    let g = select(side, m/max(l, 1e-4), l > 0.);
    return vec3(l + min(max(q.x,q.y),0.) - r, g*sign(p));
}
// A groove pressed at offset x: its bed darkens, and the wall facing the
// lamp catches light. x the shade, y the light.
fn groove(x: f32, w: f32, facing: f32) -> vec2<f32> {
    let bed = 1. - smoothstep(w - .5, w + .7, abs(x));
    let lip = 1. - smoothstep(.2, 1.2, abs(x + w*sign(facing) + .7*sign(facing)));
    return vec2(bed, lip*abs(facing));
}
fn effect(i: EffectInput) -> vec4<f32> {
    let k = max(i.params0.y, 1.); let s = i.size*k; let p = i.uv*s; let kind = i.params0.x;
    let o = plate(p - s*.5, s*.5 - vec2(.5), 5.);
    // The hide: slow tone, then a grain that runs with the animal's back.
    let slow = noise(mat2x2(.0052, .0021, -.0034, .0105)*p);
    let run = mat2x2(.050, .058, -.018, .160);
    let grain = noise(run*p);
    let nap = noise(mat2x2(.61, .37, -.29, .74)*p);
    let slope = .9*(grain.yz*run) + .09*nap.yz;
    // Veins show faintly where the skin was scraped thin.
    let vein = 1. - smoothstep(.0, .045, abs(noise(mat2x2(.019, .009, -.011, .024)*p + 5.).x - .5));
    var tone = 1.035 + .060*(slow.x - .5) + .040*(grain.x - .5) + .030*(nap.x - .5) + .16*dot(slope, LAMP);
    tone -= .020*vein*smoothstep(.45, .75, slow.x);
    // Hair follicles sit in loose rows, thinning out toward the reading area.
    let g = mat2x2(.196, .052, -.066, .247)*p; let id = floor(g);
    let at = (fract(g) - vec2(.5) - .34*(vec2(hash(id + 3.1), hash(id + 17.7)) - .5))*vec2(4.9, 3.9);
    let near = 1. - smoothstep(10., 62., -o.x);
    let pore = (1. - smoothstep(.25, .95, length(at)))*step(.42, hash(id + 41.))*(.35 + .65*near);
    tone -= .085*pore;
    var c = i.base.rgb*mix(vec3(1.10, 1.135, 1.20), vec3(.985, .945, .86), clamp(.20 + .62*slow.x + .26*i.uv.y, 0., 1.))*tone;
    // Handling and heat: a wide tan margin, then a ragged scorch at the cut.
    let ragged = noise(p*.062).x*.6 + noise(p*.21 + 9.).x*.4;
    let reach = select(15., 8., kind > 1.5)*(.45 + 1.15*ragged);
    c *= mix(vec3(1.), vec3(.80, .665, .47), .80*exp(o.x/reach));
    c = mix(c, SCORCH, .74*(1. - smoothstep(.2, 1.2 + 3.6*ragged*ragged*2., -o.x)));
    // Two fillets. Wear breaks the pressure along their length.
    let press = .62 + .38*grain.x;
    let facing = dot(o.yz, LAMP);
    let book = kind < .5;
    var cut = groove(o.x + select(2.6, 9., book), .75, facing);
    if (kind < 2.5) { cut = max(cut, groove(o.x + select(6.4, 13., book), .35, facing)*vec2(.75, .8)); }
    // One sprig, mirrored into the four corners.
    let q = min(p, s - p); let flip = select(vec2(-1.), vec2(1.), p < s*.5);
    var wide = min(136., s.y); var origin = vec2(14.5, 13.);
    if (!book) { wide = min(104., s.x*.40); origin = vec2(5., 3.); }
    if (kind > 2.5) { wide = min(min(16., s.y*.3)*2.571, s.x*.28); origin = vec2(3., 2.); }
    let box = vec2(wide, wide*.3889); let uv = (q - origin)/box;
    if (all(uv > vec2(0.)) && all(uv < vec2(1.))) {
        let e = vec2(.42)/box;
        let a = sample0(uv - e).a; let b = sample0(uv + e).a;
        let u = sample0(uv + vec2(e.x, -e.y)).a; let d = sample0(uv + vec2(-e.x, e.y)).a;
        let ink = (a + b + u + d)*.25;
        let rise = vec2(b + u - a - d, b + d - a - u)*flip;
        cut = max(cut, vec2(ink*1.5, 0.));
        cut.y = max(cut.y, clamp(dot(rise, LAMP)*.62, 0., 1.)*(1. - ink*.7));
        cut.x = clamp(cut.x + .42*max(-dot(rise, LAMP), 0.), 0., 1.);
    }
    c = mix(c, c*vec3(.50, .36, .22), cut.x*press*.86);
    c = mix(c, min(i.base.rgb*vec3(1.16, 1.26, 1.52), vec3(1.)), cut.y*.62);
    return vec4(c + (hash(p) - .5)/510., aa(o.x));
}
