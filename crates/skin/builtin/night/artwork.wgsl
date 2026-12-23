// Night: a neon sign. One bent glass tube stands off a frosted black shell on
// metal saddles; the shell shows only what the tube throws on it. Static: the
// current that runs along the top edge on a new line is arc.wgsl.
// Logical pixels throughout; linear, straight alpha out.
fn aa(d: f32) -> f32 { return 1. - smoothstep(-.65, .65, d); }
fn hash(p: vec2<f32>) -> f32 {
    var q = fract(p * vec2(.1031, .1030));
    q += dot(q, q.yx + 33.33);
    return fract((q.x + q.y) * q.x);
}
fn noise(p: vec2<f32>) -> f32 {
    let i = floor(p); let f = p - i; let u = f*f*(3. - 2.*f);
    return mix(mix(hash(i), hash(i + vec2(1.,0.)), u.x),
        mix(hash(i + vec2(0.,1.)), hash(i + vec2(1.,1.)), u.x), u.y);
}
// Rounded box: x the signed distance, yz the way out.
fn plate(p: vec2<f32>, b: vec2<f32>, r: f32) -> vec3<f32> {
    let q = abs(p) - b + r; let m = max(q, vec2(0.)); let l = length(m);
    let side = select(vec2(0.,1.), vec2(1.,0.), q.x > q.y);
    let g = select(side, m/max(l, 1e-4), l > 0.);
    return vec3(l + min(max(q.x, q.y), 0.) - r, g*select(vec2(-1.), vec2(1.), p > vec2(0.)));
}
// Distance to the nearest saddle: x along the tube, y across it.
fn saddle(p: vec2<f32>, lo: vec2<f32>, hi: vec2<f32>) -> vec2<f32> {
    let w = hi.x - lo.x; let my = (lo.y + hi.y)*.5;
    let top = min(abs(p.x - lo.x - w*.33), abs(p.x - lo.x - w*.74));
    let low = min(abs(p.x - lo.x - w*.22), abs(p.x - lo.x - w*.63));
    let row = select(vec2(top, abs(p.y - lo.y)), vec2(low, abs(p.y - hi.y)), p.y > my);
    let col = vec2(abs(p.y - my), min(abs(p.x - lo.x), abs(p.x - hi.x)));
    return select(row, col, col.y < row.y);
}
fn effect(i: EffectInput) -> vec4<f32> {
    let p = i.uv*i.size; let s = i.size;
    // params0.x: 1 portrait, 2 compact, 3 single line; params0.y: the smallest
    // window, where the tube hugs the edge to leave room for the text.
    let small = i.params0.x > .5;
    let tight = i.params0.x > 2.5 || i.params0.y > .5;
    let br = min(select(22., 14., small), min(s.x, s.y)*.5 - 1.);
    let shell = plate(p - s*.5, s*.5 - vec2(.5), br);
    let inset = select(select(vec4<f32>(16., 12., 12., 12.), vec4<f32>(12., 8., 8., 8.), small), vec4<f32>(5.5), tight);
    let lo = inset.wx; let hi = s - inset.yz;
    let tr = min(select(16., 9., small), min(hi.x - lo.x, hi.y - lo.y)*.5);
    let ring = plate(p - (lo + hi)*.5, (hi - lo)*.5, tr);
    let r = select(3.3, 2.1, small);
    let d = abs(ring.x);

    // Powder-coated shell: a cool sheen from the upper left and a fine tooth.
    let tooth = hash(floor(p*1.4)) - .5;
    let cloud = noise(p*vec2(.011, .019)) - .5;
    let fall = clamp(1. - length((i.uv - vec2(.16, -.1))*vec2(.8, .9)), 0., 1.);
    var c = i.base.rgb*(.62 + .55*fall + .22*cloud + .16*tooth);
    // A line source a few pixels off the surface: its light falls as h2/(d2+h2)
    // and is broken up by the coating.
    let h = select(8., 4.5, small);
    let pool = h*h/(d*d + h*h);
    let wide = 1./(1. + d*d*.0011);
    let glow = i.accent.rgb*(.17*pool + .011*wide*wide*(1. + cloud))*(1. + .22*tooth);
    c += glow;
    // The sheen of the tube mirrored in the shell, just below the glass.
    let echo = abs(plate(p - (lo + hi)*.5 - vec2(0., r*2.2), (hi - lo)*.5, tr).x);
    c += i.accent.rgb*.11*exp(-echo*echo/(r*r*.9));
    // Rolled edge: lit above, dark below.
    let up = dot(shell.yz, vec2(-.51, -.86));
    c += (vec3(.16, .11, .22) + i.accent.rgb*.05)*(.35 + .65*up)*(1. - smoothstep(.2, 1.5, abs(shell.x + 1.1)))*step(-.35, up);
    c *= 1. - .55*(1. - smoothstep(.2, 1.4, abs(shell.x + .3)))*(1. - clamp(up, 0., 1.));

    // Saddles: a wrapped strip over the tube, shading the shell around it.
    let k = saddle(p, lo, hi);
    let half = vec2(2.4, r + 2.6);
    let off = max(k - half, vec2(0.));
    let clips = select(1., 0., small);
    c *= 1. - .55*clips*exp(-dot(off, off)*.09);

    // The gas: white-hot axis, saturated toward the wall, then the wall itself.
    let t = d/r;
    let axis = exp(-t*t*7.5);
    var gas = i.accent.rgb*mix(1., .40, smoothstep(.35, 1., t));
    gas = mix(gas, vec3(1., .80, .92), axis*.92);
    // Glass catches the light on its upper left, whichever way the tube runs.
    let lean = ring.x/r - .66*dot(ring.yz, vec2(-.51, -.86));
    gas = mix(gas, vec3(1., .93, .98), .55*exp(-lean*lean*34.));
    c = mix(c, vec3(.05, .002, .025), (1. - smoothstep(.2, 1.2, abs(d - r)))*.55);
    c = mix(c, gas, aa(d - r + .3));

    let body = max(k.x - half.x, k.y - half.y);
    let across = clamp(ring.x/half.y, -1., 1.);
    let lit = max(dot(ring.yz, vec2(-.51, -.86))*across*.8 + .6*sqrt(1. - across*across), 0.);
    var metal = mix(vec3(.030, .024, .042), vec3(.44, .40, .50), lit) + vec3(.55)*lit*lit*lit*lit*lit*lit;
    // The glass beside the strip lights its cut edges.
    metal += i.accent.rgb*.55*smoothstep(1.2, 2.4, k.x)*(1. - across*across);
    c = mix(c, metal, aa(body)*clips);
    return vec4(max(c + (hash(p) - .5)/510., vec3(0.)), aa(shell.x));
}
