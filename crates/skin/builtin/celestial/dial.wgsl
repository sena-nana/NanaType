// The upper left of a large magic circle, laid over the plate and covering its
// border; right and bottom are cut flush and edged in gold. Star trails fill
// it and turn once per loop; the circle's chords and rings lie faint behind
// them, turning back. The only moving part of the skin. Linear, straight alpha.
fn chance(n: f32) -> f32 {
    return fract(sin(n*12.9898)*43758.5453);
}
fn effect(i: EffectInput) -> vec4<f32> {
    let s = i.uv*i.size;
    // Everything but the line widths follows the height of the box.
    let z = i.size.y/232.;
    let p = s - i.size + vec2(38., 36.)*z;
    let r = max(length(p), .001);
    let turn = atan2(p.y, p.x)*.1591549 + .5;
    // Rings 7 px apart, each nudged off the grid.
    let j = floor(r/7.);
    let h = chance(j + 3.);
    let off = (j + .5)*7. + (h - .5)*3.6;
    let n = 2. + floor(chance(j + 41.)*3.);
    let a = (turn - i.phase)*n + h;
    var cell = floor(a);
    cell = cell - n*floor(cell/n);
    let f = a - floor(a);
    let k = chance(j*7. + cell + 11.);
    // f runs from the tail to the star at `head`.
    let head = .45 + .5*k;
    let tail = clamp(f/head, 0., 1.)*step(f, head);
    let d = abs(r - off);
    let px = (f - head)*6.2831853*r/n;
    let w = .28 + .34*k;
    let hair = (1. - smoothstep(w, w + .8, d))*tail*tail*(.25 + .75*k);
    let star = 1. - smoothstep(.5 + .7*k, 1.5 + .7*k, length(vec2(px, d)));
    let tint = mix(vec3(.84, .58, .24), vec3(.70, .66, .98), step(.72, chance(j*3. + cell + 5.)));
    var c = mix(tint, vec3(1., .94, .80), max(star, tail*tail*tail*.6));
    let o = max(hair, star*(.5 + .5*k))*step(3., j)*step((j + 1.)*7., 163.*z);
    // The dial itself: opaque, a little lighter towards the upper left.
    let face = mix(vec3(.0050, .0036, .022), vec3(.0200, .0135, .085), smoothstep(90.*z, -170.*z, p.x*.6 + p.y*.8 + r*.2));
    let sky = c;
    c = face;
    let lit = .5 - .5*dot(p/r, vec2(.6, .8));
    let gold = mix(vec3(.30, .17, .055), vec3(1., .80, .46), lit);
    let dusk = vec3(.36, .29, .78);
    // Folded into one eighth, three chords draw the whole star.
    let w8 = (turn + i.phase)*8.;
    let ang = abs(fract(w8 + .5) - .5)*.7853982;
    let e = r*vec2(cos(ang), sin(ang));
    let chord = min(abs(e.x - 62.4*z), min(abs(dot(e, vec2(.70711, .70711)) - 62.4*z), abs(dot(e, vec2(.70711, -.70711)) - 62.4*z)));
    var web = (1. - smoothstep(.15, .95, chord))*step(r, 163.*z);
    // A square star behind it, fainter, gives the second set of crossings.
    let chord2 = min(abs(e.x - 115.3*z), abs(dot(e, vec2(.70711, .70711)) - 115.3*z));
    web = max(web*.24, (1. - smoothstep(.1, .8, chord2))*step(r, 163.*z)*.11);
    c = mix(c, dusk, web);
    // Circles: the star's inner tangent, and the rim band.
    c = mix(c, dusk, (1. - smoothstep(.2, .9, abs(r - 62.4*z)))*.26);
    c = mix(c, dusk, (1. - smoothstep(.1, .8, abs(r - 58.4*z)))*.12);
    c = mix(c, vec3(.010, .007, .040), step(163.5*z, r)*.8);
    // Rim signs, ring and lozenge by turns.
    let w48 = (turn + i.phase)*48.;
    let m = vec2((fract(w48) - .5)*.1308997*r, r - 163.5*z - 6.7);
    let odd = step(.25, fract(floor(w48)*.5));
    let sign0 = mix(1. - smoothstep(.2, 1., abs(length(m) - 2.3)), 1. - smoothstep(1.5, 2.3, abs(m.x) + abs(m.y)), odd);
    c = mix(c, gold, sign0*.20);
    c = mix(c, gold, (1. - smoothstep(.2, .9, abs(r - 163.5*z)))*.24);
    c = mix(c, gold, 1. - smoothstep(.5, 1.3, abs(r - 163.5*z - 13.5)));
    // Small nodes where the star meets the circle.
    let nd = length(e - 163.5*z*vec2(.92388, .38268));
    c = mix(c, vec3(.010, .007, .040), 1. - smoothstep(3.2, 4., nd));
    c = mix(c, dusk, (1. - smoothstep(.2, 1., abs(nd - 3.4)))*.55);
    // The trails go over all of it.
    c = mix(c, sky, o);
    // A thin moon at the pole.
    let disc = 12. - r;
    let bite = 11. - length(p - vec2(4.6, -3.2));
    let moon = clamp(disc + .5, 0., 1.)*(1. - clamp(bite + .5, 0., 1.));
    c = mix(c, vec3(1., .88, .62), moon);
    // Flush cut, with the plate's own rounded corner and a gold edge.
    let cut = 6. - length(max(vec2(6.) - (i.size - s), vec2(0.)));
    c = mix(c, gold, (1. - smoothstep(.9, 1.7, cut))*.9);
    let dial = (1. - smoothstep(-.4, .4, r - 163.5*z - 14.5))*smoothstep(0., .8, cut);
    // Its shadow hugs the arc, so the plate reads as the layer below.
    let shade = .70*(1. - smoothstep(-10., 16., length(p - vec2(-1., 3.)) - 163.5*z - 14.5))*smoothstep(0., .8, cut);
    return vec4(c*dial, max(dial, shade));
}
