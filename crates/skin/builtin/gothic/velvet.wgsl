// The dialogue's velvet laid over a component's own colour: a fine pile, light
// falling through the rose above and the glass at either side, and a shade
// toward the metal edge. The middle stays plain for the text.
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
    let p = i.uv*i.size; let s = i.size; let q = min(p, s - p);
    let crown = max(0., 1. - length(vec2((p.x - s.x*.5)/min(130., s.x*.32), p.y/min(62., s.y*.7))));
    // Each side window throws a pool that starts ruby and cools downward.
    let across = max(0., 1. - q.x/min(96., s.x*.24));
    let down = max(0., 1. - abs(i.uv.y - .52)*2.5);
    let pool = across*across*down*down*(3. - 2.*down);
    let glass = mix(vec3(.52, .02, .09), vec3(.05, .09, .46), smoothstep(.42, .68, i.uv.y));
    var o = vec4(vec3(.60, .14, .24), .004 + .014*hash(floor(p*1.5)));
    o = over(o, glass, pool*.34);
    o = over(o, vec3(.05, .10, .50), crown*crown*.38);
    return over(o, vec3(.003, .001, .004), .45*(1. - smoothstep(1., 11., min(q.x, q.y))));
}
