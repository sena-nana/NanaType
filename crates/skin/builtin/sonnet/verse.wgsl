// Fourteen lines: three quatrains and a couplet, parted by wider gaps.
fn aa(d:f32,w:f32)->f32 { return 1.-smoothstep(w-.5,w+.5,d); }
fn over(b:vec4<f32>,c:vec3<f32>,a:f32)->vec4<f32> {
 let o=a+b.a*(1.-a); return vec4((c*a+b.rgb*b.a*(1.-a))/max(o,.0001),o);
}
fn rgb(r:f32,g:f32,b:f32)->vec3<f32> { return pow(vec3(r,g,b)/255.,vec3(2.2)); }
fn hash(n:f32)->f32 { return fract(sin(n*91.7+3.1)*437.58); }
fn effect(i:EffectInput)->vec4<f32> {
 let p=i.uv*i.size; let page=rgb(41.,38.,43.);
 let n=i.uv.x*14.; let k=round(n); let d=abs(n-k)*i.size.x/14.;
 let inside=step(.5,k)*step(k,13.5);
 let stanza=max(max(aa(abs(k-4.),.0),aa(abs(k-8.),.0)),aa(abs(k-12.),.0));
 let light=(1.-smoothstep(0.,.5,i.uv.y))*.12;
 return over(vec4(vec3(1.),light),page,aa(d,mix(.55,2.4,step(.5,stanza)))*inside);
}
