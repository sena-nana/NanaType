// Lead came over a glass meter: a lozenge lattice as tall as the bar, or
// plain cross bars once the bar is too thin to read a lattice.
fn effect(i:EffectInput)->vec4<f32> {
 let p=i.uv*i.size; let h=i.size.y;
 let w=h*1.25;
 let tri=abs(fract(p.x/(2.*w))*2.-1.);
 let slope=h/sqrt(h*h+w*w)*w;
 let lattice=min(abs(tri-i.uv.y),abs(tri-(1.-i.uv.y)))*slope;
 let bars=abs(fract(p.x/14.)-.5)*14.;
 let thin=h<6.;
 let d=select(lattice,bars,thin);
 let lead=(1.-smoothstep(.35,1.05,d))*select(.8,.7,thin);
 // Daylight on the upper bevel of the glass, shade along the lower edge.
 let light=(1.-smoothstep(.08,.42,i.uv.y))*.2;
 let shade=smoothstep(.6,1.,i.uv.y)*.24;
 let ink=vec3(.0065,.0033,.0078);
 let glass=select(ink,vec3(1.,.86,.9),light>shade);
 let a=max(lead,max(light,shade));
 return vec4(mix(glass,ink,lead/max(a,.001)),a);
}
