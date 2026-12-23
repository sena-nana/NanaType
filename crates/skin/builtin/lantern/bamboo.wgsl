// Lacquer and bamboo. params0.x: 0 gilt lozenges on the lacquered rim of a
// board, 1 the ribs of a lantern along a meter.
fn aa(d:f32,w:f32)->f32 { return 1.-smoothstep(w-.5,w+.5,d); }
// Straight alpha over what is already in "b".
fn over(b:vec4<f32>,c:vec3<f32>,a:f32)->vec4<f32> {
 let o=a+b.a*(1.-a); return vec4((c*a+b.rgb*b.a*(1.-a))/max(o,.0001),o);
}
fn rgb(r:f32,g:f32,b:f32)->vec3<f32> { return pow(vec3(r,g,b)/255.,vec3(2.2)); }
// Distance in from the nearest edge, and the run along that edge.
fn edge(p:vec2<f32>,s:vec2<f32>)->vec2<f32> {
 let q=min(p,s-p);
 return select(vec2(q.x,p.y-s.y*.5),vec2(q.y,p.x-s.x*.5),q.y<q.x);
}
fn effect(i:EffectInput)->vec4<f32> {
 let p=i.uv*i.size;
 if(i.params0.x>.5) {
  let h=i.size.y; let pitch=clamp(h*1.1,7.,11.);
  let x=abs(fract(p.x/pitch)-.5)*pitch;
  let rib=aa(pitch*.5-x,.4);
  let belly=(1.-x/(pitch*.5))*(1.-abs(i.uv.y-.42)*1.9);
  return over(vec4(rgb(255.,214.,150.),clamp(belly,0.,1.)*.3),rgb(34.,14.,10.),rib*.72);
 }
 let e=edge(p,i.size); let q=min(p,i.size-p);
 let open=smoothstep(9.,11.,max(q.x,q.y));
 let x=abs(fract(e.y/9.+.5)-.5)*9.; let y=abs(e.x-3.4);
 let lozenge=aa(abs(x*.62+y-1.7),.28);
 let bead=aa(length(vec2(4.5-x,y)),.5);
 return vec4(rgb(232.,186.,98.),max(lozenge*.9,bead*.8)*open);
}
