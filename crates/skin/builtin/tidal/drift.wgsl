fn over(d: vec4<f32>, c: vec3<f32>, k: f32) -> vec4<f32> {
    let a = k + d.a*(1. - k);
    return vec4((c*k + d.rgb*d.a*(1. - k))/max(a, .0001), a);
}
fn chance(n: f32) -> f32 {
    return fract(sin(n*12.9898)*43758.5453);
}
// 1D noise and its slope; the lattice repeats every 16 so the loop closes.
fn flow(x: f32, seed: f32) -> vec2<f32> {
    let i = floor(x);
    let f = x - i;
    let a = chance((i - 16.*floor((i)*.0625)) + seed*17.3);
    let b = chance((i + 1. - 16.*floor((i + 1.)*.0625)) + seed*17.3);
    return vec2(a + (b - a)*f*f*(3. - 2.*f) - .5, (b - a)*6.*f*(1. - f));
}
// One stroke: a quick squeeze, a slow recoil, then a pause to glide.
fn beat(x: f32) -> f32 {
    let f = fract(x);
    return smoothstep(0., .28, f)*(1. - smoothstep(.32, .84, f));
}
// A mouth arm, frilled at the edge. aa is one soft pixel in body units.
fn frill(x: f32, y: f32, seed: f32, aa: f32) -> vec2<f32> {
    let w = mix(10., 2.6, smoothstep(10., 95., y))*(1. - smoothstep(90., 165., y));
    let e = abs(x) - w*(.85 + flow(y*.13 + step(0., x)*5., seed).x*1.2);
    return vec2((1. - smoothstep(-aa, aa, e))*step(.05, w), smoothstep(-.1, .2, flow(y*.17 + x*.16, seed + 4.).x));
}
// One jellyfish. The body is 100 units wide; sc turns units into px, soft is
// the blur of distance in px, and far sinks its colour into the water.
fn jelly(at: vec2<f32>, sc: f32, lean: f32, seed: f32, soft: f32, far: f32, loop0: f32) -> vec4<f32> {
    let p = at/sc;
    let aa = soft/sc;
    let cyc = loop0*4. + seed*.37;
    let run = loop0*16. + seed;
    let c0 = beat(cyc);
    let ax = vec2(sin(lean), cos(lean));
    let v = dot(p, ax);
    let u = dot(p, vec2(ax.y, -ax.x));
    let R = 50.*(1. - .19*c0);
    let H = 41.*(1. + .17*c0);
    let y = max(v, 0.);
    let cur = flow(y*.0105 - run, seed);
    let slope = .34*cur.x + y*.0036*cur.y;
    let x = (u - y*.34*cur.x)/sqrt(1. + slope*slope);
    let water = vec3(.030, .190, .205);
    let warm = mix(vec3(.78, .40, .19), water*2.6, far);
    let pale = mix(vec3(.98, .80, .60), water*4.4, far);
    // Threads: one lookup gives all five, each with its own sway.
    let g = 19.*(1. - .34*beat(cyc - .08 - y*.0042));
    let n = clamp(floor(x/g + .5), -2., 2.);
    let sway = min(y*.2, 13.)*flow(y*.0185 - run, seed + n*3.7 + 20.).x;
    let fall = 1. - y/(150. + 70.*chance(n + seed));
    let thread = (1. - smoothstep(.2, .7 + aa, abs(x - n*g - sway)))*smoothstep(0., .5, fall)*step(.01, y);
    var o = over(vec4(0.), warm, thread*.62);
    let a = frill(x + 6., y, seed + 30., aa);
    let b = frill(x - 7. - y*.05, y, seed + 40., aa);
    o = over(o, mix(warm*.62, pale*.8, a.y), a.x*.72*step(.01, y));
    o = over(o, mix(warm*.8, pale, b.y), b.x*.78*step(.01, y));
    // The bell.
    let down = clamp((v + H)/H, 0., 1.3);
    let X = u/(R*(1. - .17*beat(cyc - .07)*smoothstep(.55, 1.05, down)));
    let up = min(v, 0.)/H;
    let lon = asin(clamp(X/sqrt(max(1. - up*up, .0009)), -1., 1.));
    let hem = 10.*sqrt(max(1. - X*X, 0.)) - 1.8*abs(cos(lon*8.)) + 1.2;
    let dome = length(vec2(X, up));
    let edge = max((dome - 1.)*H, v - hem);
    let skin = 1. - smoothstep(-aa, aa, edge);
    let ray = abs(fract(lon*2.5465 + .5) - .5)*2.;
    let rays = (1. - smoothstep(.12 + .3*down, .3 + .3*down, ray))*smoothstep(.12, .42, down);
    var col = mix(warm, warm*.42, rays*.7);
    col = mix(col, pale, .45*(1. - smoothstep(.2, .7, length(vec2(X + .15, up + .5)))));
    col = mix(col, warm*.35, .5*smoothstep(.6, 1., X*.75 + down*.42));
    o = over(o, col, skin*mix(.55, .9, smoothstep(.72, 1., dome)));
    o = over(o, pale, .7*skin*(1. - smoothstep(aa, 2.4 + aa, -edge)));
    return o;
}
fn effect(i: EffectInput) -> vec4<f32> {
    // params0.x cuts that much off the left, for boxes with room for two.
    let s = i.uv*i.size + vec2(i.params0.x, 0.);
    let t = i.phase*6.2831853;
    // The picture is cut along their lean and each strip holds one animal, so
    // five cost the same as one. xy place, z size, w how far off it is.
    let cut = s.x - s.y*.45;
    let k = step(vec4(118., 240., 320., 404.), vec4(cut));
    let id = k.x + k.y + k.z + k.w;
    var one = mix(vec4(62., 122., .19, .86), vec4(214., 130., .23, .74), k.x);
    one = mix(one, vec4(322., 46., .30, .66), k.y);
    one = mix(one, vec4(392., 88., .56, .36), k.z);
    one = mix(one, vec4(456., 50., .36, .55), k.w);
    let at = s - one.xy - 3.*vec2(sin(t + id*2.), sin(t*2. + id));
    var o = jelly(at, one.z, .44 + .05*sin(id*2.), id*3. - 8., mix(.7, 1.25, one.w), one.w, i.phase);
    o.w = o.w*(1. - one.w*.5);
    return o;
}
