// The rose window's glass: eight petals around an amber boss. Light walks round
// the petals once per 16s loop, and all of it lifts as a line starts. The only
// moving part of the skin; its outline never changes.
fn aa(d: f32) -> f32 { return 1. - smoothstep(-.65, .65, d); }
fn effect(i: EffectInput) -> vec4<f32> {
    // Drawn 44 units across at any size; k turns units into pixels.
    let k = i.size.x/44.; let u = (i.uv - .5)*44.; let r = length(u);
    let a = atan2(u.y, u.x)*1.2732395;
    let n = round(a); let turn = n*.7853982;
    let axis = vec2(cos(turn), sin(turn));
    // A petal: a sector between two spokes, rounded off at the rim.
    let along = dot(u, axis); let off = abs(dot(u, vec2(-axis.y, axis.x)));
    let spoke = off*.92388 - along*.38268;
    let pd = max(max(spoke + .7, 8.1 - r), length(vec2(max(along - 13.6, 0.), off)) - 6.7);
    let boss = r - 6.6;
    let ruby = fract(n*.5) > .25;
    let glow = .86 + .24*cos(i.phase*6.2831853 - turn) + .40*exp(-i.line_age*2.5);
    var glass = select(vec3(.030, .090, .46), vec3(.50, .015, .080), ruby);
    glass *= mix(.55, 1.25, smoothstep(0., 4., -pd))*glow;
    let core = mix(vec3(.72, .32, .035), vec3(.03, .30, .16), aa((r - 2.2)*k));
    glass = mix(glass, core*mix(.6, 1.35, smoothstep(0., 4., -boss)), aa(boss*k));
    let d = min(pd, boss);
    let edge = 1. - smoothstep(.25, 1.1, min(abs(pd), abs(boss))*k);
    var c = mix(vec3(.0065, .0033, .0078), glass, aa(d*k)*(1. - edge));
    // A still reflection on the upper left of the pane.
    c += vec3(.13, .13, .15)*(1. - smoothstep(3., 14., length(u + vec2(8., 11.))));
    return vec4(c, aa((r - 21.4)*k));
}
