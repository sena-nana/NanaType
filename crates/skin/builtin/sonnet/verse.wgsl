// Fourteen lines: three quatrains and a couplet, parted by wider gaps.
// Each is pressed leaf: crinkled, one sheet lighter than the next, lit from above.
fn aa(d:f32,w:f32)->f32 { return 1.-smoothstep(w-.5,w+.5,d); }
fn over(b:vec4<f32>,c:vec3<f32>,a:f32)->vec4<f32> {
 let o=a+b.a*(1.-a); return vec4((c*a+b.rgb*b.a*(1.-a))/max(o,.0001),o);
}
fn rgb(r:f32,g:f32,b:f32)->vec3<f32> { return pow(vec3(r,g,b)/255.,vec3(2.2)); }
fn hash(p:vec2<f32>)->f32 {
 var q=fract(p*vec2(.1031,.1030)); q+=dot(q,q.yx+33.33); return fract((q.x+q.y)*q.x);
}
fn noise(p:vec2<f32>)->f32 {
 let i=floor(p); let f=p-i; let u=f*f*(3.-2.*f);
 return mix(mix(hash(i),hash(i+vec2(1.,0.)),u.x),mix(hash(i+vec2(0.,1.)),hash(i+vec2(1.,1.)),u.x),u.y);
}
fn effect(i:EffectInput)->vec4<f32> {
 let p=i.uv*i.size; let page=rgb(41.,38.,43.);
 let n=i.uv.x*14.; let k=round(n); let d=abs(n-k)*i.size.x/14.;
 let inside=step(.5,k)*step(k,13.5);
 let stanza=max(max(aa(abs(k-4.),.0),aa(abs(k-8.),.0)),aa(abs(k-12.),.0));
 let sheet=hash(vec2(floor(n),7.))-.5;
 let crinkle=noise(mat2x2(.13,.10,-.19,.46)*p)-.5; let grain=noise(p*vec2(.9,1.2))-.5;
 let v=.30-i.uv.y*.62+.30*sheet+.85*crinkle+.30*grain;
 let leaf=vec4(mix(rgb(58.,30.,12.),rgb(255.,226.,160.),step(0.,v)),max(v*.36,-v*.72));
 return over(leaf,page,aa(d,mix(.55,2.4,step(.5,stanza)))*inside);
}
