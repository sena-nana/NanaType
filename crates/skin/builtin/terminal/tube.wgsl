// An amber tube. params0.x: 0 scan lines, 1 a meter set in block characters.
fn aa(d:f32,w:f32)->f32 { return 1.-smoothstep(w-.5,w+.5,d); }
fn over(b:vec4<f32>,c:vec3<f32>,a:f32)->vec4<f32> {
 let o=a+b.a*(1.-a); return vec4((c*a+b.rgb*b.a*(1.-a))/max(o,.0001),o);
}
fn rgb(r:f32,g:f32,b:f32)->vec3<f32> { return pow(vec3(r,g,b)/255.,vec3(2.2)); }
fn hash(n:f32)->f32 { return fract(sin(n*91.7+3.1)*437.58); }
fn effect(i:EffectInput)->vec4<f32> {
 let p=i.uv*i.size; let black=rgb(13.,10.,5.);
 if(i.params0.x>.5) {
  let pitch=clamp(i.size.y*.8,5.,8.);
  return vec4(black,step(fract(p.x/pitch)*pitch,1.2));
 }
 return vec4(vec3(0.),step(fract(p.y/3.),.34)*.3);
}
