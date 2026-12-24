// Still water behind glass: depth in soft steps, and slanted shafts of light
// that keep clear of the text on the left. It is open at the top, where the
// surface (surface.wgsl) lies on it. Static.
// params0.x: 1 for narrow, short and portrait tanks.
// Logical pixels throughout; linear, straight alpha out.
fn effect(i: EffectInput) -> vec4<f32> {
    let p = i.uv*i.size; let s = i.size; let kind = i.params0.x;
    let top = select(34., 13., kind > .5);
    let base = select(0., 6., kind < .5); let round = select(18., 14., kind > .5);
    let y = clamp((p.y - top)/max(s.y - base - top, 1.), 0., 1.);
    var c = mix(vec3(.013, .125, .150), vec3(.004, .042, .058), smoothstep(.05, .95, y));
    let x = p.x + (p.y - top)*.62 - max(s.x - 760., 0.);
    let a = sin(x*.031 + 1.2)*.5 + sin(x*.0173 + 4.)*.5;
    let b = sin(x*.067 + .4)*.5 + sin(x*.041 + 2.2)*.5;
    let shaft = smoothstep(.10, .34, a)*.6 + smoothstep(.25, .45, b)*.4;
    let clear = select(mix(.30, 1., smoothstep(s.x - 340., s.x - 140., p.x)), .5, kind > .5);
    c += vec3(.030, .150, .150)*shaft*clear*(1. - y)*(1. - y);
    // The floor lifts a little where the light lands.
    c += vec3(.010, .070, .075)*smoothstep(.78, 1., y);
    // Glass: a hairline, a bright inner lip left and right, a soft base.
    let q = vec2(abs(p.x - s.x*.5) - s.x*.5, p.y - s.y + base) + round;
    let d = select(max(q.x, q.y), length(q), q.x > 0. && q.y > 0.) - round;
    let wet = smoothstep(0., 14., p.y - top);
    let lip = vec3(.60, .96, .91);
    c = mix(c, lip, (1. - smoothstep(0., 3.4, -d))*.22*wet);
    c = mix(c, lip, (1. - smoothstep(.2, 1., abs(d + .6)))*.42*wet);
    let body = (1. - smoothstep(-.6, .6, d))*step(top, p.y);
    let sh = select(0., .4*(1. - smoothstep(-4., 6., d - 2.))*step(top + 20., p.y), kind < .5);
    let all = body + (1. - body)*sh;
    return vec4(c*body/max(all, 1e-4), all);
}
