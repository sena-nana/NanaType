// Film leader: the hand goes round once in the whole countdown and leaves the
// frame dark behind it. The cross and nothing else runs out of the frame.
// params0.x: 0 the leader; 1 a wire that is a meter, a spark where it has got.
const TAU = 6.2831853;
fn hash(p: vec2<f32>) -> f32 {
    var q = fract(p*vec2(.1031, .1030)); q += dot(q, q.yx + 33.33);
    return fract((q.x + q.y)*q.x);
}
fn hair(d: f32, w: f32) -> f32 { return 1. - smoothstep(w - .5, w + .5, abs(d)); }
fn effect(i: EffectInput) -> vec4<f32> {
    let p = i.uv*i.size;
    if (i.params0.x > .5) {
        let mid = i.size.y*.5; let x = p.x - i.progress*i.size.x; let y = p.y - mid;
        let lit = step(x, 0.); let live = step(.001, i.progress);
        let flare = max(0., 1. - length(vec2(x/26., y/1.7)))*live; let r = length(vec2(x, y));
        let glow = max(0., 1. - r/min(mid, 8.)); let core = (1. - smoothstep(1.8, 3., r))*live;
        return vec4(vec3(1.), max(max(hair(y, mix(.55, .95, lit))*mix(.30, 1., lit), flare), max(core, glow*glow*.6*live)));
    }
    let m = vec2(14., 12.); let c = i.size*.5; let q = p - c; let r = length(q);
    let e = min(min(p.x, i.size.x - p.x) - m.x, min(p.y, i.size.y - p.y) - m.y); let frame = clamp(e + .5, 0., 1.);
    let turn = atan2(q.x, -q.y)/TAU; let at = turn + step(turn, 0.); let gone = 1. - i.progress;
    // Swept, with the edge softened by a pixel at any distance from the centre.
    let dark = clamp((gone - at)*r*TAU + .5, 0., 1.)*step(.0001, gone);
    var o = mix(vec3(.034, .035, .045), vec3(.0050, .0050, .0065), dark);
    // Scratches, short and upright.
    let k = floor(p.x/11.); let h = hash(vec2(k, 3.)); let y0 = hash(vec2(k, 8.))*i.size.y;
    let scratch = hair(p.x - (k + .2 + .6*h)*11., .35)*step(y0, p.y)*step(p.y, y0 + 3. + 8.*h)*(.06 + .2*h);
    o = mix(o, vec3(1.), scratch);
    let hand = vec2(sin(gone*TAU), -cos(gone*TAU)); let along = dot(q, hand);
    o = mix(o, vec3(1.), hair(q.x*hand.y - q.y*hand.x, .8)*step(0., along)*step(71., r));
    o = mix(o, vec3(.0024, .0024, .0035), (1. - smoothstep(70.5, 71.5, r))*.62);
    let rings = max(hair(r - 82., 1.), hair(r - 72., .6)*.8);
    let cross = max(hair(q.y, .5), hair(q.x, .5))*step(82., r)*.6;
    let ink = max(rings*frame, cross*step(max(abs(q.x) - c.x, abs(q.y) - c.y), 0.));
    let a = max(frame, ink);
    return vec4(mix(o, vec3(1.), ink), a);
}
