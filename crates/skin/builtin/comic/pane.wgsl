// One panel of the page: ruled by hand, cut on the slant, with its ink block.
// params0.x: how far the right side leans in at the foot. params0.y: width of
// the yellow part at the right, measured at the top. params0.z: how far that
// part leans. params0.w: 1 lays yellow dots in the lower corner. params1.x: how
// far the left side leans. Static.
fn aa(d: f32) -> f32 { return 1. - smoothstep(-.65, .65, d); }
fn side(p: vec2<f32>, a: vec2<f32>, b: vec2<f32>) -> f32 {
    let e = normalize(b - a); return (p.x - a.x)*e.y - (p.y - a.y)*e.x;
}
fn quad(p: vec2<f32>, s: vec2<f32>, lean: f32, left: f32) -> f32 {
    let a = vec2(3. + left, 4.); let b = vec2(s.x - 7., 2.5); let c = vec2(s.x - 9. - lean, s.y - 8.); let d = vec2(2.5, s.y - 6.);
    return max(max(side(p, a, b), side(p, b, c)), max(side(p, c, d), side(p, d, a)));
}
// Screen dots whose size follows the density k.
fn dots(p: vec2<f32>, pitch: f32, k: f32) -> f32 {
    let g = vec2(p.x + p.y, p.x - p.y)/pitch; let v = (fract(g) - .5)*pitch*.7071;
    return aa(length(v) - k*pitch*.5)*step(.08, k);
}
fn effect(i: EffectInput) -> vec4<f32> {
    let s = i.size; let p = i.uv*s; let m = i.params0;
    let q = p + .7*vec2(sin(p.y*.061 + 1.3), sin(p.x*.043) + .5*sin(p.x*.117));
    let d = quad(q, s, m.x, i.params1.x); let block = quad(p - 5., s, m.x, i.params1.x) - 1.5;
    var c = vec3(1.);
    let yellow = i.accent.rgb; let ink = i.border.rgb;
    if (m.y > 0.) {
        let edge = side(p, vec2(s.x - m.y, 0.), vec2(s.x - m.y - m.z, s.y));
        let k = clamp((p.x - s.x + m.y + m.z)/(m.y + m.z)*.55 + i.uv.y*.75 - .42, 0., 1.);
        c = mix(yellow, ink, dots(p, 8., k));
        c = mix(vec3(1.), c, step(0., edge));
        c = mix(c, ink, aa(abs(edge) - 1.6));
    }
    if (m.w > .5) {
        let k = clamp(1. - length((s - p)*vec2(.011, .019)), 0., 1.);
        c = mix(c, yellow, dots(p, 7., k*1.1));
    }
    c = mix(ink, c, aa(d + 3.4));
    return vec4(mix(ink, c, aa(d)), max(aa(d), aa(block)));
}
