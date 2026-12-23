// Pinnae of a fern along a meter: paired leaflets leaning towards the tip.
fn aa(d:f32,w:f32)->f32 { return 1.-smoothstep(w-.5,w+.5,d); }
// Straight alpha over what is already in "b".
fn over(b:vec4<f32>,c:vec3<f32>,a:f32)->vec4<f32> {
 let o=a+b.a*(1.-a); return vec4((c*a+b.rgb*b.a*(1.-a))/max(o,.0001),o);
}
fn rgb(r:f32,g:f32,b:f32)->vec3<f32> { return pow(vec3(r,g,b)/255.,vec3(2.2)); }
fn effect(i:EffectInput)->vec4<f32> {
 let p=i.uv*i.size; let h=i.size.y;
 let v=abs(i.uv.y-.5)*2.;
 let pitch=max(h*.72,5.);
 let x=fract((p.x+v*h*.42)/pitch)-.5;
 let gap=aa(abs(x)*pitch,.45)*smoothstep(.12,.3,v);
 let rib=aa(abs(p.y-h*.5),.3)*step(5.,h);
 let light=(1.-smoothstep(.0,.5,i.uv.y))*.16;
 return over(vec4(1.,1.,1.,light),rgb(238.,240.,226.),max(gap*.62,rib*.7));
}
