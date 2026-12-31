pub const COMMON: &str = r#"#version 330 core
precision highp float;
"#;

// Every solid is built from "corner + normal" meshes, so bevels stay round whatever the size.
pub const VS: &str = r#"
layout(location=0) in vec3 corner;
layout(location=1) in vec3 normal;
layout(location=2) in vec4 m0; layout(location=3) in vec4 m1; layout(location=4) in vec4 m2;
layout(location=5) in vec4 half_r;   // half extents, bevel radius
layout(location=6) in vec4 color;
layout(location=7) in vec4 mat;      // roughness, metallic, emissive, kind
uniform mat4 vp;
out vec3 wpos; out vec3 nrm; out vec3 lpos; out vec3 lnrm; flat out vec3 lhalf; flat out vec4 col; flat out vec4 mt; flat out vec3 ctr;
void main(){
  float r = min(half_r.w, min(half_r.x, min(half_r.y, half_r.z)));
  vec3 p = corner*(half_r.xyz - r) + normal*r;
  vec4 h = vec4(p,1.0);
  wpos = vec3(dot(m0,h), dot(m1,h), dot(m2,h));
  nrm = vec3(dot(m0.xyz,normal), dot(m1.xyz,normal), dot(m2.xyz,normal));
  lpos = p; lnrm = normal; lhalf = half_r.xyz; col = color; mt = mat; ctr = vec3(m0.w,m1.w,m2.w);
  gl_Position = vp*vec4(wpos,1.0);
}
"#;

pub const FS_DEPTH: &str = "void main(){}";

pub const FS: &str = r#"
in vec3 wpos; in vec3 nrm; in vec3 lpos; in vec3 lnrm; flat in vec3 lhalf; flat in vec4 col; flat in vec4 mt; flat in vec3 ctr;
uniform vec3 eye; uniform mat4 lvp; uniform sampler2DShadow shadow; uniform sampler2D shadow_raw; uniform sampler2DArray tex;
uniform vec3 sun_dir; uniform vec3 sun_col; uniform vec3 sky_top; uniform vec3 sky_bot; uniform vec3 bg; uniform float softbox; uniform float fade; uniform float leaves; uniform float time; uniform vec4 pl_pos[8]; uniform vec3 pl_col[8]; uniform int pl_n;
out vec4 frag;
const float PI=3.14159265;
float hash(vec2 p){ return fract(sin(dot(p,vec2(127.1,311.7)))*43758.5453); }
float vnoise(vec2 p){ vec2 i=floor(p),f=fract(p); f=f*f*(3.-2.*f);
  return mix(mix(hash(i),hash(i+vec2(1,0)),f.x),mix(hash(i+vec2(0,1)),hash(i+vec2(1,1)),f.x),f.y); }
float fbm(vec2 p){ float a=.5,s=0.; for(int i=0;i<5;i++){ s+=a*vnoise(p); p=p*2.03+17.; a*=.5; } return s; }

// Photo studio: gradient room + rectangular softboxes, blurred by roughness.
float box(vec2 p, vec2 b, float w){ vec2 d=smoothstep(b+w,b-w,abs(p)); return d.x*d.y; }
vec3 studio(vec3 d, float rough){
  float w=.05+rough*.9;
  vec3 c=mix(sky_bot,sky_top,smoothstep(-.35-w,.75+w,d.y));
  float s=0.;
  if(d.y>.02){ vec2 q=d.xz/max(d.y,.05); s+=2.6*box(q-vec2(-.25,.1),vec2(.85,.38),w)*smoothstep(.02,.25,d.y); }
  if(d.x<-.02){ vec2 q=d.yz/max(-d.x,.05); s+=1.5*box(q-vec2(.45,.2),vec2(.42,.9),w); }
  if(d.x>.02){ vec2 q=d.yz/max(d.x,.05); s+=.8*box(q-vec2(.35,-.3),vec2(.6,.16),w); }
  return c+sky_top*s*softbox/(1.+rough*1.6);
}
float shade(vec3 n){
  vec4 l=lvp*vec4(wpos+n*.012,1.); vec3 s=l.xyz*.5+.5;
  if(s.x<0.||s.x>1.||s.y<0.||s.y>1.||s.z>1.) return 1.;
  float a=hash(gl_FragCoord.xy)*6.283; mat2 R=mat2(cos(a),-sin(a),sin(a),cos(a));
  float bl=0.,cn=0.;                                   // PCSS: shadows get softer with distance
  for(int i=0;i<8;i++){ float f=(float(i)+.5)/8.; float t=float(i)*2.399; vec2 o=R*vec2(cos(t),sin(t))*sqrt(f)*.010;
    float d=texture(shadow_raw,s.xy+o).r; if(d<s.z-.0012){ bl+=d; cn+=1.; } }
  if(cn<.5) return 1.; bl/=cn;
  float pen=clamp((s.z-bl)*.16,.0007,.011), v=0.;
  for(int i=0;i<20;i++){ float f=(float(i)+.5)/20.; float t=float(i)*2.399; vec2 o=R*vec2(cos(t),sin(t))*sqrt(f)*pen;
    v+=texture(shadow,vec3(s.xy+o,s.z-.0012)); }
  return v/20.;
}
float D(float nh,float a){ float a2=a*a; float d=nh*nh*(a2-1.)+1.; return a2/(PI*d*d); }
float G(float nv,float nl,float a){ float k=a*.5; return 1./((nv*(1.-k)+k)*(nl*(1.-k)+k)*4.); }
vec3 aces(vec3 x){ return clamp((x*(2.51*x+.03))/(x*(2.43*x+.59)+.14),0.,1.); }

void main(){
  vec3 N=normalize(nrm), V=normalize(eye-wpos);
  vec3 base=pow(col.rgb,vec3(2.2)); float rough=clamp(mt.x,.04,1.), metal=mt.y, emis=mt.z; int kind=int(mt.w+.5);
  float coat=0.;
  vec3 extra=vec3(0.); float soak=1.;
  int layer=kind/100; kind=kind%100;
  if(kind==1){ // brushed metal, turned on a lathe on top faces
    float r=length(lpos.xz); float n=vnoise(vec2(r*420.,1.))*.6+vnoise(vec2(r*90.,7.))*.4;
    if(abs(lnrm.y)<.6) n=vnoise(vec2(lpos.y*300.,3.));
    rough=clamp(rough+(n-.5)*.16,.05,1.); base*=.9+.2*n;
  } else if(kind==2){ // vinyl: micro grooves + wider silent bands between songs
    float r=length(lpos.xz)/lhalf.x;
    if(lnrm.y>.6){
      float fr=fwidth(r*lhalf.x*900.); float vis=clamp(1.2-fr*.45,0.,1.);       // grooves only where pixels can hold them
      vec3 rad=normalize(cross(normalize(nrm),cross(normalize(wpos-ctr+1e-5),normalize(nrm))));
      float band=1.-smoothstep(.006,.016,abs(fract(r*6.4)-.5)*.16);
      float n1=vnoise(vec2(r*260.,3.)), n2=vnoise(vec2(r*70.,9.));
      N=normalize(N+rad*sin(r*lhalf.x*900.)*.10*vis*(1.-band));
      rough=mix(.34,.12,band); coat=.55;
      if(r<.37) { band=1.; rough=.14; }
      vec2 v2=normalize(eye.xz-ctr.xz), q=normalize(wpos.xz-ctr.xz+1e-5); float a2=atan(q.y,q.x)-atan(v2.y,v2.x);
      float s=pow(abs(cos(a2+.25)),22.)+.45*pow(abs(cos(a2-1.0)),40.);
      extra=(sky_top*softbox*.30+sun_col*.012)*s*(1.-band*.8)*(.45+.6*n1)*(.6+.8*n2);
    }
  } else if(kind==3){ // walnut
    vec2 q=lpos.xz; if(abs(lnrm.y)<.5) q=abs(lnrm.z)>.5?lpos.xy*vec2(1.,1.):lpos.zy;
    float warp=fbm(q*vec2(1.1,3.)+3.); float ring=fbm(vec2(q.x*.7+warp*.7,q.y*13.+warp*5.));
    float pore=smoothstep(.62,.80,vnoise(vec2(q.x*14.,q.y*230.)));
    base=mix(base*.42,base*1.35,smoothstep(.25,.72,ring)); base*=1.-.45*pore; rough=clamp(rough+pore*.25-ring*.08,.12,1.); coat=.35;
  } else if(kind==4){ // architectural model block: scored floors
    if(abs(lnrm.y)<.5){ float y=lpos.y+lhalf.y; float f=fract(y*9.); float ln=smoothstep(.10,.04,f)*step(.12,lhalf.y); base*=1.-.38*ln; 
      float u=abs(lnrm.x)>.5?lpos.z:lpos.x; float hw=abs(lnrm.x)>.5?lhalf.z:lhalf.x; float w=smoothstep(.08,.03,fract((u+hw)*11.)); base*=1.-.14*w*step(.12,lhalf.y); }
    else base*=1.02;
  } else if(kind==5){ // textured face (+z)
    if(lnrm.z>.7){ vec2 uv=lpos.xy/lhalf.xy*.5+.5; uv.y=1.-uv.y; base=pow(texture(tex,vec3(uv,float(layer))).rgb,vec3(2.2)); }
  } else if(kind==12){ // wide print, stored turned
    if(lnrm.z>.7){ vec2 uv=lpos.xy/lhalf.xy*.5+.5; base*=pow(texture(tex,vec3(uv.y,uv.x,float(layer))).rgb,vec3(2.2)); }
  } else if(kind==13){
    if(lnrm.y>.6){ vec2 uv=lpos.xz/lhalf.xz*.5+.5; base*=pow(texture(tex,vec3(1.-uv.y,uv.x,float(layer))).rgb,vec3(2.2)); }
  } else if(kind==18){ // coffee
    if(lnrm.y>.6){ vec2 q=lpos.xz/lhalf.x; float r=length(q); float a=atan(q.y,q.x)+time*.10+(1.-r)*1.9; vec2 w=vec2(cos(a),sin(a))*r;
      float f=fbm(w*3.2+fbm(w*2.+time*.03)*1.4); float ring=smoothstep(.78,.985,r+ (vnoise(vec2(a*9.,3.))-.5)*.07);
      float cream=clamp(ring*.95+smoothstep(.50,.72,f)*.50*(1.-r*.4),0.,1.);
      float bub=smoothstep(.80,.93,vnoise(w*46.))*cream;
      base=mix(vec3(.030,.0105,.0038),vec3(.36,.165,.060),cream); base=mix(base,vec3(.62,.38,.19),bub*.6); rough=mix(.16,.55,cream); soak=.16; }
  } else if(kind==19){ // office building: `layer` is how much night (0..10), `emis` the glow (2 = about to be deleted)
    float nt=float(layer)/10.; bool al=emis>1.9; float gl=al?1.15:emis;
    if(abs(lnrm.y)<.5){
      bool sx=abs(lnrm.x)>.5; float u=sx?-lpos.z*sign(lnrm.x):lpos.x*sign(lnrm.z), hw=sx?lhalf.z:lhalf.x, H=lhalf.y*2., y=lpos.y+lhalf.y;
      // by day, the scored card model
      vec3 day=base*(1.-.38*smoothstep(.10,.04,fract(y*9.))*step(.12,lhalf.y));
      day*=1.-.14*smoothstep(.08,.03,fract((u+hw)*11.))*step(.12,lhalf.y);
      // by night, whole floors and whole bays: the grid is fitted to the wall, so no window is ever cut
      vec2 wall=vec2(hw*2.-.036,H-.050); vec2 n=max(floor(wall/vec2(.060,.078)),vec2(1.)); vec2 cs=wall/n;
      vec2 g=vec2(u+hw-.018,y-.022)/cs, id=floor(g), f=fract(g); vec2 fw=fwidth(g);
      float in_=step(0.,g.x)*step(g.x,n.x)*step(0.,g.y)*step(g.y,n.y)*step(.05,H)*step(.04,hw);
      vec2 e=smoothstep(vec2(0.),fw*1.2+.015,.5-abs(f-.5)-vec2(.20,.19)); float pane=e.x*e.y*in_;
      float seed=floor(ctr.x*89.)+floor(ctr.z*61.)*7.+(sx?37.:0.);
      float h=hash(id+seed), h2=hash(id*1.7+seed+5.), fl=hash(vec2(id.y,seed+11.));
      // people work in clusters: some floors are busy, some are empty; once in a while a light changes
      float slot=floor(time*.05+h2*7.); float busy=mix(.16,.62,fl*fl); busy=mix(busy,.92,step(.93,fl));
      float on=step(hash(vec2(h*91.,h2*17.+slot*step(.80,h2))),busy);
      vec3 warm=mix(vec3(1.,.50,.16),vec3(1.,.74,.42),h); warm=mix(warm,vec3(.62,.80,1.),step(.93,h2)); if(al) warm=vec3(1.,.13,.06);
      float room=(.45+.55*h2)*mix(1.,.62,f.y)*(1.-.55*step(.72,h)*step(.5,f.y)); // brighter near the lamp, some blinds half down
      float mull=1.-.55*smoothstep(fw.x*1.2+.02,.0,abs(f.x-.5))*step(.45,hash(vec2(seed,3.)));
      // far away the panes blend into an even glow instead of shimmering
      float lod=smoothstep(.30,.75,max(fw.x,fw.y));
      float lit=mix(pane*on*room*mull,busy*.20*in_,lod), glass=mix(pane,.36*in_,lod);
      vec3 stone=base*.80; stone*=1.-.22*smoothstep(.10,.0,abs(f.y-.02))*in_;
      vec3 night=mix(stone,vec3(.012,.016,.026),glass*.93);
      extra+=warm*lit*gl*nt*2.1+warm*in_*on*(1.-pane)*(1.-lod)*.035*gl*nt;
      base=mix(day,night,nt); rough=mix(rough,mix(.70,.14,glass),nt); metal*=1.-nt;
    } else if(lnrm.y>.5){ // roof: a parapet and a quiet gravel field
      vec2 d=lhalf.xz-abs(lpos.xz); float m=min(d.x,d.y); float w=min(.030,min(lhalf.x,lhalf.z)*.22);
      base*=mix(1.,mix(.62,.86,smoothstep(w,w*.7,m)),nt); base*=1.-nt*.10*vnoise(lpos.xz*60.);
      rough=mix(rough,.85,nt); metal*=1.-nt;
    }
    emis=0.;
  } else if(kind==17){ // white print over the object's own paint
    if(lnrm.z>.7){ vec2 uv=lpos.xy/lhalf.xy*.5+.5; base=mix(base,vec3(.93),smoothstep(.1,.8,texture(tex,vec3(uv.y,uv.x,float(layer))).r)); }
  } else if(kind>=14&&kind<=16){ // one character of the atlas in layer 0
    vec2 uv; bool on; if(kind==16){ on=lnrm.y>.7; uv=lpos.xz/lhalf.xz*.5+.5; } else { on=lnrm.z>.7; uv=lpos.xy/lhalf.xy*.5+.5; uv.y=(1.-uv.y)*.5+(kind==15?.5:0.); }
    if(on){ uv=clamp(uv,vec2(.02,.01),vec2(.98,.99)); vec2 cell=vec2(layer%16,layer/16); float g=texture(tex,vec3((cell+uv)/vec2(16.,12.),0.)).r;
      vec3 ink=dot(base,vec3(.33))>.25?vec3(.018,.016,.022):vec3(.86,.83,.74); base=mix(base,ink,smoothstep(.15,.85,g)); }
  } else if(kind==6){ // round printed label (+y)
    if(lnrm.y>.6){ vec2 uv=lpos.xz/lhalf.xz*.5+.5; base=pow(texture(tex,vec3(uv,float(layer))).rgb,vec3(2.2)); }
  } else if(kind==7){ // felt / fabric
    float n=fbm(wpos.xz*60.); base*=.75+.5*n; rough=1.;
  } else if(kind==8){ // concrete / plaster
    float n=fbm(wpos.xz*2.3+wpos.y); base*=.9+.2*n; rough=clamp(rough+(n-.5)*.3,.1,1.);
  } else if(kind==9){ // knurled knob side
    if(abs(lnrm.y)<.5){ float a=atan(lpos.z,lpos.x); vec3 t=vec3(-sin(a),0.,cos(a)); N=normalize(N+t*sin(a*90.)*.55); }
  }
  else if(kind==10){ // mirror platter: conic sheen that stays still while the disc turns
    if(abs(lnrm.y)>.6){ vec2 q=normalize(wpos.xz-ctr.xz+1e-5); vec2 v2=normalize(eye.xz-ctr.xz); float a2=atan(q.y,q.x)-atan(v2.y,v2.x);
      float s=pow(abs(cos(a2)),14.)*1.5+pow(abs(cos(a2+.9)),30.)*.8+pow(abs(cos(a2-1.15)),44.)*.6; base*=.30+.85*s; rough=.10; }
  } else if(kind==11){ // glowing screen face
    if(lnrm.z>.7||lnrm.y>.7){ base*=1.; }
  }
  vec3 F0=mix(vec3(.04),base,metal), diff=base*(1.-metal);
  F0*=soak;
  float nv=max(dot(N,V),.02);
  float sh=shade(normalize(nrm));
  if(leaves>0.){ // sunlight through a window, a branch swaying outside
    vec2 q=wpos.xz-sun_dir.xz/max(sun_dir.y,.1)*wpos.y;
    vec2 r=vec2(q.x*.87+q.y*.49,q.y*.87-q.x*.49);
    vec2 e=abs(fract(r/vec2(2.7,3.5)+vec2(.32,.18))-.5)*vec2(2.7,3.5);
    float a=max(smoothstep(.17,.04,e.x),smoothstep(.17,.04,e.y));
    float b=0.; for(int k=0;k<2;k++){
      vec2 u=r*mat2(.8,.6,-.6,.8)+float(k)*vec2(.37,.61)+vec2(sin(time*.45+r.x*.6),cos(time*.36+r.y*.5))*.07;
      vec2 cell=floor(u/.62); vec2 f=(fract(u/.62)-.5)*.62; float h=hash(cell+float(k)*7.);
      f+=(vec2(hash(cell+3.),hash(cell+9.))-.5)*.14; float an=.5+(h-.5)*1.6+.10*sin(time*.9+h*6.);
      f=mat2(cos(an),-sin(an),sin(an),cos(an))*f; f.y+=f.x*f.x*.5;
      float l=length(f/vec2(.27,.085*(1.-.4*f.x/.27)));
      b=max(b,smoothstep(1.25,.55,l)*step(.35,h)); }
    b*=smoothstep(-.6,1.6,-r.x*.6-r.y*.55+vnoise(r*.8)*1.2);
    sh*=1.-leaves*max(a*.85,b); }
  vec3 L=normalize(sun_dir), H=normalize(L+V); float nl=max(dot(N,L),0.), nh=max(dot(N,H),0.), vh=max(dot(V,H),0.);
  float a=max(rough*rough,.02);
  vec3 F=F0+(1.-F0)*pow(1.-vh,5.);
  vec3 c=(diff/PI*(1.-F)+F*min(D(nh,a)*G(nv,nl,a),40.))*sun_col*nl*sh;
  for(int i=0;i<pl_n;i++){ vec3 d=pl_pos[i].xyz-wpos; float l2=dot(d,d); vec3 l=d/sqrt(l2); float nll=max(dot(N,l),0.); if(nll<=0.) continue;
    vec3 h=normalize(l+V); float ap=clamp(a+pl_pos[i].w*.4,0.,1.); vec3 ff=F0+(1.-F0)*pow(1.-max(dot(V,h),0.),5.);
    c+=(diff/PI+ff*min(D(max(dot(N,h),0.),ap)*G(nv,nll,ap),20.))*pl_col[i]*nll/(l2+.02); }
  // environment
  vec3 R=reflect(-V,N); vec3 Fr=F0+(max(vec3(1.-rough),F0)-F0)*pow(1.-nv,5.);
  float grd=.55+.45*N.y;
  vec3 amb=studio(N,1.)*mix(vec3(.55),vec3(1.),grd);
  c+=diff*amb*.42*(.72+.28*sh)+Fr*studio(R,rough)*(.45+.55*sh);
  if(coat>0.){ vec3 Rc=reflect(-V,normalize(nrm)); float fc=.04+.96*pow(1.-max(dot(normalize(nrm),V),0.),5.); c=c*(1.-fc*coat)+studio(Rc,.08)*fc*coat*(.4+.6*sh); }
  c+=base*emis+extra*(.35+.65*sh);
  if(fade>0.){ float d=length(wpos.xz); if(lnrm.y>.6 && kind==8) c=mix(c,bg,smoothstep(fade*.45,fade,d)); }
  c=min(c,vec3(40.)); frag=vec4(c/(1.+max(c.r,max(c.g,c.b))),1.); // compressed so MSAA edges stay clean
}
"#;

pub const VS_QUAD: &str = r#"
out vec2 uv; void main(){ vec2 p=vec2((gl_VertexID<<1)&2, gl_VertexID&2); uv=p; gl_Position=vec4(p*2.-1.,0.,1.); }
"#;

pub const FS_AO: &str = r#"
in vec2 uv; uniform sampler2D depth; uniform mat4 ip; uniform float radius; uniform vec2 px; out vec4 frag;
vec3 P(vec2 u){ vec4 h=ip*vec4(vec3(u,textureLod(depth,u,0.).r)*2.-1.,1.); return h.xyz/h.w; }
float hash(vec2 p){ return fract(52.9829189*fract(dot(p,vec2(.06711056,.00583715)))); }
void main(){
  float d=textureLod(depth,uv,0.).r; if(d>=1.){ frag=vec4(1.); return; }
  vec3 p=P(uv); vec3 a=P(uv+vec2(px.x,0.))-p,b=p-P(uv-vec2(px.x,0.)),e=P(uv+vec2(0.,px.y))-p,f=p-P(uv-vec2(0.,px.y));
  vec3 n=normalize(cross(abs(a.z)<abs(b.z)?a:b, abs(e.z)<abs(f.z)?e:f));
  float ph=hash(gl_FragCoord.xy)*6.283, o=0.; float sr=radius/-p.z;
  for(int i=0;i<16;i++){ float t=ph+float(i)*2.399, r=sr*sqrt((float(i)+.5)/16.);
    vec2 u=uv+vec2(cos(t)*px.x/px.y,sin(t))*r; if(u.x<0.||u.y<0.||u.x>1.||u.y>1.) continue; vec3 v=P(u)-p; float l=length(v)+1e-4;
    o+=max(dot(v/l,n)-.06,0.)*smoothstep(radius*1.6,0.,l); }
  frag=vec4(clamp(1.-o/16.*2.6,0.,1.));
}
"#;

pub const FS_POST: &str = r#"
in vec2 uv; uniform sampler2D color; uniform sampler2D ao; uniform sampler2D depth; uniform vec2 px; uniform float focus; uniform float dof; uniform float nearp; uniform float farp;
uniform float exposure; uniform float bloom; uniform float vig; uniform float seed; out vec4 frag;
vec3 ex(vec3 c){ return c/max(1.-max(c.r,max(c.g,c.b)),.02); }
float lin(float d){ return nearp*farp/(farp-d*(farp-nearp)); }
float hash(vec2 p){ return fract(sin(dot(p,vec2(12.9898,78.233)))*43758.5453); }
vec3 aces(vec3 x){ return clamp((x*(2.51*x+.03))/(x*(2.43*x+.59)+.14),0.,1.); }
void main(){
  float z=lin(texture(depth,uv).r); float coc=clamp(abs(z-focus)/z*dof,0.,1.)*14.;
  vec3 c=vec3(0.); float w=0.;
  if(coc<.6){ c=ex(textureLod(color,uv,0.).rgb); w=1.; }
  else { float ph=hash(gl_FragCoord.xy)*6.283;
    for(int i=0;i<28;i++){ float t=float(i)*2.399+ph*.15; vec2 o=vec2(cos(t),sin(t))*sqrt((float(i)+.5)/28.)*coc*px;
      float zz=lin(texture(depth,uv+o).r); float k=zz<z-.02*z && abs(zz-focus)/zz*dof*14.<1.?0.05:1.; vec3 s=ex(textureLod(color,uv+o,clamp(log2(coc*.35),0.,2.)).rgb); k*=1.+min(dot(s,vec3(.33)),4.)*.35; c+=s*k; w+=k; } c/=w; }
  float o=0.; for(int x=-1;x<=2;x++) for(int y=-1;y<=2;y++) o+=texture(ao,uv+(vec2(x,y)-.5)*px*2.).r; o/=16.;
  c*=mix(vec3(o),vec3(1.),.12);
  vec3 b=ex(textureLod(color,uv,3.).rgb)*.4+ex(textureLod(color,uv,4.5).rgb)*.35+ex(textureLod(color,uv,6.).rgb)*.25;
  c+=max(b-.55,0.)*bloom;
  vec2 q=uv-.5; c*=1.-dot(q,q)*vig;
  c=pow(aces(c*exposure),vec3(1./2.2));
  c+=(hash(gl_FragCoord.xy+seed)-.5)*.012;
  frag=vec4(c,1.);
}
"#;
