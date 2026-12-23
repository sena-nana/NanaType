// Engraved graduations of an astrolabe. params0.x: 0 the limb around a
// board, 1 the rule of a meter.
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
fn mark(x:f32,step:f32,w:f32)->f32 { return aa(abs(fract(x/step+.5)-.5)*step,w); }
fn effect(i:EffectInput)->vec4<f32> {
 let p=i.uv*i.size; let gold=rgb(231.,204.,148.);
 if(i.params0.x>.5) {
  let night=rgb(20.,14.,44.); let h=i.size.y;
  let low=smoothstep(h*.52,h*.52+.6,p.y);
  var a=mark(p.x,8.,.3)*low*.6;
  a=max(a,mark(p.x,40.,.4)*.75);
  let shine=(1.-smoothstep(.1,.4,i.uv.y))*.22;
  return over(vec4(gold,shine),night,a);
 }
 let e=edge(p,i.size); let q=min(p,i.size-p);
 // The corners stay clear: ticks of two edges would cross there.
 let open=smoothstep(12.,15.,max(q.x,q.y));
 let minor=mark(e.y,5.,.25)*(1.-smoothstep(4.2,4.8,e.x))*.5;
 let major=mark(e.y,25.,.35)*(1.-smoothstep(5.6,6.2,e.x))*.95;
 return vec4(gold,max(minor,major)*smoothstep(1.6,2.2,e.x)*open);
}
