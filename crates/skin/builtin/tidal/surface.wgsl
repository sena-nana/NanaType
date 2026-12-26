// The surface seen in perspective from just above. Heights are exp(sin) waves,
// sharp at the crest and flat in the trough; each wave drags the next one's
// position, which breaks up the regularity of plain sines.
fn swell(q: vec2<f32>, d: vec2<f32>, f: f32, w: f32) -> vec3<f32> {
    let x = dot(q, d)*f + w;
    let e = exp(sin(x) - 1.);
    return vec3(e, e*cos(x)*d);
}
fn sea(q: vec2<f32>, t: f32) -> vec3<f32> {
    let a = swell(q, vec2(.96, .28), .62, t*2.);
    var r = q - a.yz*.35;
    let b = swell(r, vec2(-.71, .70), 1.13, t*3.);
    r = r - b.yz*.25;
    var c = swell(r, vec2(.43, -.90), 1.94, t*5.);
    r = r - c.yz*.16;
    let d = swell(r, vec2(-.95, -.31), 3.10, t*7.);
    return a + b*.62 + c*.38 + d*.22;
}
fn effect(i: EffectInput) -> vec4<f32> {
    // The layer reaches 16px past the box on either side.
    let m = 16.;
    let p = i.uv*i.size - vec2(m, 0.);
    let width = i.size.x - 2.*m;
    let t = i.phase*6.2831853;
    let x = p.x - width*.5;
    let wall = min(p.x, width - p.x);
    let lift = 5.*exp(-max(wall, 0.)*.14);
    let A = sea(vec2(x*.060, 6.2), t);
    let B = sea(vec2(x*.030, 3.1), t);
    let far = 18. - (A.x - .9)*1.3 - lift*.5;
    let near = 25.5 - (B.x - .9)*2.4 - lift*.6;
    let k = clamp((p.y - far)/max(near - far, 1.), 0., 1.);
    let z = 1./(.16 + .17*k);
    let w = sea(vec2(x*z*.0099, z), t);
    // Slope towards the viewer picks the reflected sky; steps, not a gradient.
    let g = w.z + w.y*.45;
    var top = mix(vec3(.014, .130, .150), vec3(.050, .300, .310), smoothstep(-.28, -.10, g));
    top = mix(top, vec3(.085, .40, .40), smoothstep(.16, .28, g));
    top = mix(top, vec3(.26, .70, .68), smoothstep(.44, .52, g));
    let slab = smoothstep(far - .6, far + .6, p.y);
    let under = smoothstep(near - .6, near + .6, p.y);
    let below = 1. - smoothstep(0., 13., p.y - near);
    var c = mix(top, vec3(.013, .125, .150) + vec3(.015, .10, .10)*below*below, under);
    let e1 = 1. - smoothstep(.5, 1.5, abs(p.y - near));
    let e2 = (1. - smoothstep(.2, 1.1, abs(p.y - far)))*.6;
    c = mix(c, vec3(.42, .84, .80), max(e1*(.30 + .35*B.x), e2*.7));
    // It thins out into the water below: at the layer's edge, or 64px down in a
    // layer as tall as its box.
    let foot = min(i.size.y, 64.);
    return vec4(c, slab*smoothstep(-.5, .5, wall)*(1. - under*smoothstep(foot - 14., foot, p.y)));
}
