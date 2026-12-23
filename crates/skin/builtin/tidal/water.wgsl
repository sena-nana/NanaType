// Water behind glass. params0.x: 0 the waterline of a tank, 1 a meter with
// bubbles rising through it.
fn aa(d:f32,w:f32)->f32 { return 1.-smoothstep(w-.5,w+.5,d); }
// Straight alpha over what is already in "b".
fn over(b:vec4<f32>,c:vec3<f32>,a:f32)->vec4<f32> {
 let o=a+b.a*(1.-a); return vec4((c*a+b.rgb*b.a*(1.-a))/max(o,.0001),o);
}
fn rgb(r:f32,g:f32,b:f32)->vec3<f32> { return pow(vec3(r,g,b)/255.,vec3(2.2)); }
fn effect(i:EffectInput)->vec4<f32> {
 let p=i.uv*i.size; let foam=rgb(214.,250.,245.);
 if(i.params0.x>.5) {
  let h=i.size.y;
  var a=(1.-smoothstep(.12,.36,i.uv.y))*.34;
  a=max(a,smoothstep(.82,1.,i.uv.y)*.12);
  if(h>5.) {
   let cell=floor(p.x/11.); let k=fract(sin(cell*91.7+3.1)*437.58);
   let r=h*mix(.1,.2,k);
   let c=vec2((cell+.3+.4*fract(k*7.3))*11.,h*mix(.36,.7,fract(k*3.7)));
   let d=length(p-c);
   a=max(a,aa(abs(d-r),.25)*.75*step(.25,k));
  }
  return vec4(foam,a);
 }
 let y=5.+1.3*sin(p.x*.105)+.6*sin(p.x*.049+1.7);
 let side=smoothstep(1.,3.,min(p.x,i.size.x-p.x));
 let line=aa(abs(p.y-y),.55)*.95;
 let air=(1.-smoothstep(y-.5,y+.5,p.y))*.16;
 let glow=exp(-max(p.y-y,0.)*.16)*step(y,p.y)*.17;
 // Shafts lean away from the light and dissolve on the way down, as in the
 // dialogue's tank.
 let u=p.x-p.y*.55;
 let beam=.5+.27*sin(u*.031)+.23*sin(u*.073+1.9);
 let shaft=smoothstep(.35,1.,beam)*exp(-max(p.y-y,0.)*.017)*step(y,p.y)*.11;
 let o=over(vec4(i.accent.rgb,shaft),foam,max(line,max(air,glow)));
 return vec4(o.rgb,o.a*side);
}
