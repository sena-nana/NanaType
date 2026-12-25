// A loss surface seen from above. Contours are cut from one height field that
// swells slowly round a valley that stays put; the ball is as far down its
// path as the time is spent, and lies at the bottom when there is none left.
const TAU = 6.2831853;
const LOW = vec2<f32>(88., 86.);
fn height(p: vec2<f32>, low: vec2<f32>, s: vec3<f32>) -> f32 {
    let q = (p - low)/vec2(1.12, .86); let r = length(q); let t = atan2(q.y, q.x + 1e-4);
    return r*(1. - smoothstep(4., 50., r)*(.17*sin(t*2. + .6 + .35*s.x) + .11*sin(t*3. + r*.018 + .5*s.y) + .05*sin(t*5. - s.z)));
}
// Where the path stands at "k" from the valley, 1 the start.
fn bend(k: f32) -> f32 { return -.72 + sin((1. - pow(k, .8333))*11.)*.42*pow(k, .8333); }
fn effect(i: EffectInput) -> vec4<f32> {
    let p = i.uv*i.size; let low = vec2(i.size.x - LOW.x, i.size.y - LOW.y);
    let s = vec3(sin(TAU*i.phase), sin(TAU*i.phase*2. + 1.), TAU*i.phase);
    let f = height(p, low, s);
    let g = vec2(height(p + vec2(.6, 0.), low, s) - f, height(p + vec2(0., .6), low, s) - f)/.6;
    let b = f/12.5; let id = floor(b + .5); let d = abs(b - id)*12.5/max(length(g), .2);
    let big = step(abs(id - floor(id/3.)*3. - 1.), .1);
    let fade = smoothstep(i.size.x*.40, i.size.x*.66, p.x); let deep = clamp(1. - f/118., 0., 1.);
    let tilt = dot(normalize(g + 1e-4), vec2(-.6, -.8))*.5 + .5;
    let w = max(0., 1. - fract(i.phase*4. + f/115.)*3.4); let wave = w*w;
    let line = (1. - smoothstep(mix(.15, .45, big), mix(.95, 1.35, big), d))*(.18 + .55*deep + .22*tilt + .45*wave)*fade*step(.5, id);
    var a = max(line, (.02 + .14*deep*deep)*fade); var c = mix(i.accent.rgb, vec3(1.), clamp(line*wave*.8, 0., 1.));
    // The way down: angle by distance, so its length needs no walking.
    let u = 1. - i.progress; let v = (p - low)/vec2(1.12, .86); let r = length(v)/104.;
    let end = pow(clamp(1. - u, 0., 1.), 1.2);
    let off = abs(atan2(v.y, v.x + 1e-4) - bend(clamp(r, 0., 1.)))*r*104.;
    let done = clamp((1. - pow(clamp(r, 0., 1.), .8333))/max(u, .001), 0., 1.);
    let way = (1. - smoothstep(.35, 1.4, off*.86))*step(end, r)*step(r, 1.)*(.18 + .82*done*done);
    let e = low + vec2(cos(bend(end))*1.12, sin(bend(end))*.86)*104.*end; let q = length(p - e); let pu = fract(i.phase*9.);
    let ball = 1. - smoothstep(3.6, 4.8, q); let near = max(0., 1. - q/19.);
    let ring = (1. - smoothstep(.2, 1.1, abs(q - 5. - 15.*pu)))*(1. - pu)*.7;
    let x = abs(p - low); let mark = step(min(x.x, x.y), .6)*step(max(x.x, x.y), 4.)*.6;
    let on = max(max(way, ball), max(max(near*near*.6, ring), mark));
    c = mix(c, mix(mix(i.accent.rgb, vec3(1.), .5), vec3(1.), ball), on); a = max(a, on);
    // Inside the plate's own rounded edge.
    let k = abs(p - i.size*.5) - i.size*.5 + 5.;
    return vec4(c, a*(1. - smoothstep(-1.4, -.4, length(max(k, vec2(0.))) + min(max(k.x, k.y), 0.) - 4.)));
}
