// The message log's wall: velvet inside a pewter moulding, with the light of a
// tall window thrown slanting across the lower half. Static.
const LEAD = vec3(.0045, .0022, .0056);
fn hash(p: vec2<f32>) -> f32 {
    var q = fract(p * vec2(.1031, .1030));
    q += dot(q, q.yx + 33.33);
    return fract((q.x + q.y) * q.x);
}
// Straight alpha over what is already in "b".
fn over(b: vec4<f32>, c: vec3<f32>, a: f32) -> vec4<f32> {
    let o = a + b.a*(1. - a);
    return vec4((c*a + b.rgb*b.a*(1. - a))/max(o, .0001), o);
}
fn effect(i: EffectInput) -> vec4<f32> {
    let p = i.uv*i.size; let s = i.size; let q = min(p, s - p); let e = min(q.x, q.y);
    // Two lancets side by side, leaning with the light; one unit is a light's width.
    let w = min(s.x*.27, 150.);
    let v = (s.y - p.y - 26.)/w;
    let u = (p.x - s.x*.50)/w - v*.36;
    let tall = min(s.y*.62/w, 3.6);
    let col = step(0., u); let x = abs(u) - .5;
    // The arch closes each light toward its point.
    let reach = .43*sqrt(clamp((tall - v)*.85, 0., 1.));
    let blur = .07 + .05*max(v, 0.);
    let inside = (1. - smoothstep(reach - blur, reach + blur, abs(x)))*smoothstep(-blur, blur, v)*(1. - smoothstep(tall - .7, tall, v));
    let row = v*2.1; let k = floor(row); let f = fract(row);
    let bar = smoothstep(.0, .24, min(f, 1. - f));
    let h = fract(k*.38 + col*.5 + .13);
    let glass = select(select(select(vec3(.06, .36, .20), vec3(.58, .28, .05), h < .75), vec3(.05, .11, .58), h < .56), vec3(.62, .02, .10), h < .30);
    let fade = mix(1., .35, clamp(v/tall, 0., 1.));
    var o = vec4(vec3(.60, .14, .24), .004 + .012*hash(floor(p*1.5)));
    o = over(o, glass, inside*mix(.35, 1., bar)*fade*.17);
    // The rose overhead tints the top.
    let crown = max(0., 1. - length(vec2((p.x - s.x*.5)/(s.x*.46), p.y/120.)));
    o = over(o, vec3(.05, .10, .50), crown*crown*.26);
    // Shade gathers at the wall's edge, then the moulding catches the light.
    o = over(o, LEAD, .55*(1. - smoothstep(3., 20., e)));
    let lit = select(select(.20, .11, q.x < q.y), select(.52, .36, q.x < q.y), select(p.y < s.y*.5, p.x < s.x*.5, q.x < q.y));
    o = over(o, vec3(lit, lit, lit*1.06), 1. - smoothstep(2., 3., e));
    return over(o, LEAD, (1. - smoothstep(.3, .9, abs(e - 3.6)))*.8);
}
