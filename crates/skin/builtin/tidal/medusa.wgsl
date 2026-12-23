// The medusa under the waterline, with two bubbles beside it: the only moving
// part of the skin. It stands at the right end of the tank, 160px wide, 40px
// below the plate's top. The bell above water belongs to artwork.wgsl and is
// still, so the swim grows in with depth and the two join at the surface.
fn effect(i: EffectInput) -> vec4<f32> {
    // Plate coordinates measured from the plate's top-right corner.
    let q = i.uv*i.size; let p = q + vec2(-168., 40.);
    let t = i.phase*6.2831853; let s1 = sin(t); let c1 = cos(t); let s2 = 2.*s1*c1;
    let hump = (p.x + 90.)/40.;
    let surface = 44. - 2.6*sin(p.x*.0541654) - 3.*exp(-hump*hump);
    let deep = p.y - surface;
    // One 4s stroke squeezes, pushes and opens the bell; the arms lag behind.
    let amp = smoothstep(0., 36., deep);
    let cycle = fract(i.phase*4.);
    let squeeze = amp*smoothstep(.08, .30, cycle)*(1. - smoothstep(.30, .88, cycle));
    let push = smoothstep(.13, .43, cycle)*(1. - smoothstep(.43, 1., cycle));
    let bank = amp*(.15*s1 + .018*s2);
    var v = p - vec2(-89.6, 39.2) - amp*vec2(8.4*s1 - 12.*bank*push, -12.4*push - 2.6*(1. - c1));
    // Small angles: the turn needs no trigonometry of its own.
    v = vec2(v.x - bank*v.y, v.y + bank*v.x);
    let bell = 1. - smoothstep(26., 70., v.y); let tail = smoothstep(35., 163., v.y);
    v.x = v.x*(1. + .18*squeeze*bell) + tail*amp*6.4*sin(4.*t - tail*2.1);
    v.y = v.y*(1. - .10*squeeze*bell);
    let uv = (v + vec2(102.4, 66.8))/vec2(204.8, 256.);
    let jelly = sample0(uv);
    // Lit from the surface: the bell glows, the arms sink into the dark.
    let lum = mix(1.12, .62, smoothstep(20., 170., deep));
    var a = jelly.a*.80; var c = jelly.rgb*lum;
    let haze = smoothstep(.03, .07, jelly.a)*.12;
    c = mix(i.accent.rgb, c, a/max(a + haze*(1. - a), 1e-4)); a = a + haze*(1. - a);
    // Bubbles rise a whole layer per loop and fade before either end.
    let rise = fract(vec2(i.phase*2. + .3, i.phase + .78));
    let b1 = length(q - vec2(134. + 1.8*s2, (1. - rise.x)*i.size.y));
    let b2 = length(q - vec2(124. + 1.2*s1, (1. - rise.y)*i.size.y));
    let ring = (1. - smoothstep(.4, 1.5, abs(b1 - 3.8)))*.6 + (1. - smoothstep(.3, 1.3, abs(b2 - 2.4)))*.5;
    let gleam = (1. - smoothstep(.4, 1.6, b1 - .2))*.25;
    let air = clamp(ring + gleam, 0., 1.)*smoothstep(8., 30., deep);
    let o = air + a*(1. - air);
    c = mix(c, vec3(.63, .87, .82), air/max(o, 1e-4));
    // Gone before the reading area, the tank's base and the surface line.
    let keep = smoothstep(0., 9., q.x)*(1. - smoothstep(i.size.y - 16., i.size.y - 3., q.y))*smoothstep(.6, 1.8, deep);
    return vec4(c, o*keep);
}
