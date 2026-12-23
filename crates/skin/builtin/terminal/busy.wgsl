// The busy cell of the status bar, 20px with its halo: | / - \ one step at a time,
// and a hollow block while the line waits for its reader.
fn effect(i: EffectInput) -> vec4<f32> {
    let v = i.uv*i.size - i.size*.5;
    let state = floor(fract(i.phase*8.)*4.);
    let dir = select(select(select(vec2(.707, .707), vec2(1., 0.), state < 3.), vec2(.707, -.707), state < 2.), vec2(0., 1.), state < 1.);
    let bar = length(v - dir*clamp(dot(v, dir), -4., 4.));
    let block = abs(max(abs(v.x), abs(v.y)) - 3.5);
    let d = select(bar, block, i.waiting > .5);
    let core = 1. - smoothstep(.1, 1.4, d);
    let halo = .10*exp(-d*d*.10)*(1. - smoothstep(6., 9.5, length(v)));
    return vec4(i.accent.rgb, .92*core + halo*(1. - core));
}
