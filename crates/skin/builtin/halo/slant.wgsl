// Slanted cuts across a meter, one every twelve pixels.
fn aa(d:f32,w:f32)->f32 { return 1.-smoothstep(w-.5,w+.5,d); }
fn over(b:vec4<f32>,c:vec3<f32>,a:f32)->vec4<f32> {
 let o=a+b.a*(1.-a); return vec4((c*a+b.rgb*b.a*(1.-a))/max(o,.0001),o);
}
fn rgb(r:f32,g:f32,b:f32)->vec3<f32> { return pow(vec3(r,g,b)/255.,vec3(2.2)); }
fn hash(n:f32)->f32 { return fract(sin(n*91.7+3.1)*437.58); }
fn effect(i:EffectInput)->vec4<f32> {
 let p=i.uv*i.size; let h=i.size.y;
 let d=abs(fract((p.x+p.y*.55)/12.)-.5)*12.*.876;
 let light=(1.-smoothstep(.05,.5,i.uv.y))*.24;
 return over(vec4(1.,1.,1.,light),vec3(1.),aa(d,min(h*.09,.8))*.9);
}
