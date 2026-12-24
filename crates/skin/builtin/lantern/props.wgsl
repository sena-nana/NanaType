// Ten lanterns on one gilt line over a meter, whose own colours light them.
// params1.xy: size of the drawing.
// Four taps weighted by alpha, so a small window neither shimmers nor fringes.
fn tap(uv:vec2<f32>,d:vec2<f32>)->vec4<f32> {
 let a=sample0(uv+d*vec2(-.25,-.25)); let b=sample0(uv+d*vec2(.25,-.25));
 let c=sample0(uv+d*vec2(-.25,.25)); let e=sample0(uv+d*vec2(.25,.25));
 let w=a.a+b.a+c.a+e.a;
 return vec4((a.rgb*a.a+b.rgb*b.a+c.rgb*c.a+e.rgb*e.a)/max(w,.0001),w*.25);
}
fn effect(i:EffectInput)->vec4<f32> {
 let p=i.uv*i.size; let m=i.params1;
 let wall=pow((vec3(36.,20.,15.)/255.+.055)/1.055,vec3(2.4));
 let cell=i.size.x/10.; let x=(fract(p.x/cell)-.5)*cell;
 let k=min(cell*.94/m.x,i.size.y/m.y);
 let q=vec2(x/(m.x*k)+.5,p.y/(m.y*k));
 let inside=step(0.,q.x)*step(q.x,1.)*step(q.y,1.);
 let d=1./(m.xy*k);
 let bulb=sample1(q).a*inside;
 let art=tap(q,d)*vec4(1.,1.,1.,inside);
 let rope=(1.-smoothstep(.2,1.1,abs(p.y-1.1)))*(1.-art.a);
 let base=mix(wall,pow(vec3(201.,148.,72.)/255.,vec3(2.2)),rope);
 let o=art.a+(1.-bulb)*(1.-art.a);
 return vec4((art.rgb*art.a+base*(1.-bulb)*(1.-art.a))/max(o,.0001),o);
}
