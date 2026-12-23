// Diagonal soda stripes. params0.x: 0 the wrapper around a board, 1 the
// straw of a meter.
fn aa(d:f32,w:f32)->f32 { return 1.-smoothstep(w-.5,w+.5,d); }
// Straight alpha over what is already in "b".
fn over(b:vec4<f32>,c:vec3<f32>,a:f32)->vec4<f32> {
 let o=a+b.a*(1.-a); return vec4((c*a+b.rgb*b.a*(1.-a))/max(o,.0001),o);
}
fn rgb(r:f32,g:f32,b:f32)->vec3<f32> { return pow(vec3(r,g,b)/255.,vec3(2.2)); }
fn band(p:vec2<f32>,pitch:f32,w:f32)->f32 {
 return aa(abs(fract((p.x+p.y)/pitch)-.5)*pitch*.707,w);
}
fn effect(i:EffectInput)->vec4<f32> {
 let p=i.uv*i.size; let white=rgb(255.,253.,242.);
 if(i.params0.x>.5) {
  let h=i.size.y;
  let light=(1.-smoothstep(.1,.42,i.uv.y))*.3;
  return vec4(white,max(band(p,max(h*1.5,9.),max(h*.22,1.1))*.5,light));
 }
 let q=min(p,i.size-p); let r=9.;
 let c=max(vec2(r)-q,vec2(0.));
 let inset=select(min(q.x,q.y),r-length(c),q.x<r&&q.y<r);
 let ring=(1.-smoothstep(4.5,5.5,inset))*smoothstep(.6,1.4,inset);
 return vec4(white,band(p,10.,1.7)*ring*.8);
}
