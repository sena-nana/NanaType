// Gloss on a jelly bar: one long highlight broken near the end.
fn aa(d:f32,w:f32)->f32 { return 1.-smoothstep(w-.5,w+.5,d); }
fn over(b:vec4<f32>,c:vec3<f32>,a:f32)->vec4<f32> {
 let o=a+b.a*(1.-a); return vec4((c*a+b.rgb*b.a*(1.-a))/max(o,.0001),o);
}
fn rgb(r:f32,g:f32,b:f32)->vec3<f32> { return pow(vec3(r,g,b)/255.,vec3(2.2)); }
fn hash(n:f32)->f32 { return fract(sin(n*91.7+3.1)*437.58); }
fn effect(i:EffectInput)->vec4<f32> {
 let p=i.uv*i.size; let h=i.size.y;
 let x=min(p.x,i.size.x-p.x)-h*.6;
 let broken=1.-aa(abs(p.x-h*2.6),h*.22);
 let shine=aa(abs(p.y-h*.3),h*.1)*smoothstep(0.,1.5,x)*broken;
 let shade=smoothstep(.62,1.,i.uv.y)*.13;
 return over(vec4(rgb(122.,46.,89.),shade),vec3(1.),shine*.8);
}
