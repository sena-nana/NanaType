// Lays a drawn prop out at any size. The ends keep their drawn proportions and
// only the plain middle grows, or repeats where it carries a pattern.
// params0: left, top, right and bottom ends in drawing units. params1.xy: size
// of the drawing. params1.z: pattern period along x. params1.w: 1 a string of
// lanterns over a meter, drawn over the meter's own colours; 2 bamboo, stained
// dark enough to read on; 3 an envelope whose flap is folded shallow, above
// the first line of text.
fn axis(x:f32,len:f32,full:f32,a:f32,b:f32)->f32 {
 let k=min(len/max(a+b,1.),1.);
 if(x<a*k) { return x/k; }
 if(x>len-b*k) { return full-(len-x)/k; }
 return a+(x-a*k)/max(len-(a+b)*k,.001)*(full-a-b);
}
fn place(p:vec2<f32>,s:vec2<f32>,e:vec4<f32>,m:vec4<f32>)->vec2<f32> {
 var q=vec2(axis(p.x,s.x,m.x,e.x,e.z),axis(p.y,s.y,m.y,e.y,e.w));
 let mid=s.x-e.x-e.z;
 if(m.z>0. && p.x>e.x && p.x<s.x-e.z && mid>m.z) {
  q.x=e.x+fract((p.x-e.x)/mid*round(mid/m.z))*m.z;
 }
 return q/m.xy;
}
// Four taps weighted by alpha, so a small window neither shimmers nor fringes.
fn tap(uv:vec2<f32>,d:vec2<f32>)->vec4<f32> {
 let a=sample0(uv+d*vec2(-.25,-.25)); let b=sample0(uv+d*vec2(.25,-.25));
 let c=sample0(uv+d*vec2(-.25,.25)); let e=sample0(uv+d*vec2(.25,.25));
 let w=a.a+b.a+c.a+e.a;
 return vec4((a.rgb*a.a+b.rgb*b.a+c.rgb*c.a+e.rgb*e.a)/max(w,.0001),w*.25);
}
fn effect(i:EffectInput)->vec4<f32> {
 var p=i.uv*i.size; var s=i.size; let m=i.params1;
 if(m.w>.5 && m.w<1.5) {
  let wall=pow((vec3(36.,20.,15.)/255.+.055)/1.055,vec3(2.4));
  let cell=i.size.x/10.; let x=(fract(p.x/cell)-.5)*cell;
  let k=min(cell*.94/m.x,i.size.y/m.y);
  let q=vec2(x/(m.x*k)+.5,p.y/(m.y*k));
  let inside=step(0.,q.x)*step(q.x,1.)*step(q.y,1.);
  let d=1./(m.xy*k);
  let bulb=sample1(q).a*inside;
  let art=tap(q,d)*vec4(1.,1.,1.,inside);
  let sag=1.1+2.*(1.-pow(abs(x)/cell*2.,2.));
  let rope=(1.-smoothstep(.2,1.1,abs(p.y-sag)))*(1.-art.a);
  let base=mix(wall,pow(vec3(201.,148.,72.)/255.,vec3(2.2)),rope);
  let o=art.a+(1.-bulb)*(1.-art.a);
  return vec4((art.rgb*art.a+base*(1.-bulb)*(1.-art.a))/max(o,.0001),o);
 }
 if(m.w>2.5) { p.y+=min(p.y,26.)*.6923; s.y+=18.; }
 let art=tap(place(p,s,i.params0,m),1./m.xy);
 let bamboo=m.w>1.5 && m.w<2.5;
 return vec4(select(art.rgb,art.rgb*vec3(.46,.42,.40),bamboo),art.a);
}
