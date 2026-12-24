// The goal as a strip of leaded panes on the slant: red glass is lit as far as
// the goal has come, every fourth one violet.
fn lin(c: vec3<f32>) -> vec3<f32> { return pow(c/255., vec3(2.2)); }
fn aa(d: f32) -> f32 { return 1. - smoothstep(-.6, .6, d); }
// How far the came "n" leans at this height; its ends stand upright.
fn came(n: f32, count: f32, y: f32) -> f32 {
    let lean = select(-4., 5., fract(n*.5) > .25);
    return lean*(1. - 2.*y)*step(.5, n)*step(n, count - .5);
}
fn effect(i: EffectInput) -> vec4<f32> {
    let p = i.uv*i.size; let h = i.size.y; let y = i.uv.y;
    let count = max(round(i.size.x/(h*2.)), 1.); let q = i.size.x/count;
    var n = clamp(floor(p.x/q), 0., count - 1.);
    n -= step(p.x, n*q + came(n, count, y)); n += step((n + 1.)*q + came(n + 1., count, y), p.x);
    n = clamp(n, 0., count - 1.);
    let l = n*q + came(n, count, y); let r = (n + 1.)*q + came(n + 1., count, y);
    let t = clamp(((p.x - l)/q + 1. - y)*.5, 0., 1.);
    let violet = step(1.5, n - 4.*floor(n/4.))*step(n - 4.*floor(n/4.), 2.5);
    let dark = mix(lin(vec3(29., 12., 21.)), lin(vec3(52., 26., 40.)), t);
    let lit = mix(mix(lin(vec3(122., 15., 48.)), lin(vec3(234., 80., 120.)), t),
        mix(lin(vec3(43., 29., 99.)), lin(vec3(143., 122., 208.)), t), violet);
    let on = aa(p.x - i.progress*i.size.x);
    var c = mix(dark, lit, on);
    // A slanted reflection on the left of each pane.
    c = mix(c, vec3(1.), aa(p.x - l - q*(.55 - .25*y))*.13*on);
    let edge = min(min(p.x - l, r - p.x), min(p.y - 1., h - 1. - p.y));
    c = mix(c, vec3(.0012, .0006, .002), 1. - smoothstep(.5, 1.5, edge));
    c = mix(c, vec3(.23, .20, .26), aa(abs(min(p.y, h - p.y) - .8) - .5));
    return vec4(c, 1.);
}
