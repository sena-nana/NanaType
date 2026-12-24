// The goal as soda drawn up a striped straw. Static between steps.
fn lin(c: vec3<f32>) -> vec3<f32> { return pow(c/255., vec3(2.2)); }
fn aa(d: f32) -> f32 { return 1. - smoothstep(-.6, .6, d); }
fn hash(n: f32) -> f32 { return fract(sin(n*91.7 + 3.1)*437.58); }
fn effect(i: EffectInput) -> vec4<f32> {
    let p = i.uv*i.size; let s = i.size; let r = s.y*.5;
    let d = length(vec2(max(abs(p.x - s.x*.5) - s.x*.5 + r, 0.), p.y - r)) - r;
    let twill = abs(fract((p.x + p.y*.5)/20.) - .5)*20.;
    var c = mix(lin(vec3(255., 253., 242.)), lin(vec3(124., 196., 174.)), aa(twill - 4.5)*.42);
    // The juice, its rounded front and a few bubbles.
    let front = i.progress*s.x - 4. + 4.*sqrt(max(1. - (i.uv.y*2. - 1.)*(i.uv.y*2. - 1.), 0.));
    let wet = aa(p.x - front)*step(.001, i.progress);
    let cell = floor(p.x/13.); let b = vec2((cell + .25 + .5*hash(cell))*13., s.y*(.3 + .45*hash(cell + 7.)));
    var juice = mix(lin(vec3(255., 201., 72.)), lin(vec3(255., 158., 44.)), i.uv.y);
    juice = mix(juice, vec3(1.), aa(length(p - b) - 1. - 1.3*hash(cell + 3.))*.7);
    c = mix(c, juice, wet);
    c = mix(c, vec3(1.), (1. - smoothstep(.12, .42, abs(i.uv.y - .22)*2.))*.38);
    c = mix(c, lin(vec3(93., 181., 155.)), aa(abs(d + .9) - .7));
    return vec4(c, aa(d));
}
