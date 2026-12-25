// A small network taking one pass after another: four layers of 4, 6, 6 and 3
// nodes. The signal leaves the left, each layer lights as it arrives, and one
// output wins. Between two layers a pixel meets every link, six at a time.
fn hash4(x: vec4<f32>, y: f32) -> vec4<f32> {
    let a = fract(x*.1031); let b = fract(vec4(y*.1030)); let d = a*(b + 33.33) + b*(a + 33.33);
    return fract((a + b + 2.*d)*(a + d));
}
fn count(l: f32) -> f32 { return select(select(6., 3., l > 2.5), 4., l < .5); }
fn column(l: f32) -> f32 { return select(14. + l*36.5, 123.5, l > 2.5); }
fn row(l: f32, i: vec4<f32>, mid: f32) -> vec4<f32> {
    return mid + (i - (count(l) - 1.)*.5)*select(select(17., 25., l > 2.5), 21., l < .5);
}
// How far a node of layer l is on in pass k; one output is.
fn act(l: f32, i: vec4<f32>, k: f32) -> vec4<f32> {
    return select(hash4(l*7. + i, k + 3.), select(vec4(.08), vec4(1.), abs(i - (k - floor(k/3.)*3.)) < vec4(.5)), l > 2.5);
}
// Links from sources i to targets j across the gap right of layer l. "y" holds
// where row 0 stands and the step between rows, on the left and on the right.
// x the thread, y the signal on it.
fn fan(q: vec2<f32>, i: vec4<f32>, j: vec4<f32>, y: vec4<f32>, size: vec2<f32>, l: f32, k: f32, h: f32) -> vec2<f32> {
    let y0 = y.x + i*y.y; let vy = y.z + j*y.w - y0; let qy = q.y - y0;
    let t = clamp((q.x*36.5 + qy*vy)/(1332.25 + vy*vy), vec4(0.), vec4(1.));
    let dx = q.x - 36.5*t; let dy = qy - vy*t; let d = sqrt(dx*dx + dy*dy);
    let w0 = hash4(i*3. + l*11. + j*31., 5.); let w = w0*w0;
    let lag = h - t; let run = max(vec4(0.), 1. - lag*1.9)*step(vec4(0.), lag);
    let on = step(vec4(.5), hash4(l*7. + i, k + 3.))*step(vec4(.42), w); let near = max(vec4(0.), 1. - d*.2);
    let there = step(i, vec4(size.x - .5))*step(j, vec4(size.y - .5));
    let a = (1. - smoothstep(vec4(.1), vec4(.95), d))*(.10 + .55*w)*there;
    let s = on*run*run*((1. - smoothstep(vec4(.2), vec4(1.35), d)) + .3*near*near)*there;
    return vec2(max(max(a.x, a.y), max(a.z, a.w)), max(max(s.x, s.y), max(s.z, s.w)));
}
fn effect(i: EffectInput) -> vec4<f32> {
    let p = i.uv*i.size; let mid = i.size.y*.5;
    let run = i.phase*7.; let k = floor(run); let h = fract(run)*4.6 - .4;
    let l = clamp(floor((p.x - 14.)/36.5), 0., 2.);
    let y0 = row(l, vec4(0., 1., 0., 0.), mid); let y1 = row(l + 1., vec4(0., 1., 0., 0.), mid);
    let y = vec4(y0.x, y0.y - y0.x, y1.x, y1.y - y1.x); let c2 = vec2(count(l), count(l + 1.));
    let q = p - vec2(column(l), 0.); let e = h - l;
    let near4 = vec4(0., 1., 2., 3.); let far2 = vec4(4., 5., 4., 5.);
    let m = max(max(max(max(fan(q, vec4(0.), near4, y, c2, l, k, e), fan(q, vec4(1.), near4, y, c2, l, k, e)),
        max(fan(q, vec4(2.), near4, y, c2, l, k, e), fan(q, vec4(3.), near4, y, c2, l, k, e))),
        max(fan(q, vec4(4.), near4, y, c2, l, k, e), fan(q, vec4(5.), near4, y, c2, l, k, e))),
        max(max(fan(q, vec4(0., 0., 1., 1.), far2, y, c2, l, k, e), fan(q, vec4(2., 2., 3., 3.), far2, y, c2, l, k, e)),
        fan(q, vec4(4., 4., 5., 5.), far2, y, c2, l, k, e)));
    // The node nearest the pixel; layers stand clear of each other.
    let n = clamp(round((p.x - 14.)/36.5), 0., 3.); let last = step(2.5, n);
    let gap = row(n, vec4(1.), mid).x - row(n, vec4(0.), mid).x;
    let j = clamp(round((p.y - row(n, vec4(0.), mid).x)/gap), 0., count(n) - 1.);
    let r = mix(4.3, 6.2, last); let d = length(p - vec2(column(n), row(n, vec4(j), mid).x));
    let x = h - n; let now = act(n, vec4(j), k).x; let was = act(n, vec4(j), k - 1. + step(k, .5)*7.).x;
    let v = mix(was, now, smoothstep(-.05, .25, x));
    let hit = step(0., x)*exp(-max(x, 0.)*2.6)*step(.5, now);
    let cover = 1. - smoothstep(-.6, .6, d - r); let ring = 1. - smoothstep(.3, 1.05, abs(d - r + .5));
    let core = (1. - smoothstep(-.7, .7, d - r + 2.1))*(.08 + .92*v); let halo = max(0., 1. - d/(r*3.2));
    let g = hit*halo*halo*.75; let hue = i.accent.rgb;
    var c = mix(hue, vec3(1.), m.y*.8); c = mix(c, i.base.rgb, cover);
    c = mix(c, mix(hue, vec3(1.), .35), ring); c = mix(c, mix(hue, vec3(1.), g), core);
    c = mix(c, mix(hue, vec3(1.), .55), g*(1. - core));
    return vec4(c, max(max(m.x, m.y), max(cover, g)));
}
