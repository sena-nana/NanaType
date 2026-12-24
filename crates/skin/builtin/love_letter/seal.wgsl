// A wax seal with a heart, drawn as cut tones: every step is lit where its own
// outline, moved down and right, stops covering it. Static.
fn fill(d: f32) -> f32 {
    return 1. - smoothstep(-.65, .65, d);
}
fn line(d: f32, w: f32) -> f32 {
    return 1. - smoothstep(w - .5, w + .6, abs(d));
}
fn over(d: vec4<f32>, c: vec3<f32>, k: f32) -> vec4<f32> {
    let a = k + d.a*(1. - k);
    return vec4((c*k + d.rgb*d.a*(1. - k))/max(a, .0001), a);
}
fn heart(v: vec2<f32>) -> f32 {
    let p = vec2(abs(v.x), 9.6 - v.y)/18.5;
    let a = length(p - vec2(.25, .75)) - .35355;
    let b = p - vec2(0., 1.);
    let c = p - vec2(.5*max(p.x + p.y, 0.));
    let d = sqrt(min(dot(b, b), dot(c, c)))*sign(p.x - p.y);
    return mix(d, a, step(1., p.x + p.y))*18.5;
}
fn edgeAt(p: vec2<f32>) -> f32 {
    let a = atan2(p.y, p.x);
    return length(p) - 40. - 1.9*sin(a*2. + .6) - 1.5*sin(a*3. + 2.1) - .9*sin(a*5. + 4.);
}
// Relief without light: each step is lit where its outline, shifted down and
// right, no longer covers it, and dark where it was shifted the other way.
fn effect(i: EffectInput) -> vec4<f32> {
    let p = i.uv*i.size - i.size*.5;
    let d = edgeAt(p);
    let r = length(p);
    let face = -dot(p/max(r, .001), vec2(.6, .8));
    let deep = vec3(.075, .004, .014);
    let mid = vec3(.215, .013, .030);
    let warm = vec3(.36, .035, .050);
    let pale = vec3(.86, .42, .38);
    let o = over(vec4(0.), vec3(.05, .012, .012), .30*fill(edgeAt(p - vec2(2.5, 4.))));
    var col = mix(mid, warm, smoothstep(-.5, .5, edgeAt(p - vec2(3.2, 4.2))));
    col = mix(col, deep, smoothstep(-.5, .5, edgeAt(p + vec2(2.4, 3.2))));
    // The stamped well: dark under its upper lip, light on its lower one.
    let well = fill(r - 28.);
    let under = 1. - fill(length(p - vec2(2.4, 3.2)) - 28.);
    col = mix(col, mix(mid*.86, deep, under), well);
    col = mix(col, warm, (1. - well)*fill(length(p - vec2(1.6, 2.1)) - 28.6));
    col = mix(col, warm, line(r - 23., .5)*.7*(1. - under));
    let h = heart(p);
    let hs = heart(p - vec2(1.8, 2.4));
    col = mix(col, deep, fill(hs));
    col = mix(col, mix(mid, warm, 1.), fill(h));
    col = mix(col, mid, fill(h)*fill(heart(p - vec2(1.3, 1.7))));
    // Two brush strokes of shine, tapered at both ends.
    let s1 = clamp((face - .80)*5., 0., 1.);
    let s2 = clamp((dot(p/max(r, .001), vec2(-.95, -.3)) - .965)*28., 0., 1.);
    col = mix(col, pale, max(fill(abs(d + 5.) - 1.5*s1 + .4)*step(.02, s1), fill(abs(d + 5.) - 1.1*s2 + .4)*step(.02, s2)));
    col = mix(col, pale, fill(length((p - vec2(-6.6, -6.4))*vec2(1., 1.5)) - 1.7)*.8);
    return over(o, col, fill(d));
}
