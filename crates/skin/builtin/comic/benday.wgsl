// Ben-Day dots on a staggered screen, heavier towards the lower edge.
fn aa(d:f32,w:f32)->f32 { return 1.-smoothstep(w-.5,w+.5,d); }
fn over(b:vec4<f32>,c:vec3<f32>,a:f32)->vec4<f32> {
 let o=a+b.a*(1.-a); return vec4((c*a+b.rgb*b.a*(1.-a))/max(o,.0001),o);
}
fn rgb(r:f32,g:f32,b:f32)->vec3<f32> { return pow(vec3(r,g,b)/255.,vec3(2.2)); }
fn hash(n:f32)->f32 { return fract(sin(n*91.7+3.1)*437.58); }
fn effect(i:EffectInput)->vec4<f32> {
 let p=i.uv*i.size; let h=i.size.y;
 let pitch=clamp(h*.62,3.,6.);
 let row=floor(p.y/pitch);
 let q=vec2(p.x/pitch+.5*(row-2.*floor(row*.5)),p.y/pitch);
 let d=length(fract(q)-.5)*pitch;
 return vec4(rgb(17.,17.,17.),aa(d,mix(.15,.36,i.uv.y)*pitch)*.5);
}
