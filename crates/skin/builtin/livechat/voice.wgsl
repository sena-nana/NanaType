// A voice note: gaps in the card colour leave bars of uneven height.
fn aa(d:f32,w:f32)->f32 { return 1.-smoothstep(w-.5,w+.5,d); }
fn over(b:vec4<f32>,c:vec3<f32>,a:f32)->vec4<f32> {
 let o=a+b.a*(1.-a); return vec4((c*a+b.rgb*b.a*(1.-a))/max(o,.0001),o);
}
fn rgb(r:f32,g:f32,b:f32)->vec3<f32> { return pow(vec3(r,g,b)/255.,vec3(2.2)); }
fn hash(n:f32)->f32 { return fract(sin(n*91.7+3.1)*437.58); }
fn effect(i:EffectInput)->vec4<f32> {
 let p=i.uv*i.size; let h=i.size.y; let paper=vec3(1.);
 if(h<5.) { return vec4(paper,0.); }
 let cell=floor(p.x/5.); let x=(fract(p.x/5.)-.5)*5.;
 let tall=mix(.3,1.,hash(cell))*mix(.75,1.,hash(floor(cell/4.)+40.))*h*.5;
 let q=vec2(abs(x)-.35,max(abs(p.y-h*.5)-tall+1.2,0.));
 let bar=aa(length(max(q,vec2(0.))),1.15);
 return vec4(paper,1.-bar);
}
