// A gauge drawn in whole steps: bright upper half, dark lower edge, tenths.
fn aa(d:f32,w:f32)->f32 { return 1.-smoothstep(w-.5,w+.5,d); }
fn over(b:vec4<f32>,c:vec3<f32>,a:f32)->vec4<f32> {
 let o=a+b.a*(1.-a); return vec4((c*a+b.rgb*b.a*(1.-a))/max(o,.0001),o);
}
fn rgb(r:f32,g:f32,b:f32)->vec3<f32> { return pow(vec3(r,g,b)/255.,vec3(2.2)); }
fn hash(n:f32)->f32 { return fract(sin(n*91.7+3.1)*437.58); }
fn effect(i:EffectInput)->vec4<f32> {
 let p=i.uv*i.size; let h=i.size.y;
 let top=step(p.y,h*.45)*.3; let low=step(h*.78,p.y)*.24;
 let n=i.uv.x*10.; let k=round(n);
 let tenth=step(abs(n-k)*i.size.x/10.,.5)*step(.5,k)*step(k,9.5)*.45;
 return over(vec4(select(vec3(1.),rgb(5.,10.,51.),low>top),max(top,low)),rgb(5.,10.,51.),tenth);
}
