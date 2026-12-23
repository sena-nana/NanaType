// params0.x: 0 a corner of the network over a dot grid, 1 the steps of a run
// in a meter.
fn aa(d:f32,w:f32)->f32 { return 1.-smoothstep(w-.5,w+.5,d); }
fn over(b:vec4<f32>,c:vec3<f32>,a:f32)->vec4<f32> {
 let o=a+b.a*(1.-a); return vec4((c*a+b.rgb*b.a*(1.-a))/max(o,.0001),o);
}
fn rgb(r:f32,g:f32,b:f32)->vec3<f32> { return pow(vec3(r,g,b)/255.,vec3(2.2)); }
fn effect(i:EffectInput)->vec4<f32> {
 let p=i.uv*i.size;
 if(i.params0.x>.5) {
  return vec4(rgb(25.,28.,34.),step(fract(p.x/6.)*6.,1.2));
 }
 // Plotting paper; the dots gather light toward the lower right corner, where
 // the dialogue's network is dense.
 let s=i.size; let q=(fract((p-s*.5)/14.)-.5)*14.;
 let near=max(0.,1.-length((p-s)/max(s*.8,vec2(90.))));
 let o=vec4(i.accent.rgb,near*near*.07);
 return over(o,i.accent.rgb,aa(length(q),.55+.35*near)*(.15+.22*near));
}
