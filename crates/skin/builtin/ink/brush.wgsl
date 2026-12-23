// Flying white: the paper shows through a dry stroke, more as it travels.
fn aa(d:f32,w:f32)->f32 { return 1.-smoothstep(w-.5,w+.5,d); }
fn over(b:vec4<f32>,c:vec3<f32>,a:f32)->vec4<f32> {
 let o=a+b.a*(1.-a); return vec4((c*a+b.rgb*b.a*(1.-a))/max(o,.0001),o);
}
fn rgb(r:f32,g:f32,b:f32)->vec3<f32> { return pow(vec3(r,g,b)/255.,vec3(2.2)); }
fn hash(n:f32)->f32 { return fract(sin(n*91.7+3.1)*437.58); }
fn soft(x:f32)->f32 { let i=floor(x); let f=fract(x); return mix(hash(i),hash(i+1.),f*f*(3.-2.*f)); }
fn effect(i:EffectInput)->vec4<f32> {
 let p=i.uv*i.size; let h=i.size.y; let paper=rgb(251.,250.,246.);
 let row=floor(p.y/.8);
 let hair=soft(p.x*.055+row*17.3)*.65+soft(p.x*.19+row*5.1)*.35;
 let dry=smoothstep(.02,1.,i.uv.x);
 let white=smoothstep(.74-.24*dry,.86-.2*dry,hair);
 let top=(soft(p.x*.11)*.55+soft(p.x*.45)*.25)*h*.2;
 let low=(soft(p.x*.09+50.)*.55+soft(p.x*.5+20.)*.25)*h*.2;
 let edge=max(1.-smoothstep(top-.4,top+.4,p.y),smoothstep(h-low-.4,h-low+.4,p.y));
 return vec4(paper,max(white*.85,edge*step(5.,h)));
}
