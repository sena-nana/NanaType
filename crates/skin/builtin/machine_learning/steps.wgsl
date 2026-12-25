// The steps of a run, scored into a meter. Static.
fn rgb(r:f32,g:f32,b:f32)->vec3<f32> { return pow(vec3(r,g,b)/255.,vec3(2.2)); }
fn effect(i:EffectInput)->vec4<f32> {
 let p=i.uv*i.size;
 return vec4(rgb(25.,28.,34.),step(fract(p.x/6.)*6.,1.2));
}
