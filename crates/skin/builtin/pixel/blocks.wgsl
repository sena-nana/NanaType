// Square blocks on a two-pixel grid, lit along the top row.
fn aa(d:f32,w:f32)->f32 { return 1.-smoothstep(w-.5,w+.5,d); }
fn over(b:vec4<f32>,c:vec3<f32>,a:f32)->vec4<f32> {
 let o=a+b.a*(1.-a); return vec4((c*a+b.rgb*b.a*(1.-a))/max(o,.0001),o);
}
fn rgb(r:f32,g:f32,b:f32)->vec3<f32> { return pow(vec3(r,g,b)/255.,vec3(2.2)); }
fn hash(n:f32)->f32 { return fract(sin(n*91.7+3.1)*437.58); }
fn effect(i:EffectInput)->vec4<f32> {
 let p=floor(i.uv*i.size); let h=i.size.y;
 let pitch=max(floor(h*.8),4.)+2.;
 let gap=step(pitch-2.,p.x-floor(p.x/pitch)*pitch);
 let lit=step(p.y,1.)*step(5.,h)*.28;
 return over(vec4(rgb(196.,215.,60.),lit),rgb(155.,188.,15.),gap);
}
