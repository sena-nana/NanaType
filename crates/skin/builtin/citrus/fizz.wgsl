// Three bubbles rising in the can below the slice of artwork.wgsl: the only
// moving part of the skin. Each is born at the layer's foot and is gone before
// it reaches the fruit above; the layer sits right of the label's cut.
fn ball(p: vec2<f32>, s: vec2<f32>, phase: f32, x: f32, r: f32) -> f32 {
    let q = fract(phase);
    let v = p - vec2(x + 2.2*sin(q*12.5663706), mix(s.y - r - 1., r + 2., q));
    // They grow as the pressure drops.
    let k = r*(.72 + .28*q); let l = length(v);
    let ring = 1. - smoothstep(.3, 1.5, abs(l - k + 1.));
    let lit = dot(v, vec2(-.51, -.86))/k;
    let body = (1. - smoothstep(-.6, .6, l - k))*.16;
    let glint = 1. - smoothstep(-.3, 1., length(v + k*vec2(.32, .42)) - k*.17);
    let life = smoothstep(0., .10, q)*(1. - smoothstep(.80, .97, q));
    return max(max(ring*(.45 + .45*lit*lit), body), glint)*life;
}
fn effect(i: EffectInput) -> vec4<f32> {
    let p = i.uv*i.size; let s = i.size; let t = i.phase;
    let b = max(max(ball(p, s, t*2. + .30, s.x*.34, 8.), ball(p, s, t*3. + .75, s.x*.62, 5.5)), ball(p, s, t*2. + .82, s.x*.85, 6.5));
    return vec4(1., 1., 1., b);
}
