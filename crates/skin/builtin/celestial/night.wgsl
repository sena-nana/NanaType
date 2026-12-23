// The message log's sky: slow clouds of blue, and the limb of a star dial
// rising out of the upper right corner, faint enough to read over. Static.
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
// Straight alpha over what is already in "b".
fn over(b: vec4<f32>, c: vec3<f32>, a: f32) -> vec4<f32> {
    let o = a + b.a*(1. - a);
    return vec4((c*a + b.rgb*b.a*(1. - a))/max(o, .0001), o);
}
fn line(d: f32, w: f32) -> f32 { return 1. - smoothstep(w - .5, w + .6, abs(d)); }
fn effect(i: EffectInput) -> vec4<f32> {
    let p = i.uv*i.size; let s = i.size; let q = min(p, s - p); let gold = i.accent.rgb;
    let v = p - vec2(s.x - 26., 24.); let r = length(v);
    // Blue gathers round the dial and along a band that drifts down the left.
    let cloud = noise(p*vec2(.005, .007) + 3.)*.7 + noise(p.yx*vec2(.015, .012) + 9.)*.3;
    var o = vec4(vec3(.009, .013, .062), .50);
    o = over(o, vec3(.060, .085, .340), .20*cloud);
    o = over(o, vec3(.10, .10, .40), .26*max(0., 1. - r/(s.x*.8)));
    o = over(o, vec3(.002, .002, .008), .55*smoothstep(.35, 1., i.uv.y));
    // Dial: hairlines and a graduated limb, fading before the first message.
    let near = 1. - smoothstep(70., 175., r);
    let m = atan2(v.y, v.x)*28.6478898; let n = round(m); let big = abs(fract(n*.2 + .5) - .5) < .01;
    let tick = line((m - n)*.0349066*r, select(.0, .25, big))*step(select(148., 142., big), r)*step(r, 154.);
    let arcs = max(max(line(r - 154., .3), line(r - 136., .05)*.6), max(line(r - 92., .3)*.8, line(length(v - vec2(-26., 20.)) - 66., .05)*.7));
    o = over(o, gold, max(arcs, tick*.8)*(.12 + .36*near)*(1. - smoothstep(56., 92., p.y)));
    // Stars keep to the heading, above the names and the hours.
    let cell = floor(p/26.); let h = hash(cell + 3.);
    let l = length(p - (cell + .15 + .7*vec2(h, fract(h*17.)))*26.);
    let star = (1. - smoothstep(.3, 1.5, l - .6*fract(h*31.)))*step(.42, h);
    o = over(o, vec3(.86, .80, .82), star*.6*smoothstep(130., 190., p.x)*(1. - smoothstep(52., 72., p.y)));
    // Shade gathers inside the brass edge.
    return over(o, vec3(.002, .002, .007), .5*(1. - smoothstep(2., 18., min(q.x, q.y))));
}
