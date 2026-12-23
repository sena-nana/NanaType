// One lantern swinging from the pole of artwork.wgsl: the only moving part of
// the skin. Drawn 96 units wide at any size; the cord is tied at the top
// centre, and the smaller lantern swings half a beat behind the larger.
fn tap(uv: vec2<f32>, d: vec2<f32>) -> vec4<f32> {
    let a = sample0(uv + d*vec2(-.25, -.25)); let b = sample0(uv + d*vec2(.25, -.25));
    let c = sample0(uv + d*vec2(-.25, .25)); let e = sample0(uv + d*vec2(.25, .25));
    let w = a.a + b.a + c.a + e.a;
    return vec4((a.rgb*a.a + b.rgb*b.a + c.rgb*c.a + e.rgb*e.a)/max(w, .0001), w*.25);
}
fn effect(i: EffectInput) -> vec4<f32> {
    let k = i.size.x/96.; let v = (i.uv*i.size - vec2(i.size.x*.5, 0.))/k;
    let t = i.phase*6.2831853 + select(0., .8, k < .6);
    // A 4s swing under a slow breeze; both close with the loop.
    let a = .024*sin(4.*t) + .010*sin(t + .6);
    // Small angle: the turn needs no trigonometry of its own.
    var q = vec2(v.x + a*v.y, v.y - a*v.x);
    q.x += smoothstep(132., 172., q.y)*1.9*sin(4.*t - 1.1);
    let lamp = tap(vec2(q.x/143. + .5, (q.y + 1.)/178.75), vec2(1./143., 1./178.75)/k);
    // The candle inside: warm paper, brightest at the belly.
    let r = length((q - vec2(0., 74.))/vec2(46., 52.));
    let glow = max(0., 1. - r);
    return vec4(lamp.rgb*(.94 + .75*glow) + vec3(.22, .07, .015)*glow*glow, lamp.a);
}
