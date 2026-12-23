// A satin ribbon: slow sheen across the weave, stitched near both edges.
fn aa(d:f32,w:f32)->f32 { return 1.-smoothstep(w-.5,w+.5,d); }
fn over(b:vec4<f32>,c:vec3<f32>,a:f32)->vec4<f32> {
 let o=a+b.a*(1.-a); return vec4((c*a+b.rgb*b.a*(1.-a))/max(o,.0001),o);
}
fn rgb(r:f32,g:f32,b:f32)->vec3<f32> { return pow(vec3(r,g,b)/255.,vec3(2.2)); }
fn hash(n:f32)->f32 { return fract(sin(n*91.7+3.1)*437.58); }
fn effect(i:EffectInput)->vec4<f32> {
 let p=i.uv*i.size; let h=i.size.y;
 let sheen=pow(.5+.5*sin(p.x*.085+i.uv.y*1.4),6.)*.26;
 let shade=smoothstep(.45,1.,abs(i.uv.y-.5)*2.)*.16;
 var c=over(vec4(rgb(62.,9.,21.),shade),rgb(255.,240.,232.),sheen);
 if(h>5.) {
  let e=min(p.y,h-p.y);
  let dash=aa(abs(fract(p.x/5.)-.5)*5.,1.3);
  c=over(c,rgb(255.,247.,241.),aa(abs(e-1.7),.02)*dash*.85);
 }
 return c;
}
