// Wax crayon. params0.x: 0 four coloured sides around a page, 1 the scribbled
// surface of a meter.
fn aa(d:f32,w:f32)->f32 { return 1.-smoothstep(w-.5,w+.5,d); }
fn over(b:vec4<f32>,c:vec3<f32>,a:f32)->vec4<f32> {
 let o=a+b.a*(1.-a); return vec4((c*a+b.rgb*b.a*(1.-a))/max(o,.0001),o);
}
fn rgb(r:f32,g:f32,b:f32)->vec3<f32> { return pow(vec3(r,g,b)/255.,vec3(2.2)); }
fn hash(n:f32)->f32 { return fract(sin(n*91.7+3.1)*437.58); }
fn grain(p:vec2<f32>)->f32 {
 let q=floor(p*1.4); return fract(sin(dot(q,vec2(127.1,311.7)))*43758.5453);
}
fn wave(x:f32)->f32 { return sin(x*.11)*.7+sin(x*.043+2.)*.6; }
fn effect(i:EffectInput)->vec4<f32> {
 let p=i.uv*i.size; let s=i.size;
 if(i.params0.x>.5) {
  let g=grain(p);
  let scribble=aa(abs(fract((p.x+p.y*.9)/4.6)-.5)*4.6*.74,.15);
  return vec4(rgb(255.,251.,239.),max(step(.8,g)*.55,scribble*.38));
 }
 let l=abs(p.x-5.-wave(p.y)*.5); let r=abs(s.x-p.x-5.-wave(p.y+70.)*.5);
 let t=abs(p.y-5.-wave(p.x+31.)*.5); let b=abs(s.y-p.y-5.-wave(p.x+140.)*.5);
 let inx=smoothstep(4.,8.,min(p.x,s.x-p.x)); let iny=smoothstep(4.,8.,min(p.y,s.y-p.y));
 let wt=aa(t,1.4)*inx; let wb=aa(b,1.4)*inx; let wl=aa(l,1.4)*iny; let wr=aa(r,1.4)*iny;
 var c=vec4(rgb(232.,176.,86.),wt);
 c=over(c,rgb(217.,125.,104.),wb);
 c=over(c,rgb(122.,162.,196.),wl);
 c=over(c,rgb(138.,170.,120.),wr);
 return vec4(c.rgb,c.a*mix(.3,.95,step(.3,grain(p))));
}
