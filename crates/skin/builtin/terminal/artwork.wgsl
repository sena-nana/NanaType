// Terminal: an amber P3 tube seen up close. The glass is slightly domed, the
// phosphor sits behind a shadow mask, and lit cells bleed into their
// neighbours. Static: the busy cell in the status bar is busy.wgsl.
// Every raster period is a whole number of pixels, so 1x shows no moire.
fn aa(d: f32) -> f32 { return 1. - smoothstep(-.65, .65, d); }
fn hash(p: vec2<f32>) -> f32 {
    var q = fract(p * vec2(.1031, .1030));
    q += dot(q, q.yx + 33.33);
    return fract((q.x + q.y) * q.x);
}
fn rect(p: vec2<f32>, b: vec2<f32>, r: f32) -> f32 {
    let q = abs(p) - b + r; return length(max(q, vec2(0.))) + min(max(q.x, q.y), 0.) - r;
}
// One lit cell: a crisp shape and the halo it scatters through the glass.
fn cell(d: f32, k: f32) -> f32 { let h = max(d, 0.); return k*(aa(d) + .12*exp(-h*h*.055)*step(.65, d)); }
fn effect(i: EffectInput) -> vec4<f32> {
    let p = i.uv*i.size; let s = i.size;
    // params0.x: 1 portrait (bar at the bottom), 2 compact (no bar).
    let portrait = i.params0.x > .5 && i.params0.x < 1.5;
    let compact = i.params0.x > 1.5;
    let edge = rect(p - s*.5, s*.5 - vec2(.5), select(6., 5., compact));
    let amber = i.accent.rgb;

    // Resting phosphor: brightest where the dome faces the viewer.
    let q = (i.uv - vec2(.46, .44))*2.;
    let dome = clamp(1. - dot(q*q, vec2(.42, .50)) - .30*q.x*q.x*q.y*q.y, 0., 1.);
    var c = (amber*.0105 + vec3(.0006, .0010, .0016))*(.22 + .95*dome*dome);
    // Scan pitch 4px, mask pitch 3px and shifted by half on every other line.
    let scan = cos(p.y*1.5708 - .7854);
    let mask = cos(p.x*2.0944 + 3.1416*floor(fract(p.y*.125)*2.));
    c *= 1. + .13*scan + .085*mask + .10*(hash(floor(p)) - .5);

    // The status bar is a row of cells left half lit.
    if (!compact) {
        let y = select(p.y, s.y - p.y, portrait);
        c += amber*(.0095*aa(y - 24.)*(1. + .16*scan + .10*mask));
        c += amber*(.085*(1. - smoothstep(.3, 1.1, abs(y - 24.))) + .012*exp(-abs(y - 24.)*.28));
        let v = vec2(p.x, y - 12.);
        c = mix(c, amber, clamp(cell(rect(v - vec2(16., 0.), vec2(4.), 0.), 1.), 0., 1.));
        c = mix(c, amber, cell(abs(rect(v - vec2(29., 0.), vec2(3.25), 0.)) - .75, .55));
        c = mix(c, amber, .20*aa(rect(v - vec2(42., 0.), vec2(4.), 0.)));
    }

    // The glass: shade where it curves into the frame, a lit lip, and the pale
    // reflection of a window sliding off the upper left.
    c *= 1. - .72*smoothstep(-13., -1., edge);
    let lens = length((p - vec2(s.x*.10, -s.y*.62))/vec2(s.x*.62, s.y*1.30));
    let sheen = (1. - smoothstep(.93, 1.03, lens))*clamp(1. - i.uv.y*1.5, 0., 1.);
    c += vec3(.0052, .0046, .0040)*sheen;
    c += amber*(.13 + .10*smoothstep(.2, 1., 1. - i.uv.y))*(1. - smoothstep(.35, 1.2, abs(edge + 1.1)));
    c += amber*.010*exp(-(edge + 5.)*(edge + 5.)*.16);
    return vec4(max(c + (hash(p) - .5)/510., vec3(0.)), aa(edge));
}
