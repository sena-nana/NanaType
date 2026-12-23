// Copperplate hatching; the lines swell towards the shaded lower edge.
fn aa(d:f32,w:f32)->f32 { return 1.-smoothstep(w-.5,w+.5,d); }
fn over(b:vec4<f32>,c:vec3<f32>,a:f32)->vec4<f32> {
 let o=a+b.a*(1.-a); return vec4((c*a+b.rgb*b.a*(1.-a))/max(o,.0001),o);
}
fn rgb(r:f32,g:f32,b:f32)->vec3<f32> { return pow(vec3(r,g,b)/255.,vec3(2.2)); }
fn hash(n:f32)->f32 { return fract(sin(n*91.7+3.1)*437.58); }
fn effect(i:EffectInput)->vec4<f32> {
 let p=i.uv*i.size; let h=i.size.y;
 let d=abs(fract((p.x-p.y*1.1+.35*sin(p.x*.09))/3.6)-.5)*3.6*.67;
 let ink=aa(d,mix(.02,.62,smoothstep(0.,1.,i.uv.y)));
 return vec4(rgb(58.,32.,16.),ink*select(.42,.26,h<5.));
}
