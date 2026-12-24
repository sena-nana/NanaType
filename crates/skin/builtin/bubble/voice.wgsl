// The song as a voice message: one bar per beat, darker as far as it played.
// Static between steps.
fn hash(n: f32) -> f32 { return fract(sin(n*91.7 + 3.1)*437.58); }
fn effect(i: EffectInput) -> vec4<f32> {
    let p = i.uv*i.size; let n = floor(i.size.x/6.); let w = i.size.x/n;
    let cell = floor(p.x/w); let h = i.size.y*(.28 + .72*hash(cell));
    let q = vec2(p.x - (cell + .5)*w, p.y - i.size.y*.5);
    let d = length(vec2(q.x, max(abs(q.y) - h*.5 + 1.7, 0.))) - 1.7;
    let played = step((cell + .5)/n, i.progress);
    let c = mix(vec3(.86, .46, .59), vec3(.68, .03, .16), played);
    return vec4(c, 1. - smoothstep(-.5, .6, d));
}
