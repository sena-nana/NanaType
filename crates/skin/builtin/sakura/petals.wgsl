// Notched petals drifting along a meter.
fn aa(d:f32,w:f32)->f32 { return 1.-smoothstep(w-.5,w+.5,d); }
fn over(b:vec4<f32>,c:vec3<f32>,a:f32)->vec4<f32> {
 let o=a+b.a*(1.-a); return vec4((c*a+b.rgb*b.a*(1.-a))/max(o,.0001),o);
}
fn rgb(r:f32,g:f32,b:f32)->vec3<f32> { return pow(vec3(r,g,b)/255.,vec3(2.2)); }
fn hash(n:f32)->f32 { return fract(sin(n*91.7+3.1)*437.58); }
fn effect(i:EffectInput)->vec4<f32> {
 let p=i.uv*i.size; let h=i.size.y;
 let light=(1.-smoothstep(.05,.5,i.uv.y))*.2;
 if(h<5.) { return vec4(vec3(1.),light); }
 let cell=floor(p.x/19.); let k=hash(cell);
 let a=k*6.283; let c=vec2((cell+.35+.3*k)*19.,h*mix(.4,.6,hash(cell+9.)));
 let d=p-c; let q=vec2(cos(a)*d.x+sin(a)*d.y,-sin(a)*d.x+cos(a)*d.y)/(h*.34);
 let body=length(vec2(q.x*.95,q.y*1.55));
 let notch=length(q-vec2(1.12,0.));
 let petal=aa((body-.92)*h*.34,0.)*(1.-aa((notch-.34)*h*.34,0.));
 return over(vec4(vec3(1.),light),vec3(1.),petal*.72);
}
