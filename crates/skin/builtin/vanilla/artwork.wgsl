// Vanilla: a page of laid paper sewn into a linen spine. Everything on the
// reading area stays within about two percent of the paper tone. Static.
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
fn rect(p: vec2<f32>, b: vec2<f32>, r: f32) -> f32 {
    let q = abs(p) - b + r; return length(max(q, vec2(0.))) + min(max(q.x, q.y), 0.) - r;
}
fn effect(i: EffectInput) -> vec4<f32> {
    let p = i.uv*i.size; let s = i.size;
    // params0.x: 1 page, 2 compact; compact and minimal plates use a 4px spine.
    let spine = select(6., 4., i.params0.x > 1.5);
    let edge = rect(p - s*.5, s*.5 - vec2(.5), 2.);
    // Pulp clouds, long fibres, then the wire marks of a paper mould.
    let cloud = noise(p*vec2(.013, .021)) - .5;
    let fibre = noise(mat2x2(.06, .31, -.02, .93)*p) - .5;
    let laid = cos(p.y*1.5708);
    let chain = 1. - smoothstep(.3, 1.6, abs(fract((p.x - spine)/58.) - .5)*58.);
    let tone = 1. - .012*i.uv.y + .022*cloud + .018*fibre + .006*laid - .014*chain;
    var c = mix(vec3(1., .982, .938), vec3(.965, .939, .879), i.uv.y)*tone;
    // The page dips into the binding: a cool gutter, then a warm lift.
    let x = p.x - spine;
    c *= 1. - vec3(.24, .25, .22)*exp(-max(x, 0.)*.23);
    c += vec3(.012, .010, .006)*exp(-(x - 17.)*(x - 17.)*.012);
    // Cut edge: lit along the top, shaded along the right and bottom.
    let rim = 1. - smoothstep(.1, 1.3, abs(edge + .8));
    let lower = smoothstep(-.4, .6, (p.x - s.x)/14. + 1.) + smoothstep(-.4, .6, (p.y - s.y)/14. + 1.);
    c = mix(c, vec3(.32, .26, .19), rim*mix(.10, .30, clamp(lower, 0., 1.)));
    // Book cloth: threads crossing over a rounded board.
    let turn = clamp(p.x/spine, 0., 1.);
    let weave = cos(p.x*2.0944)*cos(p.y*2.0944);
    let slub = noise(p*vec2(.5, .11)) - .5;
    let cloth = i.border.rgb*(.72 + 1.5*sin(turn*3.1416)*(1.15 - turn))*(1. + .22*weave + .35*slub);
    c = mix(c, cloth, aa(p.x - spine));
    return vec4(c + (hash(p) - .5)/510., aa(edge));
}
