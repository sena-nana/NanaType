// A lacquered board in flat cinnabar, a gilt line round a dark field, and one
// flat pattern on it. params0.x: 0 plain, 1 rays at the lower right, 2 gilt
// lozenges that fade in from the right, 3 a block of lozenges behind a cover
// at the left. params0.y: width of the cinnabar edge. params0.z: lamplight at
// the upper right. params0.w: corner frets. Static.
fn aa(d: f32) -> f32 { return 1. - smoothstep(-.65, .65, d); }
fn lozenges(p: vec2<f32>) -> f32 {
    let q = abs(fract(p/16.) - .5)*16.; let d = q.x + q.y;
    return max(aa(abs(d - 8.)*.7071 - .3), aa((d - 3.)*.7071));
}
fn effect(i: EffectInput) -> vec4<f32> {
    let p = i.uv*i.size; let s = i.size; let m = i.params0;
    let gilt = i.border.rgb; let red = vec3(.462, .032, .028);
    let q = min(p, s - p); let e = min(q.x, q.y); let edge = select(8., m.y, m.y > 0.);
    let g = q - edge - 4.;
    let fall = max(0., 1. - length((p - vec2(s.x - 14., 4.))/vec2(min(300., s.x*.7), min(190., s.y*1.1))));
    var c = i.base.rgb*(1. - .35*i.uv.y*step(.001, m.z)) + vec3(.16, .055, .012)*fall*fall*m.z;
    if (m.x > .5 && m.x < 1.5) {
        let v = p - vec2(s.x - 62., s.y - edge - 1.); let r = length(v); let R = min(74., s.y*.62);
        let a = atan2(-v.y, v.x)/3.14159265*14.; let near = abs(fract(a) - .5);
        var sun = mix(vec3(.20, .012, .014), red, step(.25, fract(floor(a)*.5)));
        sun = mix(sun, gilt, aa((.5 - near)*r*.2244 - .4)*.7);
        sun = mix(sun, vec3(.85, .21, .04), aa(r - R*.34));
        sun = mix(sun, vec3(1., .64, .19), aa(r - R*.2));
        let ring = min(abs(r - R), min(abs(r - R*.9), abs(r - R*.42)));
        c = mix(c, mix(sun, gilt, aa(ring - .65)), aa(r - R - .65)*step(p.y, s.y - edge - 1.));
    } else if (m.x > 1.5 && m.x < 2.5) {
        c = mix(c, gilt, lozenges(p - vec2(s.x - 8., s.y*.5 + 8.))*.26*clamp(1. - (s.x - p.x)/(s.x*.4), 0., 1.));
    } else if (m.x > 2.5) {
        let x = p.x - (s.y - edge);
        c = mix(c, mix(vec3(.112, .009, .009), gilt, lozenges(p - s.y*.5)*.5), aa(x));
        c = mix(c, gilt, aa(abs(x) - .65));
    }
    let k = min(g.x, g.y); let l = max(g.x, g.y);
    let fret = min(max(abs(k) - .1, l - 16.), max(max(abs(k - 4.) - .1, l - 12.), 4. - k));
    c = mix(c, gilt, aa(fret - .45)*m.w);
    c = mix(c, gilt, aa(abs(e - edge) - .65));
    c = mix(c, red, aa(e - edge + .65));
    return vec4(c, 1.);
}
