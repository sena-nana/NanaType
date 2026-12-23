// The page crystal, 28x46px on the 2px grid. It stands still until the line
// waits for its reader; then it hops one cell and a glint steps down it, in
// eight held frames every two seconds.
fn rgb(r: f32, g: f32, b: f32) -> vec3<f32> { return pow(vec3(r, g, b)/255., vec3(2.2)); }
fn effect(i: EffectInput) -> vec4<f32> {
    let c = floor(i.uv*i.size*.5);
    let frame = floor(fract(i.phase*8.)*8. + .01);
    let on = step(.5, i.waiting);
    let hop = on*step(4., frame);
    // Cell offsets from the gem's middle; its half width shrinks at both tips.
    let v = c - vec2(6., 10. - hop); let y = abs(v.y);
    let half = min(4., 8. - y);
    let inside = step(abs(v.x), half); let rim = step(abs(v.x), half + 1.)*step(y, 9.);
    // Four facets lit from the left, split by a ridge; both tips are cut.
    let tip = step(4.5, y + abs(v.x)*.5);
    var o = select(select(rgb(96., 120., 232.), rgb(170., 188., 255.), v.x < 1.5), rgb(226., 234., 255.), v.x < -.5);
    o = mix(o, select(rgb(60., 80., 190.), vec3(1.), v.y < 0.), tip*.55);
    let glint = on*step(abs(v.y + v.x - (frame*4. - 7.)), 1.)*step(frame, 3.5);
    o = mix(o, vec3(1.), max(glint, step(abs(v.x + 2.), .5)*step(abs(v.y + 1.), 1.5)));
    o = mix(rgb(5., 10., 51.), o, inside);
    // Its shadow keeps to the floor and narrows as it hops.
    let floor_ = step(abs(c.x - 6.), 4. - hop)*step(abs(c.y - 21.), .5);
    return vec4(mix(rgb(8., 15., 66.), o, rim), max(rim, floor_*.75));
}
