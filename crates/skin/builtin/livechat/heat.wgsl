// A player's curve of the liveliest moments. params0.x: 0 along the foot of
// the clock's card, its lower corners rounded with it; 1 a seek bar, the curve
// standing on the line. Static.
const BLUE = vec3(.0168, .418, .783);
fn hash(n: f32) -> f32 { return fract(sin(n*127.1 + 3.7)*43758.5453); }
fn bell(t: f32, at: f32, w: f32) -> f32 { let d = t - at; return exp(-d*d/w); }
fn heat(t: f32) -> f32 {
    let k = t*40.; let i = floor(k); let f = k - i;
    return .12 + .5*bell(t, .24, .006) + .85*bell(t, .62, .004) + .4*bell(t, .8, .008) + .12*mix(hash(i), hash(i + 1.), f*f*(3. - 2.*f));
}
fn effect(i: EffectInput) -> vec4<f32> {
    let p = i.uv*i.size; let s = i.size; let bar = i.params0.x > .5;
    let foot = s.y - select(0., 4., bar); let tall = foot*.92;
    let y = foot - p.y - heat(i.uv.x)*tall;
    // The slope thins a line measured straight up; put it back.
    let slope = (heat(i.uv.x + .004) - heat(i.uv.x - .004))*tall/(.008*s.x);
    let under = clamp(.5 - y, 0., 1.)*step(p.y, foot); let up = clamp((foot - p.y)/tall, 0., 1.);
    if (bar) {
        let on = step(i.uv.x, i.progress); let q = vec2(max(abs(p.x - s.x*.5) - s.x*.5 + 1.5, 0.), p.y - foot - 2.);
        let track = clamp(2. - length(q), 0., 1.);
        let a = max(under*(.12 + .40*up)*mix(.55, 1., on), 0.);
        return vec4(mix(BLUE, mix(vec3(.672, .791, .871), BLUE, on), track), max(a, track));
    }
    let line = (1. - smoothstep(.4, 1.4, abs(y)/sqrt(1. + slope*slope)))*.8;
    let c = vec2(max(abs(p.x - s.x*.5) - s.x*.5 + 13., 0.), max(p.y - s.y + 13., 0.));
    return vec4(BLUE, max(line, under*(.08 + .42*up))*clamp(13.5 - length(c), 0., 1.));
}
