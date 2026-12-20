static const float Strength=1.0000;
#define MATCH 1
#define CITADEL 1
#define FULL_DECK 1
#define STONE 1
#define COURT 1
#define ARCADE 1
// Colour in scene-linear space. Sky and water are projected onto world planes.
float2 planeAt(float3 ray, float x) {
    return (CameraOrigin.yz + ray.yz*((x - CameraOrigin.x)/min(-0.005,ray.x))) * float2(-1,1);
}

float stars(float2 uv, float k) {
    float2 g = uv*k;
    float2 cell = floor(g);
    float h = Hash(cell);
    float2 p = frac(g) - .22 - .56*Hash2(cell+11);
    float d = dot(p,p);
    float twinkle = .78+.21*sin(Time*1.35+451*h);
    return step(.69,h)*twinkle*(exp2(-d*1450)*2.5+exp2(-d*110)*.18);
}

// The night watch carries a light down a gallery. The guard follows a
// little behind it. The two profiles vanish before the path repeats.
float vigilPass(float x,float phase,float bays) {
    float offset=x-lerp(-2.2,bays+2.2,phase);
    float lantern=offset-.27;
    float guard=offset+.23;
    return .45*exp2(-lantern*lantern*4)-.39*exp2(-guard*guard*10);
}

// Coordinates are taken from the wall itself, after its brick finish.
// A nearer roof, buttress or tree must not inherit the window behind it.
struct WindowBank { float4 centre; float4 grid; float power; };
static const WindowBank rooms[22]={
    {float4(-12192.76000,-2010.00000,2578.40000,134.19000),float4(313.11000,263.16000,3.00000,2.00000),1},
    {float4(-11730.00000,-1360.00000,1788.80000,67.50000),float4(157.50000,179.52000,3.00000,2.00000),1},
    {float4(-11742.36000,-2900.00000,1944.80000,99.09000),float4(231.21000,215.22000,3.00000,2.00000),1},
    {float4(-11145.28000,-680.00000,980.60000,71.82000),float4(167.58000,149.94000,3.00000,2.00000),1},
    {float4(-11345.76000,-3650.00000,1105.60000,59.94000),float4(139.86000,175.44000,3.00000,2.00000),1},
    {float4(-10937.00000,-2410.00000,1470.78000,74.25000),float4(173.25000,70.38000,3.00000,1.00000),1},
    {float4(-10579.00000,-965.00000,531.20000,48.00000),float4(207.00000,184.00000,2.00000,1.00000),0.76},
    {float4(-10579.00000,-2960.00000,552.86000,48.00000),float4(398.56000,215.20000,4.00000,2.00000),0.76},
    {float4(-9985.24000,4840.00000,1174.00000,95.31000),float4(222.39000,158.10000,3.00000,2.00000),1},
    {float4(-11396.60000,-4570.00000,351.60000,106.65000),float4(248.85000,195.84000,3.00000,2.00000),1},
    {float4(-12170.39500,-2010.00000,3130.52000,48.00000),float4(243.53000,139.32000,3.00000,1.00000),0.78},
    {float4(-11725.84500,-2900.00000,2396.34000,48.00000),float4(139.46000,113.94000,2.00000,1.00000),0.78},
    {float4(-11718.75000,-1360.00000,2165.44000,48.00000),float4(95.00000,95.04000,1.00000,1.00000),0.78},
    {float4(-10942.00000,-4211.00000,920.40000,48.00000),float4(273.00000,177.60000,4.00000,2.00000),0.59},
    {float4(-10080.00000,-3980.00000,455.68000,48.00000),float4(178.36000,157.12000,2.00000,2.00000),0.59},
    {float4(-10181.00000,-4615.00000,393.24000,48.00000),float4(312.13000,116.16000,4.00000,1.00000),0.59},
    {float4(-10951.00000,-5402.00000,296.84000,48.00000),float4(273.91000,194.56000,3.00000,2.00000),0.59},
    {float4(-9763.00000,-5162.00000,-153.80000,48.00000),float4(243.88000,100.80000,3.00000,1.00000),0.59},
    {float4(-11050.00000,-6312.00000,-284.40000,48.00000),float4(274.82000,110.40000,3.00000,1.00000),0.59},
    {float4(-9969.35500,4840.00000,1505.70000,48.00000),float4(134.14000,83.70000,2.00000,1.00000),0.78},
    {float4(-10472.00000,5450.00000,504.56000,48.00000),float4(304.44000,215.04000,3.00000,2.00000),0.69},
    {float4(-10122.00000,5980.00000,353.56000,48.00000),float4(258.00000,119.04000,3.00000,1.00000),0.69}
};

float3 stoneWindows(float3 c,float3 w) {
    [branch] if(w.x>-9630 || w.x<-12400 || w.z<-410 || w.z>3300) return c;
    float aa=max(1,2*abs(w.x-CameraOrigin.x)*Screen.w/abs(WorldToClip[1][0]));
    // The existing hall recess meets the top step at the 557 cm sill.
    // Spring the arch below the diamond, leaving stone between them.
    [branch] if(abs(w.x+10370)<5 && abs(w.y+1865)<222 && w.z>557 && w.z<937) {
        float y=w.y+1865;
        float u=abs(y);
        float h=w.z-557;
        float rise=max(0,h-166);
        float r=length(float2(u,rise));
        float a=max(1,aa*.9);
        float crown=atan2(u,max(.01,rise));
        float wedge=abs(frac(crown*2.86479)-.5)*61;
        float course=abs(frac((h-166)/83+.5)-.5)*83;
        float joint=1-smoothstep(0,4+a,h>166 ? wedge : course);
        float key=saturate(.5+(27-u)/a)*smoothstep(292,310,h);
        float3 ashlar=lerp(float3(.083,.074,.134),float3(.164,.152,.231),saturate(.5+y*.002));
        ashlar*=1-.37*joint;
        ashlar+=float3(.026,.029,.039)*(1-smoothstep(0,a+7,abs(r-186)));
        ashlar+=float3(.038,.029,.023)*key;
        float3 recess=float3(.024,.022,.058);
        float3 stone=lerp(recess,ashlar,saturate(.5+(r-155)/a));
        stone+=float3(.031,.021,.014)*(1-smoothstep(0,6+a,abs(r-158)));
        // A pair of oak leaves, each with a raised border and two panels.
        float border=min(min(u-16,122-u),min(h-22,122-r));
        float panel=min(border,abs(h-103)-10);
        float3 oak=lerp(float3(.104,.051,.071),float3(.060,.033,.059),saturate(.5+panel/a));
        oak+=float3(.049,.022,.012)*(1-smoothstep(0,4+a,abs(panel-6)));
        oak*=.76+.24*smoothstep(0,45,138-r);
        float ring=length(float2(u-24,h-116));
        float pull=1-smoothstep(0,5+a*.55,abs(ring-10));
        float boss=1-smoothstep(3,8+a*.5,length(float2(u-24,h-129)));
        oak+=float3(.123,.068,.025)*max(pull,boss)*saturate(9/a);
        float3 door=lerp(stone,oak,saturate(.5+(138-r)/a));
        float seam=1-smoothstep(0,5+a,u);
        door*=1-.65*seam*saturate(.5+(138-r)/a);
        // Carry the wall's twilight and mist across the recessed leaves.
        float3 ambient=lerp(float3(.069,.075,.153),c,.44);
        door=lerp(door*float3(.74,.82,.96),ambient,.39);
        return lerp(c,door,saturate(.5+(193-r)/a));
    }
    [loop] for(int j=0;j<22;j++) {
        WindowBank b=rooms[j];
        float3 delta=w-b.centre.xyz;
        if(delta.x>3 || delta.x < -b.centre.w || any(abs(delta.yz)>=b.grid.xy)) continue;
        float2 t=(delta.yz*float2(1,-1)/b.grid.xy+1)*.5*b.grid.zw;
        float2 pitch=2*b.grid.xy/b.grid.zw;
        float2 p=(frac(t)-.5)*pitch;
        float width=min(43,min(.264*pitch.x,.205*pitch.y));
        float height=1.48*width;
        float2 a=float2(abs(p.x),p.y);
        float arch=max(p.y-height,length(float2(p.x,min(0,p.y+height-width)))-width);
        float sill=max(a.x-width*1.36,abs(p.y-height-7)-8);
        float outer=saturate(.5+(10-arch)/aa);
        float reveal=saturate(.5-arch/aa);
        float glass=saturate(.5-(arch+width*.24)/aa);
        float ledge=saturate(.5-sill/aa);
        float mullion=saturate(.5+(width*.102-min(a.x,abs(p.y+height*.31)))/aa);
        float k=Hash(floor(t)+b.centre.y*.001);
        float shutter=smoothstep(.52,.98,sin(Time*(.152+.116*k)+87*k));
        float row=Hash(float2(b.centre.y*.013+floor(t.y),round(b.centre.z)*.007));
        float x=lerp(t.x,b.grid.z-t.x,step(.5,row));
        float passLight=vigilPass(x,frac(Time/(13+10*row)+row),b.grid.z);
        float light=(.27+.66*smoothstep(.04,.87,k))*(.94-.25*shutter+.34*passLight)*b.power;
        float3 rim=lerp(float3(.036,.039,.096),float3(.136,.161,.277),saturate(.46+p.x/width));
        float3 frame=lerp(rim,float3(.021,.022,.066),reveal);
        float3 room=float3(.044,.045,.099)+float3(.61,.202,.036)*light*(.78+.34*a.y/height);
        frame=lerp(frame,room,glass*(1-.92*mullion));
        frame=lerp(frame,float3(.108,.127,.218)+float3(.11,.043,.012)*light,ledge);
        float fog=.15+.20*smoothstep(1190,250,w.z);
        return lerp(c,lerp(frame,float3(.081,.102,.218),fog),max(outer,ledge));
    }
    return c;
}

float4 HallGlass(ShapeIn i) {
    float2 p=(i.uv-.5)*2;
    float2 a=abs(p);
    float d=a.x+abs(p.y+.21)*2.09;
    float outer=1-smoothstep(.70,.88,d);
    float pane=1-smoothstep(.39,.58,d);
    float3 glass=float3(1,.33,.06)*(outer*.47+pane*.77);
    float lead=1-smoothstep(.05,.135,abs(d-.59));
    glass*=1-.81*lead;
    glass+=float3(.64,.36,.19)*exp2(-24*d*d);
    float aa=max(1,fwidth(p.y)*444);
    float bezel=saturate(.5+(7-abs(d-.94)*155)/aa);
    float3 amber=14*glass+float3(.26,.143,.081)*bezel;
    return float4(amber,saturate(.5+(1.0-d)*155/aa));
}
// Alternate horizons. These run only in small, local study scenes.
float3 studySky(float2 p,float2 q,float d,float3 c,float3 ray) {
#ifdef CITADEL
    c*=float3(.56,.71,1.05);
    float ribbons=sin(7*p.x+Fbm(p*3,3)+.09*Time);
    float curtain=exp(-abs(p.y-.52-.11*ribbons)*7);
    c+=float3(.018,.12,.19)*curtain*(.4+Noise(float2(p.x*32+p.y*6,Time*.1)));
#elif defined(RUINS)
    c=float3(.30*c.r+.09*c.b,.79*c.b,.64*c.b+.19*c.g);
    float a=Fbm(float2(p.x*5,p.y*11-Time*.03),4);
    c+=float3(.035,.22,.116)*smoothstep(.24,.74,a)*exp(-4*abs(p.y-.39));
    c+=float3(.1,.34,.19)*exp(-12*d);
#else
    c*=float3(1,.54,.73);
    c+=float3(.73,.184,.042)*exp(-5*abs(p.y-.095));
    c+=float3(.37,.105,.032)*exp(-7*d);
#endif
    return c;
}

float3 studyLight(float3 c,float3 w,float3 ray,float2 pixel) {
    float2 pos=planeAt(ray,-10400);
    if(w.x<-7250 && w.x>-15100) {
        float3 n=SceneNormal(pixel);
        float face=saturate(.49+n.y*.37+n.z*.45);
        float3 stone=lerp(float3(.018,.021,.067),float3(.111,.145,.257),face);
        float mist=1-smoothstep(-230,1550,w.z);
        float3 haze=float3(.117,.158,.289);
#ifdef RUINS
        haze=float3(.047,.154,.172);
        stone*=float3(.53,1.08,.76);
#elif defined(FESTIVAL)
        haze=float3(.17,.091,.164);
        stone*=float3(1.33,.68,.74);
#endif
        float3 town=lerp(stone,c,.27);
#ifdef RUINS
        float2 dial=(w.yz-float2(-1280,1780));
        float r=length(dial);
        float ang=atan2(dial.y,dial.x);
        float glyph=1-smoothstep(.12,.21,abs(frac(ang*2.54648+.5)-.5));
        float trim=exp(-abs(r-1655)*.021)+glyph*exp(-abs(r-1850)*.019);
        if(w.x<-11100 && w.x>-11950) town+=float3(.08,.47,.29)*trim;
#endif
        c=lerp(town,haze,.12+mist*.56*smoothstep(-1700,-450,w.z));
    }
    if(w.x<-5400) {
        float mist=exp(-abs(pos.y-210)*.00145);
#ifdef RUINS
        float r=length(pos-float2(1280,1780));
        c+=float3(.025,.202,.125)*exp(-abs(r-1480)*.003);
        c=lerp(c,float3(.066,.216,.213),mist*.41);
#elif defined(FESTIVAL)
        c=lerp(c,float3(.195,.106,.204),mist*.46);
#else
        c=lerp(c,float3(.137,.186,.33),mist*.39);
#endif
    }
#ifdef RUINS
    c*=float3(.84,1.045,.92);
#elif defined(FESTIVAL)
    c*=float3(1.07,.92,.99);
    if(w.x<-1350) {
        float2 p=planeAt(ray,-1350);
        float u=abs(p.x)/2086;
        float z=1620+317*u*u;
        float drop=p.y-z;
        float wire=(1-smoothstep(3,10,abs(drop)))*step(u,1);
        c=lerp(c,float3(.09,.021,.035),wire*.85);
        float id=round(p.x/255);
        float2 q=p-float2(id*255,1520+317*pow(abs(id)*255/2086,2));
        float a=length(q/float2(42,53));
        if(abs(id)<=6) {
            float tie=(1-smoothstep(3,8,abs(q.x)))*step(42,q.y)*step(drop,0);
            c=lerp(c,float3(.11,.034,.023),tie);
            c+=lerp(float3(1,.076,.02),float3(1,.48,.052),Hash(float2(id,3)))*
                (.33*exp(-a*.81)+1.55*(1-smoothstep(.81,1.04,a))*(.91+.09*cos(q.x*.32)));
        }
    }
#else
    c*=float3(.96,1,1.045);
#endif
    return c;
}

// The skyline uses three depths. Keep all creases attached to the same
// projected plane as their summit. Units on that plane are 100 metres.
float alpineTooth(float x,float tip,float height,float rise,float fall) {
    return height+min((x-tip)*rise,(tip-x)*fall);
}

float3 alpineFace(float3 c,float2 p,float2 summit,float side,float width,float aa,float fringe) {
    // Orient the illuminated face toward the saddle below the moon.
    float x=(p.x-summit.x)*side/width;
    float h=(summit.y-p.y)/width;
    float feather=aa/width;
    float ledge=max(max(-1.38*x,1.08*x),1.68*x-.062);
    ledge=min(ledge,max(-1.72*x-.136,.89*x+.065));
    float inside=smoothstep(-feather,feather,h-ledge+fringe);

    // Rock planes descend from the apex. A crease breaks at the shoulder,
    // a few broad folds cross the snow line, and the foot recedes into air.
    float spine=x+.18*h-.52*max(0,h-.097);
    float face=smoothstep(-feather,feather,spine+fringe*.45);
    float rib=abs(x-.46*h+.2*max(0,h-.07));
    float chute=1-smoothstep(.004+feather,.019+feather,rib);
    float buttress=smoothstep(-feather,feather,-x-.49*h);
    float lip=abs(x+.16*h)-.026;
    float snowLine=.057+.029*face-.033*chute-.52*lip+fringe*1.85;
    float cap=1-smoothstep(snowLine-feather,snowLine+feather,h);
    float3 shadow=float3(.052,.073,.199)+.033*buttress;
    float3 rock=lerp(shadow,float3(.113,.184,.324),face);
    rock+=float3(.032,.066,.094)*chute*face;
    float3 snow=lerp(float3(.142,.185,.346),float3(.22,.337,.49),face);
    float3 slope=lerp(rock,snow,cap);
    slope=lerp(slope,float3(.166,.184,.352),.81*smoothstep(.105,.326,h));
    return lerp(c,slope,inside);
}

float3 peaks(float3 c,float3 ray,float d) {
    float2 farP=planeAt(ray,-22200)*.0001;
    float2 mid=planeAt(ray,-18100)*.0001;
    float2 nearP=planeAt(ray,-14200)*.0001;
    // The projected silhouette is at least one pixel wide at normal zoom.
    float aa=clamp(Screen.w*1.47,.0011,.005);
    float nick=(Noise(float2(mid.x*54,19))-.5)*.029
              +(Noise(float2(mid.x*126,7))-.5)*.012;
    float horizon=.126+.105*abs(farP.x)+.121*(Noise(float2(farP.x*7,4))-.5)
                  +.040*(Noise(float2(farP.x*28,9))-.5);
    float farTop=max(horizon,alpineTooth(farP.x,-.422,.277,.89,1.12));
    farTop=max(farTop,alpineTooth(farP.x,-.835,.392,1.2,.82));
    farTop=max(farTop,alpineTooth(farP.x,.804,.377,.85,1.6));
    float3 lilac=lerp(float3(.17,.161,.308),float3(.303,.222,.388),
                      smoothstep(.034,.252,farTop-farP.y));
    c=lerp(c,lilac,smoothstep(-aa,aa,farTop-farP.y));

    // Unequal shoulders frame the principal peak on the left. The opposite
    // bank stays lower behind the castle's long descending line of roofs.
    c=alpineFace(c,mid,float2(-.664,.297),1,.86,aa,nick);
    c=alpineFace(c,mid,float2(-.489,.358),1,1,aa,nick);
    c=alpineFace(c,mid,float2(-.414,.22),1,.64,aa,nick);
    c=alpineFace(c,mid,float2(.783,.286),-1,.93,aa,nick);

    float crest=.025+.118*abs(nearP.x)+.123*(Noise(float2(nearP.x*6,39))-.5)
                +.045*(Noise(float2(nearP.x*19,67))-.5);
    float depth=crest-nearP.y;
    float3 foothill=lerp(float3(.046,.065,.161),float3(.104,.153,.279),smoothstep(.015,.215,depth));
    foothill+=float3(.085,.091,.119)*exp2(-5*d);
    c=lerp(c,foothill,smoothstep(-aa,aa,depth));
    return c;
}

#define SKY_SOLSTICE 1
// A tilted star stream descends from the high western sky into the gap
// between the moon and the keep. The dark rift divides a warm core from
// the blue fringe. Fixed sky coordinates keep the filaments still in a pan.
float3 cosmos(float2 p,float pixel) {
    float altitude=smoothstep(.108,.29,p.y);
    float moonClear=smoothstep(.096,.235,length(p-float2(-.232,.291)));
    float2 s=float2(p.x-.18*(p.y-.41),p.y-.381+.258*p.x);
    s.y-=.036*sin(5.8*s.x-.56)+.072*s.x*s.x;
    float belly=exp2(-9*(s.x+.038)*(s.x+.038));
    float west=exp2(-28*(s.x+.58)*(s.x+.58));
    float width=.068+.058*belly+.032*west;

    // Bend long dark lanes around islands of light. Change the angle of
    // the fine veil across the spine so adjacent knots do not line up.
    float2 n=s*float2(5.7,10.6);
    float curl=Fbm(n+float2(2,7),4)-.5;
    float2 grain=float2(.8*n.x+.6*n.y,.8*n.y-.6*n.x);
    float fold=Fbm(grain*2.7+float2(curl*2,3.8),4)-.5;
    float dust=Fbm(n*float2(6.7,12.3)+float2(5*fold,4*curl),3)-.5;
    float crossLane=s.y+.125*curl+.047*fold+.014*dust;
    float v=crossLane/width;
    float field=exp2(-v*v*.68);
    float ridge=exp2(-v*v*3.4);
    float lane=v+.21*sin(s.x*11+.5)+.46*fold;
    float rift=exp2(-lane*lane*39);
    float shell=abs(lane)-.29-.13*fold;
    float rim=exp2(-shell*shell*62);
    float light=saturate(.58+curl*.56+fold*1.14+dust*.41);
    float pulse=.95+.05*sin(.22*Time+3*s.x);

    float3 blue=float3(.052,.073,.34);
    float3 violet=float3(.315,.068,.542);
    float3 tint=lerp(blue,violet,smoothstep(-.86,.64,v+.33*sin(8*s.x)));
    float3 band=tint*field*(.27+.79*light);
    band+=float3(.37,.093,.198)*ridge*(.2+.8*light)*(.31+belly+.58*west);
    band+=lerp(float3(.107,.21,.45),float3(.55,.265,.255),smoothstep(-.2,.23,lane))
          *rim*light*light*pulse*(.35+.76*belly+.47*west);
    band*=1-.88*rift;

    // Pinpoints in the stream have a finite footprint. Fade their energy
    // with resolution, keeping even the widest kernel inside its cell.
    float2 g=p*65;
    float2 id=floor(g);
    float2 delta=frac(g)-.5-(Hash2(id+9)-.5)*.51;
    float size=clamp(pixel*65,.001,.114);
    float variance=.0013+.47*size*size;
    float fleck=exp2(-dot(delta,delta)/variance)*(.0013/variance);
    float density=field*(.2+ridge)*smoothstep(.2,.81,Hash(id-67));
    band+=float3(.76,.71,1.15)*density*fleck*(1-.63*rift);

    // Fainter eastern arc, visible over the village on the right return.
    float plume=p.y-.25-.34*(p.x-.42)+.132*fold+.04*dust;
    float east=exp2(-83*plume*plume-8*(p.x-.88)*(p.x-.88));
    band+=float3(.147,.063,.278)*east*(.18+light);
    return band*altitude*(.14+.86*moonClear);
}

// Field lines fan out above the valley. The luminous hem and the longer
// violet rays follow the same folds as they travel along the curtain.
float3 polarCurtain(float2 p,float pixel,float rear) {
    float t=Time*.086;
    float height=p.y-.34;
    float x=(p.x+.035)*(1+.29*height)-.035+.067*height;
    x+=.023*sin(5*x+t)+.012*sin(11*x-.63*t);
    float u=lerp(x,-x+.24,rear);
    float lane=u+.026*sin(14*u+.78*t)+.014*sin(25*u-t);
    float swell=sin(6.7*lane-.95+.31*sin(.82*t));
    float wave=.378+.111*swell+.032*sin(12.3*lane+1.4-t*.36);
    float curl=sin(21*u+1.9*sin(7*u+t)-.64*t);
    wave+=.024*curl+.009*sin(44*u+2*curl+t);
    float h=p.y-wave-.107*rear;

    // Low frequencies carry the drape at small sizes. Attenuate the fine
    // filaments when the pixel footprint approaches their separation.
    float strand=lane+.016*sin(19*u+t)+.028*t;
    float broad=Noise(float2(strand*26,3.8+rear*13+t*.37));
    float fibre=Noise(float2(strand*109,9.2+rear*11+t*.58));
    float fineRay=Noise(float2(strand*284,7.3+rear*7+t*.62));
    float grain=(fibre-.5)*.57*(1-smoothstep(.002,.006,pixel))
               +(fineRay-.5)*.27*(1-smoothstep(.001,.0035,pixel));
    float column=max(.08,.51+.67*broad+grain);
    float rise=max(0,h);
    float veil=smoothstep(-.028,.027,h)*exp2(-rise*(12-6*broad));
    float hem=exp2(-abs(h)*49);
    float haze=exp2(-abs(h)*11);
    float3 mint=lerp(float3(.025,.52,.295),float3(.025,.31,.52),rear);
    float3 top=lerp(float3(.085,.116,.43),float3(.24,.062,.395),rear);
    float3 light=lerp(mint,top,smoothstep(.025,.197,rise))*veil*column;
    light+=float3(.046,.31,.24)*hem*(.35+.65*column);
    light+=float3(.012,.065,.114)*haze;
    float mass=.68+.28*sin(10*lane+1.86+.44*t)+.17*curl;
    return light*mass;
}

float3 polar(float2 p,float pixel) {
    float strength=smoothstep(.132,.292,p.y);
    float clearance=smoothstep(.073,.188,length(p-float2(-.232,.291)));
    float3 curtains=polarCurtain(p,pixel,0)+.66*polarCurtain(p,pixel,1);
    return curtains*strength*lerp(.18,1,clearance);
}

// The footprint includes the output pixel so a dim star retains its energy
// while moving between samples. The light source stays inside its cell.
float3 sidereal(float2 p,float pixel,float rate,float tier) {
    float2 g=p*rate;
    float2 id=floor(g);
    float2 delta=(frac(g)-.5-(Hash2(id+rate)-.5)*.62)/rate;
    float k=Hash(id+13);
    float power=smoothstep(.35,1,k);
    float r=lerp(.00094,.00191,tier)*(.7+.6*power);
    float area=r*r+.48*pixel*pixel;
    float d=dot(delta,delta);
    float core=exp2(-d/area)*r*r/area;
    float glint=exp2(-d*48000);
    float3 tint=lerp(float3(.28,.65,1),float3(1,.83,.66),Hash(id-31));
    float blink=1+.13*sin(42*k+Time*(.72+.8*k));
    float spikes=exp2(-min(abs(delta.x),abs(delta.y))*850);
    float shine=.097*glint+.39*spikes*exp2(-d*11800)*smoothstep(.934,1,k);
    return tint*power*blink*(core*(.42+tier*1.26)+tier*shine)
        *(1-smoothstep(.13,.19,length(delta)*rate));
}

float crater(float2 uv,float2 origin,float r,float aa) {
    float2 v=uv-origin;
    float d=length(v);
    float width=max(aa,r*.21);
    float rim=exp2(-pow(abs(d-r)/width,2))*min(1,r*.3/width);
    return rim*(.06+.13*dot(v,float2(-.5,.84))/r)-.091*(1-smoothstep(r-width,r+width,d));
}

float3 lunar(float2 uv,float aa) {
    float z=sqrt(saturate(1-dot(uv,uv)));
    float2 sphere=uv*(1.16-.24*z);
    float wash=Fbm(sphere*3.1+7,4);
    float dust=Noise(sphere*24);
    float maria=smoothstep(.38,.81,wash+dust*.067-.14*uv.y);
    float relief=crater(sphere,float2(-.37,.37),.195,aa)
                +crater(sphere,float2(-.18,.18),.083,aa)
                +crater(sphere,float2(.45,-.28),.129,aa)
                +crater(sphere,float2(.17,.62),.101,aa)
                +crater(sphere,float2(-.32,-.59),.078,aa);
    float3 rock=lerp(float3(1.04,1.73,2.07),float3(.43,.98,1.45),maria);
    rock*=.87+.19*z+.088*uv.y+.08*(dust-.5)+relief*1.7;
    return rock+float3(.35,.68,.91)*exp2(-z*5);
}

float3 meteor(float2 p,float pixel) {
    float t=Time+12;
    float age=frac(t/23)*23;
    [branch] if(age>1.45) return 0;
    float seed=Hash(float2(floor(t/23),93));
    float2 v=p-float2(.36-.52*seed,.51+.16*seed);
    float2 dir=float2(-.916515,-.4);
    float tail=age*.48-dot(v,dir);
    float h=dot(v,float2(-dir.y,dir.x));
    float fade=smoothstep(0,.27,age)*(1-smoothstep(.74,1.45,age));
    float w=.00135+.42*pixel;
    float dart=exp2(-(h*h+tail*tail)*58000);
    float trail=exp2(-h*h/(w*w)-max(0,tail)*26)*smoothstep(-w,w,tail);
    return float3(.44,.84,1.25)*fade*(dart+trail*.62);
}

// A passing family of swifts in the far sky. The wing tips sweep back
// on the upstroke. Short glides interrupt each wing beat independently.
float3 swifts(float3 c,float2 p,float pixel) {
    float t=Time-1.6;
    float flightIndex=floor(t/41);
    float age=t-flightIndex*41;
    [branch] if(age>13) return c;
    float2 center=float2(.89-.189*age,.29+.033*sin(.79*age+3.1)+.03*Hash(float2(flightIndex,5)));
    float2 v=p-center;
    [branch] if(abs(v.x)>.33 || abs(v.y)>.16) return c;
    float dark=0;
    [unroll] for(int j=0;j<5;j++) {
        float rnd=Hash(float2(31+j,47+flightIndex));
        float a=age*(11+4*rnd)+j*3.1;
        float glide=smoothstep(-.4,.62,sin(1.8*age+j*4));
        float2 offset=float2(j*.051+.012*sin(age+j)+.011*rnd,j*(j%2==0?.015:-.018));
        offset.y+=.018*sin(age*1.63+j*17)+.002*glide*sin(a);
        float2 q=v-offset;
        float span=.0135+.006*rnd;
        float bank=.15+.19*sin(age*2.7+j*3);
        q.y+=q.x*bank;
        float u=abs(q.x)/span;
        float wing=lerp(.15,.55*sin(a),glide);
        float h=q.y-span*(u*wing+.18*sin(3.14*saturate(u)));
        float thick=span*(.114+.054*exp2(-u*16))*(1-saturate(u*u));
        float shape=saturate(.5+(thick-abs(h))/pixel)*saturate(2*thick/pixel);
        float2 body=(q+float2(.062,.025)*span)*float2(.69,1);
        float breast=saturate(.5+(.21*span-length(body))/pixel);
        dark=max(dark,max(breast,shape)*(.65+.2*rnd));
    }
    float fade=smoothstep(0,1.6,age)*(1-smoothstep(11,13,age));
    return lerp(c,float3(.029,.053,.114),dark*fade);
}

float3 sky(float3 ray) {
    ray.z+=clamp(-WorldToClip[2][3],0,.16)*.95;
    float2 p=planeAt(ray,-26500)/13000;
    float pixel=2*(CameraOrigin.x+26500)*Screen.z/(13000*max(.1,abs(WorldToClip[1][0])));
    float2 q=p-float2(-.232,.291);
    float d=length(q);
    float3 c=lerp(float3(.013,.029,.127),float3(.002,.006,.034),smoothstep(.23,.71,p.y));
    float twilight=exp2(-abs(p.y-.076)*9);
    c+=float3(.235,.104,.28)*twilight;
    c+=float3(.029,.049,.12)*exp2(-abs(p.y-.18)*6);
    float skyFade=smoothstep(.13,.38,p.y)*smoothstep(.075,.17,d);
#ifdef SKY_AURORA
    c+=polar(p,pixel);
#elif defined(SKY_KINGDOM)
    c+=cosmos(p,pixel);
#elif defined(SKY_SOLSTICE)
    c+=polar(p,pixel)*(.86-.62*smoothstep(-.44,.15,p.x))
        +cosmos(p,pixel)*(.26+.67*smoothstep(-.56,.04,p.x));
#else
    c+=float3(.029,.098,.21)*Fbm(p*float2(4,11),4)*skyFade;
#endif
    c+=skyFade*(sidereal(p,pixel,13,1)+sidereal(p,pixel,32,0)+meteor(p,pixel));
    float r=.0791;
    float limb=abs(d-r);
    c+=float3(.089,.238,.42)*exp2(-5*d)+float3(.28,.68,.79)*exp2(-limb*36);
    c+=float3(.019,.053,.08)*exp2(-abs(d-.145)*61);
    [branch] if(d<r+pixel)
        c=lerp(lunar(q/r,pixel/r),c,smoothstep(r-pixel,r+pixel,d));
    ray.z+=.047;
    c=swifts(c,p,pixel);
    c=peaks(c,ray,d*1.34);
    float2 veil=(p-float2(-.16,.08))/float2(.19,.07);
    return c*float3(.83,.88,1)+float3(.13,.108,.16)*exp2(-dot(veil,veil));
}

float lunarSpill(float3 ray) {
    ray.z+=clamp(-WorldToClip[2][3],0,.16)*.95;
    float2 q=planeAt(ray,-26500)/13000-float2(-.232,.291);
    return .18+.82*smoothstep(.071,.125,length(q));
}

// The streaks accelerate downwards. A foam fringe gathers along broken edges.
float3 fall(float3 scene,float3 ray,float x,float y,float lip,float width,float height,float seed) {
    float2 w=planeAt(ray,x)-float2(y,lip);
    float v=-w.y/height;
    if(v<-.05 || v>1.3 || abs(w.x)>width*1.6)return scene;
    float t=Time+seed;
    float f=sqrt(saturate(v)+.065);
    float u=w.x/width/(.97+.19*v);
    float a=Noise(float2(u*6,seed));
    float b=Noise(float2(u*20,v*2-t*.43));
    float wave=.02*sin(24*f-6*t+u*5)+.043*(b-.5);
    float2 q=float2(u+wave*.69+sin(v*12+u*3)*.024,f-.214*t);
    float runs=Noise(q*float2(7,4));
    float streak=Fbm(q*float2(15,9),3);
    float spray=Noise(q*float2(38,23));
    float core=saturate(.21+.21*a+.43*streak+.21*runs+.24*b);
    float edge=1-smoothstep(.72,1.04,abs(u)+wave+.12*(spray-.5));
    float opacity=smoothstep(-.012,.025,v+.024*a)*edge*(1-smoothstep(.68,1.16,v-.07*b));
    float veins=smoothstep(.58,.8,streak*.56+spray*.25+a*.19);
    float3 col=lerp(float3(.018,.126,.24),float3(.118,.58,.68),saturate(core*2-1.08));
    col+=float3(.36,.72,.69)*(veins*.84+.30*smoothstep(.78,.97,a)+.16*smoothstep(.8,1.0,abs(u)));
    col+=float3(.12,.21,.23)*smoothstep(.42,.93,v);
    col+=float3(.58,.88,.86)*(.65+.25*spray)*exp(-45*abs(v-.018+.012*b));
    return lerp(scene,col,opacity*.97);
}

float4 Aura(ShapeIn i) {
    float2 p=i.uv*2-1;
    float a=dot(p,p);
    float h=(exp(-7*a)*.6+exp(-38*a)*.42+exp(-310*p.y*p.y-9*p.x*p.x)*.19);
    return float4(Params[0].rgb*h*Params[0].w*(.95+.05*sin(Time*3+round(Center.y+CameraOrigin.y)*.013)),1);
}

#define FESTIVAL_STYLE 2.0
// The cloth, rings and pendant share one frame. Width is the full pixel
// footprint in local units. A narrow thread loses coverage as it recedes.
float silkThread(float d,float radius,float width) {
    return saturate(.5+(radius-abs(d))/width)*min(1,2*radius/width);
}

// Styles 0, 1 and 2 are unpainted paper, court red and gilded festival silk.
// RGB includes the light spilling beyond the silhouette. Alpha occludes sky.
float4 silk(float2 p,float aa,float k,float t,float style,float halo) {
    float width=max(.003,aa*1.14);
    float court=step(.5,style);
    float dye=style>1.5 ? .49+.50*smoothstep(.15,.83,k) : court;
    float phase=31*k+t*1.26;
    float sway=sin(phase);
    float wick=sin(phase*2.9);
    float light=1+.038*wick+.021*sway;

    // A broad crown and a gathered mouth. The hoop curves upwards as
    // viewed from below. Compress the painted panels towards the sides.
    float x=abs(p.x);
    float y=p.y-.12+.11*p.x*p.x;
    float h=.86-.05*court+.074*(k-.5);
    float v=clamp(y/h,-1,1);
    float r=.66+.068*v-.116*v*v+.085*court*(1-v*v);
    float u=p.x/r;
    float side=abs(u);
    float seam=abs(y)-h;
    float edge=max(x-r,seam)+.46*max(0,.085-abs(x-r-seam));
    float cover=saturate(.5-edge/width);
    float turn=.055*sway;
    float rib=silkThread((abs(u-turn)-.625)*r,.03,width);
    float shade=1-.55*rib-.31*smoothstep(.72,1,side);
    float heat=exp2(-3.1*u*u-4.1*(v+.46)*(v+.46));
    float3 vermilion=lerp(float3(1.48,.57,.115),float3(.62,.012,.008),dye);
    float3 cloth=vermilion*(1-.38*v)+float3(2.1,1.58,.44)*heat*light;
    // The folded paper is visible close up. Filter it away at match distance.
    float fold=cos(42*v)*(1-smoothstep(.022,.069,width));
    cloth*=1+.044*fold;
    cloth*=shade*(1-.47*smoothstep(.74,1,abs(v)));

    // Embossed gold border and the bridge's diamond on the front panel.
    float3 brass=float3(.27,.064,.014)+float3(1.32,.68,.11)*saturate(.79-.82*side-.33*u);
    float band=silkThread(seam+.059,.086,width);
    float piping=silkThread(seam+.129,.021,width);
    float jewel=abs(u-turn)*.82+abs(v-.19);
    float crest=silkThread((jewel-.34)*.56,.026,width);
    cloth=lerp(cloth,float3(.41,.021,.009),court*saturate(.5+(.34-jewel)*.56/width)*.78);
    cloth=lerp(cloth,brass,band*(.68+.32*court));
    cloth=lerp(cloth,float3(2.4,1.23,.28),court*max(crest,piping));
    float hoop=silkThread(seam+.011,.043,width);
    cloth=lerp(cloth,float3(.21,.041,.013),hoop);

    // Pendant swings from the centre of the lower ring. Tie its top into
    // the ring even when the lightest thread is below one pixel.
    float drop=-y-h;
    float cord=p.x-.23*drop*sway;
    float tuft=silkThread(cord,.068+.18*saturate(drop),width)
               *saturate(.5+min(drop,.53-drop)/width)*court;
    float3 thread=lerp(float3(.82,.072,.026),brass,silkThread(drop-.159,.055,width));
    float3 rgb=cloth*cover+thread*tuft*(1-cover);
    float alpha=cover+tuft*(1-cover);

    float2 glow=p-float2(.024*wick,-.26);
    rgb+=float3(.31,.072,.012)*halo*(1-.92*alpha)*exp2(-.49*dot(glow,glow))*light;
    return float4(rgb,alpha);
}

// Small paper lights rise behind the roofs. Sample one moving cell per ray.
// Stagger whole rows, then jitter their contents. At the nearest possible
// cell boundary the halo has already faded to zero.
float3 procession(float3 ray,float x) {
    float2 w=planeAt(ray,x);
    [branch] if(w.y<480 || w.y>9000) return 0;
    float2 g=(w-float2(-17,42)*Time)/float2(358,321);
    g.x+=Hash(float2(floor(g.y),57));
    float2 id=floor(g);
    float2 jitter=Hash2(id+83)-.5;
    float2 p=(frac(g)-.5-jitter*.65)*float2(358,321);
    float k=Hash(id+23);
    p.x+=10*sin(k*31+Time*.39);
    float r2=dot(p,p);
    [branch] if(r2>=2601) return 0;

    // Three unequal plumes with a shared wind. Evaluate on the centre of
    // the light, so a lantern passing out of a plume fades as a whole.
    float2 c=w-p;
    float wind=.34*c.y+227*sin(c.y*.002-Time*.096);
    float u=c.x+wind;
    float spread=375+.099*c.y;
    float gap=min(abs(u+3370),min(abs(u-2020)*1.45,abs(u-4790)*.79));
    float plume=1-smoothstep(.35,1.97,gap/spread);
    float weight=smoothstep(.31,.83,k+.55*plume-.45)*(.18+.82*plume);
    ray.z+=clamp(-WorldToClip[2][3],0,.16)*.95;
    float2 moon=planeAt(ray,-26500)/13000-float2(-.232,.291);
    weight*=smoothstep(.077,.115,length(moon));
    weight*=smoothstep(510,1050,c.y)*(1-smoothstep(5300,8940,c.y));

    // A soft core survives at a few pixels. Keep the amber halo dim so
    // the warm lights remain distinct from the white stars behind them.
    float size=9+11*(jitter.y+.5);
    float d=(1.34*p.x*p.x+.76*p.y*p.y)/(size*size);
    float light=exp2(-1.45*d)+.18*exp2(-.0029*r2);
    return float3(1,.22+.22*k,.077)*light*weight*(1-smoothstep(1700,2601,r2));
}

// A release above each bank. Both lights share the row's drift, with
// a smaller companion that sometimes lags behind the taller one.
float3 releasePair(float3 c,float3 ray,float x) {
    float2 w=planeAt(ray,x);
    [branch] if(w.y<210 || w.y>2420 || abs(w.x)<900 || abs(w.x)>3620) return c;
    float east=step(0,w.x);
    float g=(w.y-Time*59)/805+.27*east;
    float id=floor(g);
    float k=Hash(float2(id,92+east));
    float height=w.y-(frac(g)-.5)*805;
    float axis=lerp(-2710,2110,east)+468*k-.23*(height-680)+55*sin(Time*.44+17*k);
    float dx=w.x-axis;
    float twin=step(150,dx);
    float2 p=float2(dx-302*twin,w.y-height+(37+146*sin(32*k))*twin);
    float altitude=w.y-p.y;
    float lift=smoothstep(360,580,altitude)*(1-smoothstep(1640,2210,altitude));
    float r=lerp(68+16*k,37+9*k,twin)*lift;
    [branch] if(r<3 || dot(p,p)>=22500) return c;
    float2 q=p/r;
    q.x+=q.y*.093*sin(17*k+Time*.53+twin);
    float width=2*(CameraOrigin.x-x)*Screen.z/max(.01,abs(WorldToClip[1][0])*r);
    // Taper the light independently of the paper. Both the spill and its
    // slope reach zero at the nearest shared boundary, 150 cm away.
    float halo=1-smoothstep(24,150,length(p));
    float4 lamp=silk(q,width,frac(k+.57*twin),Time,FESTIVAL_STYLE,halo);
    float strength=.86*smoothstep(.04,.31,lift);
    return c+strength*(lamp.rgb-c*lamp.a);
}

// The cell travels with the wind. Its centre has room for the entire
// silhouette and halo, including the sway at the edge of a crowded row.
float3 flotilla(float3 c,float3 ray,float x,float seed,float layer,float opacity) {
    float2 w=planeAt(ray,x);
    [branch] if(w.y<60 || w.y>8200) return c;
    float2 span=lerp(float2(1030,970),float2(1550,1510),layer);
    float2 g=(w-float2(-21,62+18*layer)*Time)/span+float2(seed,.31*seed+.24-.19*layer);
    g.x+=Hash(float2(floor(g.y),seed));
    float2 id=floor(g);
    float k=Hash(id+seed);
    [branch] if(k<.24+.045*layer) return c;
    float2 p=(frac(g)-.5-(Hash2(id+9)-.5)*.46)*span;
    float phase=Hash(id+42);
    float breeze=sin(Time*.42+phase*19);
    p.x+=32*breeze;
    float2 centre=w-p;
    float r=lerp(46,64,phase)*(1+.69*layer);
    // The party launches from the two banks. Leave centre air quiet.
    float banks=smoothstep(520,1370,abs(centre.x));
    float high=smoothstep(1230,2150,centre.y);
    float rise=smoothstep(510,865,centre.y);
    float scale=rise*lerp(lerp(.08,.57,banks),lerp(.21,1,banks),layer);
    scale=lerp(scale,1,high);
    if(scale<.06) return c;
    r*=scale;
    float2 q=p/r;
    float d=dot(q,q);
    [branch] if(d>10.24) return c;
    float tilt=.11*breeze+.048*sin(Time*.81+31*k);
    q+=float2(q.y,-q.x)*tilt;
    float width=2*(CameraOrigin.x-x)*Screen.z/max(.01,abs(WorldToClip[1][0])*r);
    float4 lamp=silk(q,width,Hash(id+14),Time,FESTIVAL_STYLE,lunarSpill(ray));
    // A drifting cinder below the occasional burner.
    if(layer>.5 && k>.71) {
        float a=frac(.39*Time+phase);
        float2 spark=q-float2(.36*sin(phase*46+Time*.83)*a,-1.24-1.42*a);
        float radius=.056+.44*width;
        lamp.rgb+=float3(1,.32,.045)*exp2(-dot(spark,spark)/(radius*radius))*4*a*(1-a);
    }
    // Test the whole lamp at its centre. Near paper can cross the moon.
    ray.yz+=p*float2(1,-1)*(-ray.x)/(CameraOrigin.x-x);
    ray.z+=clamp(-WorldToClip[2][3],0,.16)*.95;
    float2 moon=planeAt(ray,-26500)/13000-float2(-.232,.291);
    float weight=opacity*lerp(smoothstep(.085,.12,length(moon)),1,layer)
        *smoothstep(.06,.23,scale)*(1-smoothstep(6300,7700,centre.y))
        *(1-smoothstep(6,10.24,d));
    return c+weight*(lamp.rgb-c*lamp.a);
}

// The sheltered bank below each cluster of pines holds a little pocket
// of gold-green light. The higher current carries fewer insects.
float3 fireflies(float3 ray,float3 world) {
    [branch] if(world.x>=-1220) return 0;
    float2 w=planeAt(ray,-1220);
    float2 span=float2(292,245);
    float2 g=w/span;
    float2 cell=floor(g);
    float k=Hash(cell+57);
    float2 p=(frac(g)-.5-(Hash2(cell)-.5)*.37)*span;
    float t=Time*(.51+.33*k)+k*57;
    p+=float2(35*sin(t)+12*cos(3*t),33*cos(1.42*t)+7*sin(t*3));
    float d=dot(p,p);
    [branch] if(d>1156) return 0;
    float2 nest=(w-p);
    float y=abs(nest.x);
    float bank=smoothstep(2080,3610,y)*(1-smoothstep(5100,6660,y));
    float lift=nest.y+.14*(3680-y)+227;
    float zone=exp2(-lift*lift*.00000185)*bank;
    float gorge=.43*smoothstep(0,660,-nest.y)*(1-smoothstep(1250,2200,-nest.y));
    float pulse=smoothstep(.03,.93,sin(2.07*t+.55*sin(.51*Time+21*k)));
    float value=(zone+gorge)*(.073+.927*pulse)*smoothstep(.06,.33,k);
    float shape=3.1*exp2(-.063*d)+.32*exp2(-.0043*d);
    return lerp(float3(.41,.98,.44),float3(1,.57,.082),k)*value*shape
        *(1-smoothstep(810,1156,d));
}

float3 sprayMist(float2 p,float h) {
    float2 q=p*float2(.003,.0037);
    float n=Fbm(q+float2(.09,.47)*Time,4);
    float y=(p.y-h)*.0023;
    float w=exp2(-y*y);
    float d=Noise(q*float2(18,10)+float2(0,-1.7*Time));
    return float3(.115,.305,.355)*w*(.27+.9*n*n+.58*smoothstep(.75,.95,d));
}

#ifdef MATCH
Texture2D<float> FighterDepth : register(t11);

// The glass is self-lit. The scene lights still illuminate the metalwork.
float3 litGlass(float3 c, float3 w, float3 origin, float size) {
    float3 q=(w-origin)/size;
    if(abs(q.x)<54 && abs(q.y)<48.5 && q.z>14 && q.z<137) {
        float2 t=abs(float2(q.y/48,(q.z-76)/62));
        float hot=saturate(1-.52*dot(t,t));
        return lerp(float3(1.6,.51,.09),float3(4.5,3.1,1.26),hot);
    }
    return c;
}

bool insidePart(float3 w,float3 lo,float3 hi) {
    return all(w>=lo-.5) && all(w<=hi+.5);
}

float3 spring(float3 c,float3 w,float3 ray,float pixel) {
    float2 q=w.xy-float2(-1820,0);
    float h=saturate((338-w.z)/206);
    float v=sqrt(h);
    float2 radial=q/float2(318+96*v,527+84*v);
    float r=length(radial);
    if(w.z>133 && w.z<=339 && q.x>50 && r>.97 && r<1.014 && radial.x>.272) {
        float a=atan2(radial.y,radial.x);
        float u=a*8;
        float f=Noise(float2(u*2,v*2-Time*1.6));
        float lines=Noise(float2(u*5,v*3-Time*2.9));
        float layers=.37*f+.32*lines+.31*Noise(float2(u*.88,4));
        float foam=exp(-h*12)+exp(-abs(1-h)*9);
        float3 water=lerp(float3(.018,.138,.215),float3(.17,.61,.7),smoothstep(.21,.89,layers));
        water+=float3(.15,.35,.37)*foam*(.42+.58*lines);
        return water*.83;
    }
    bool upper=abs(w.z-330)<1.4 && length(q/float2(252,460))<1.01;
    float2 p=w.xy-float2(-1430,0);
    float radius=length(p/float2(816,1121));
    if(upper || (abs(w.z-132)<1.4 && radius<1.006)) {
        float phase=length(q/float2(414,611));
        float aa=saturate(28*abs(ray.z)/pixel);
        float f=Noise(p*float2(.013,.003)+float2(-Time*.64,0));
        float ripple=sin(17*phase-Time*2.7+f*3.1+Noise(p*.008+Time*.28));
        // Reflect the sky about the pool plane. Dampen waves at shallow angles.
        float3 reflected=reflect(ray,normalize(float3((f-.5)*.045,ripple*.016,1)));
        float3 skyTint=sky(reflected);
        float ring=exp(-abs(phase-1)*15);
        float jet=length(float2(q.x,abs(q.y)-858));
        float splash=exp(-jet*.011)*(.4+.6*smoothstep(.35,.8,f));
        ring+=splash*(1+.5*sin(jet*.072-Time*6));
        float3 water=lerp(float3(.009,.122,.18),float3(.022,.324,.41),f);
        water+=.36*skyTint+float3(.009,.026,.031)*ripple*aa;
        water+=float3(.22,.58,.64)*ring*(.32+.68*f);
        water+=float3(.086,.26,.31)*smoothstep(.84,1,radius);
        return water;
    }
    return c;
}

#define PLAIN_PAVING 1
// The deck and the side view share the same paving joints. Filter each
// motif along its own gradient, especially at grazing angles.
float stoneJoint(float y,float pixel) {
    float edge=abs(frac(y/295+.5)-.5)*295;
    return (1-smoothstep(0,4+pixel,edge))*saturate(6/pixel);
}

#define TRIAL 5
// The light stays on the stones when the camera moves. Positive Y is screen left.
// The same opening in the cloud cover lights the pavement and the distant haze.
bool onDeck(float3 w) {
    return abs(w.y)<=2500.5 && w.x>=-2410.5 && w.x<411 && w.z>=-110 && w.z<.5;
}

float opening(float u) {
    float a=exp2(-u*u);
    float v=(u-.56)*3.1;
    return a*(.96-.42*exp2(-v*v));
}

float3 marbleLight(float3 c,float3 w,float footprint) {
    float u=(w.y+.32*w.x-545)/1090;
    float l=opening(u);
    float front=smoothstep(-2350,100,w.x);
    float sky=exp2(-abs(w.x+1120)*.0015);
    float3 shadow=float3(.66,.69,.79)+.16*front;
    float3 lit=c*(shadow+float3(.27,.40,.46)*l);
    // A broad reflection in the back half leaves the landing area clear.
    lit+=float3(.10,.158,.18)*sky*l;
    float edge=smoothstep(2080,2499,abs(w.y));
    lit+=float3(.04,.04,.05)*edge;
    return lerp(c,lit,Strength);
}

float3 valleyLight(float3 c,float3 w,float2 pixel) {
    if(w.x<-7250 && w.x>-15100) {
        float3 n=SceneNormal(pixel);
        float sky=saturate(dot(n,float3(-.25,.78,.57)));
        float roof=smoothstep(850,2350,w.z);
        float deep=smoothstep(8000,12600,-w.x);
        float windows=smoothstep(.015,.16,c.r-c.g);
        float3 wall=c*float3(.38,.43,.66);
        float grazing=sky*sky*sky;
        wall+=float3(.119,.215,.36)*grazing*(.075+.925*roof);
        float air=exp2(-abs(w.z-440)*.0023);
        wall+=float3(.032,.050,.092)*air*(.48+.52*deep);
        wall+=float3(.045,.054,.072)*deep*roof;
        if(abs(w.x+9220)<310 && abs(w.y-1907)<2543) {
            float cap=1-smoothstep(0,68,abs(w.z-280));
            wall+=float3(.043,.079,.12)*cap;
        }
        c=lerp(c,wall,Strength*(1-windows));
    }
    if(w.x<-1800 && w.x>-7150 && abs(w.y)>2100 && !onDeck(w)) {
        float3 n=SceneNormal(pixel);
        float top=smoothstep(.48,.98,n.z);
        float edge=saturate(.6*n.y+.6*n.z);
        float3 fill=c*float3(.61,.68,.86)+float3(.042,.117,.17)*top*edge;
        c=lerp(c,fill,Strength*smoothstep(-2100,0,w.z));
    }
    return c;
}

float3 vaultLight(float3 c,float3 w) {
    if(w.z>=0 || w.z < -2250 || abs(w.y)>2501 || w.x< -2411 || w.x>425) return c;
    float2 p=float2(abs(w.y),w.z);
    float arc=length(float2(.923*p.x,w.z+1940));
    float3 light=c;
    if(w.x>=285) {
        float jewel=exp2(-length((p-float2(0,-368))/float2(226,253)));
        float gold=smoothstep(.08,.26,c.r-c.b);
        float glint=exp2(-abs(w.y-750)*.0035)+.52*exp2(-abs(w.y+810)*.006);
        float3 face=c*float3(.66,.62,.78);
        face+=float3(.012,.14,.245)*jewel;
        face*=.82+.18*smoothstep(-260,-510,w.z);
        face+=float3(.014,.019,.04)*exp2(-abs(arc-1490)*.013);
        float3 trim=c*(.83+glint*1.14)+float3(.14,.16,.15)*glint;
        light=lerp(face,trim,gold);
        if(w.z>-110) light=c*float3(.89,.94,1.05);
    } else if(arc>1380 && arc<1690 && p.x<1820) {
        // Indirect blue light from the ravine, blocked under the keystone.
        float bounce=smoothstep(-340,-1750,w.z);
        light=c*float3(.34,.48,.72)+float3(.018,.091,.157)*bounce;
    }
    return lerp(c,light,Strength);
}

float3 shaft(float3 c,float3 ray,float3 w) {
    // Stay behind the deck and away from the fighter plane.
    if(w.x>-5300) return c;
    float2 v=planeAt(ray,-7250);
    float u=(-v.x-.33*v.y-463)/1180;
    float beam=opening(u);
    float altitude=smoothstep(-1150,480,v.y)*(1-smoothstep(820,2450,v.y));
    float mist=beam*altitude*smoothstep(5300,11700,-w.x);
    ray.z+=clamp(-WorldToClip[2][3],0,.16)*.95;
    float2 q=planeAt(ray,-26500)/13000-float2(-.232,.291);
    float slope=q.x/max(.07,-q.y);
    float3 light=float3(.056,.10,.126)*mist;
    float a=smoothstep(-.77,-.32,slope)*(1-smoothstep(-.32,.08,slope));
    float b=smoothstep(.03,.24,slope)*(1-smoothstep(.26,.46,slope));
    float t=smoothstep(.6,.69,slope)*(1-smoothstep(.69,.94,slope));
    float falloff=smoothstep(.07,.17,-q.y)*(1-smoothstep(.2,.52,-q.y));
    light+=float3(.097,.154,.207)*(a*.46+b+.41*t)*falloff*smoothstep(5550,15750,-w.x);
    return c+Strength*light;
}

// The fighters move on X=0. Sample their silhouette in a small area around
// the casting point, in cm. Keep the kernel fixed as the camera moves.
float casterCoverage(float y,float height,float radius,float spread) {
    float4 clip=mul(float4(float3(0,y,height)-CameraOrigin.xyz,1),WorldToClip);
    if(clip.w<=0) return 0;
    float2 scale=Screen.xy*float2(.5,-.5)/clip.w;
    float2 center=clip.xy*scale+.5*Screen.xy;
    float2 across=WorldToClip[1].xy*scale*radius;
    float2 up=WorldToClip[2].xy*scale*spread;
    float cover=0;
    // A tent across the caster. Stagger the height to soften the transition
    // when an ankle leaves the ground, without temporal noise or a history.
    [unroll] for(int j=-7;j<=7;j++) {
        float h=frac((j+7)*.381966+.326238)*2-1;
        float2 px=center+across*(j*.125)+up*h;
        float z=FighterDepth.Load(int3(floor(px),0));
        float distanceFromPlane=abs(TimeDepth.z/max(z-TimeDepth.y,1e-7)-clip.w);
        float hit=z>0 ? 1-smoothstep(115,255,distanceFromPlane) : 0;
        cover+=hit*((8-abs(j))/64.);
    }
    return cover;
}

float3 groundLight(float3 c,float3 w) {
    // Limit depth reads to the strip around the actual fight plane.
    float contact=0;
    [branch] if(abs(w.x)<164) {
        float feet=casterCoverage(w.y,22,82,20);
        contact=.88*feet*exp2(-w.x*w.x/5100);
    }
    float cast=0;
    [branch] if(w.x>-50 && w.x<380) {
        // The moon is behind the stage on screen left (+Y). Walk back up
        // the light ray to the caster. Wider penumbra for higher body parts.
        float h=max(15,w.x*1.14);
        float body=casterCoverage(w.y+.62*h,h,65+.27*h,15+.16*h);
        float fade=smoothstep(-50,30,w.x)*(1-smoothstep(140,380,w.x));
        cast=.64*body*fade;
    }
    // Leave some skylight in the deepest part of the footprint.
    float shade=1-(1-contact)*(1-cast);
    return c*(1-float3(1,.93,.79)*shade);
}

static const uint4 BridgeField[192] = {
    uint4(0x00000056u,0x00000000u,0x00000000u,0x00000000u),
    uint4(0x00000000u,0x00000000u,0x00000000u,0x11000000u),
    uint4(0x00000011u,0x00000000u,0x00000000u,0x00000000u),
    uint4(0x00000000u,0x00000000u,0x00000000u,0x65000000u),
    uint4(0x00000057u,0x00000000u,0x00000000u,0x00000000u),
    uint4(0x00000000u,0x00000000u,0x00000000u,0x42110000u),
    uint4(0x00001124u,0x00000000u,0x00000000u,0x00000000u),
    uint4(0x00000000u,0x00000000u,0x00000000u,0x75000000u),
    uint4(0x44444477u,0x44444444u,0x44444444u,0x44444444u),
    uint4(0x44444444u,0x44444444u,0x44444444u,0x69655444u),
    uint4(0x44455696u,0x44444444u,0x44444444u,0x44444444u),
    uint4(0x44444444u,0x44444444u,0x44444444u,0x77444444u),
    uint4(0x33333367u,0x33333333u,0x22222233u,0x22222222u),
    uint4(0x22222222u,0x22222222u,0x23322222u,0x28533222u),
    uint4(0x22233482u,0x22222332u,0x22222222u,0x22222222u),
    uint4(0x22222222u,0x33222222u,0x33333333u,0x76333333u),
    uint4(0x222222a7u,0x22222222u,0xbaabca22u,0x8888899au),
    uint4(0x88888888u,0x98888888u,0x41aba999u,0x14fffffbu),
    uint4(0xbfffff41u,0x999aba14u,0x88888899u,0x88888888u),
    uint4(0x9999aa98u,0x22acba99u,0x22222222u,0x7a222222u),
    uint4(0x222110b7u,0x12222222u,0x99bbeb01u,0x7777a99bu),
    uint4(0x77777777u,0x88887777u,0x38ecba99u,0x229ff801u),
    uint4(0x108ff922u,0x99abce83u,0x77778888u,0x77777777u),
    uint4(0xb9aa99a8u,0x10ddcbbbu,0x22222221u,0x7b011222u),
    uint4(0x333331a6u,0x33333333u,0x3565da13u,0x44457774u),
    uint4(0x44444444u,0x76555554u,0x3ffdb987u,0x223a2112u),
    uint4(0x2112a322u,0x78abdff3u,0x45555566u,0x44444444u),
    uint4(0x53533595u,0x31d88574u,0x33333333u,0x6a133333u),
    uint4(0x234451a6u,0x44322222u,0x4495c915u,0x33337254u),
    uint4(0x33333332u,0x87654433u,0x66568bb9u,0x03234121u),
    uint4(0x12143230u,0x9bb86566u,0x33445578u,0x33333333u),
    uint4(0x23466784u,0x51ad6596u,0x22222344u,0x6a154433u),
    uint4(0x355152a6u,0x07533333u,0x3548a926u,0x22225536u),
    uint4(0x22222222u,0x9a865433u,0x53345456u,0x02224578u),
    uint4(0x87542220u,0x65454335u,0x33456899u,0x22222222u),
    uint4(0x23575253u,0x629b8493u,0x33333570u,0x6a251553u),
    uint4(0x25518695u,0x27422122u,0x78879876u,0x11125423u),
    uint4(0x32222111u,0x44798643u,0x22111235u,0x0323b853u),
    uint4(0x358b3230u,0x53211122u,0x34689744u,0x21122223u),
    uint4(0x41664435u,0x668a7866u,0x22122472u,0x59681552u),
    uint4(0x5772cb75u,0x2a744444u,0x775868dau,0x11125431u),
    uint4(0x43221111u,0x23546975u,0x11111111u,0x22397532u),
    uint4(0x23579322u,0x11111111u,0x57964532u,0x21112234u),
    uint4(0x31565615u,0xad897665u,0x443447a2u,0x57cc2775u),
    uint4(0x37429964u,0x25632222u,0x655557a7u,0x11114447u),
    uint4(0x75322111u,0x01135469u,0x11100000u,0x22696432u),
    uint4(0x23469622u,0x00000111u,0x96453110u,0x11122357u),
    uint4(0x55453663u,0x7a766668u,0x22223662u,0x46992473u),
    uint4(0x49006854u,0x03743233u,0x62234693u,0x11112534u),
    uint4(0x78642211u,0x00011353u,0x42110000u,0x14a65444u),
    uint4(0x44456a41u,0x00001124u,0x35211000u,0x11224687u),
    uint4(0x68433473u,0x39643374u,0x33234730u,0x45860094u),
    uint4(0x24689653u,0x76421112u,0x3223457au,0x11113546u),
    uint4(0x54974321u,0x00000113u,0x02333110u,0x28986543u),
    uint4(0x34568a82u,0x01133320u,0x31100000u,0x22357945u),
    uint4(0x18412442u,0xa7543364u,0x21112467u,0x35698642u),
    uint4(0x22369543u,0x43211111u,0x1122346bu,0x11112524u),
    uint4(0x24468532u,0x10000001u,0x76431232u,0x5b966545u),
    uint4(0x545669b5u,0x23213457u,0x10000001u,0x23586442u),
    uint4(0x56411222u,0xb6532244u,0x11111234u,0x34596422u),
    uint4(0x11148543u,0x21111111u,0x1112345au,0x22112544u),
    uint4(0x01254964u,0x33100000u,0x65446531u,0x87665676u),
    uint4(0x67656677u,0x13564456u,0x00000133u,0x46945210u),
    uint4(0x15211122u,0xa5432235u,0x11111112u,0x24584111u),
    uint4(0x11148442u,0x11110000u,0x11123459u,0x42212641u),
    uint4(0x00125387u,0x41331000u,0x34675446u,0x44333333u),
    uint4(0x33333344u,0x64457643u,0x00013314u,0x78352100u),
    uint4(0x36211224u,0x95432226u,0x00001111u,0x24484111u),
    uint4(0x00038432u,0x10000000u,0x11112359u,0x74322431u),
    uint4(0x00011448u,0x36413210u,0x12224665u,0x22222221u),
    uint4(0x12222222u,0x56642221u,0x01231463u,0x84411000u),
    uint4(0x25212347u,0x95421114u,0x00000001u,0x23483000u),
    uint4(0x00038432u,0x00000000u,0x11112349u,0x77433652u),
    uint4(0x00000134u,0x66464131u,0x11111234u,0x11111111u),
    uint4(0x11111111u,0x43211111u,0x13136466u,0x43100000u),
    uint4(0x45223477u,0x94321113u,0x00000000u,0x23483000u),
    uint4(0x00038432u,0x00000000u,0x11112349u,0x47743442u),
    uint4(0x21000013u,0x24654523u,0x11111112u,0x11111100u),
    uint4(0x00111111u,0x21111111u,0x32545642u,0x31000012u),
    uint4(0x55234774u,0x94321112u,0x00000000u,0x23483000u),
    uint4(0x00037431u,0x00000000u,0x11112349u,0x24674442u),
    uint4(0x13100001u,0x12247464u,0x00011111u,0x11010000u),
    uint4(0x00001011u,0x11111000u,0x46474221u,0x10000131u),
    uint4(0x55347642u,0x94321112u,0x00000000u,0x13483000u),
    uint4(0x00037331u,0x00000000u,0x11112349u,0x13486421u),
    uint4(0x51310000u,0x11123664u,0x00000011u,0x00000000u),
    uint4(0x00000000u,0x11000000u,0x46632111u,0x00001315u),
    uint4(0x44468431u,0x94321112u,0x00000000u,0x13373000u),
    uint4(0x00037331u,0x00000000u,0x11112349u,0x01448632u),
    uint4(0x45231000u,0x11111247u,0x00000000u,0x00000000u),
    uint4(0x00000000u,0x00000000u,0x74211111u,0x00013254u),
    uint4(0x47684410u,0x94321112u,0x00000000u,0x13373000u),
    uint4(0x00037331u,0x00000000u,0x21112349u,0x00144953u),
    uint4(0x74623200u,0x00111123u,0x00000000u,0x00000000u),
    uint4(0x00000000u,0x00000000u,0x32111100u,0x00232646u),
    uint4(0x35944100u,0x94321112u,0x00000000u,0x13373000u),
    uint4(0x00037331u,0x00000000u,0x22112349u,0x00014674u),
    uint4(0x36462310u,0x00001112u,0x00000000u,0x00000000u),
    uint4(0x00000000u,0x00000000u,0x21110000u,0x01326463u),
    uint4(0x48641000u,0x94322122u,0x00000000u,0x13373000u),
    uint4(0x00037331u,0x00000000u,0x32222349u,0x00012486u),
    uint4(0x23646231u,0x00000111u,0x00000000u,0x00000000u),
    uint4(0x00000000u,0x00000000u,0x11100000u,0x13264632u),
    uint4(0x68421000u,0x94322223u,0x00000000u,0x13373000u),
    uint4(0x00037331u,0x00000000u,0x53222349u,0x10001339u),
    uint4(0x11364613u,0x00000011u,0x00000000u,0x00000000u),
    uint4(0x00000000u,0x00000000u,0x11000000u,0x31646311u),
    uint4(0x93310001u,0x94322235u,0x00000000u,0x13373000u),
    uint4(0x00037331u,0x00000000u,0x74322349u,0x31000156u),
    uint4(0x11136460u,0x00000001u,0x00000000u,0x00000000u),
    uint4(0x00000000u,0x00000000u,0x10000000u,0x06463111u),
    uint4(0x65100013u,0x94322347u,0x00000000u,0x13373000u),
    uint4(0x00037331u,0x00000000u,0x96333449u,0x22000124u),
    uint4(0x11123745u,0x00000000u,0x00000000u,0x00000000u),
    uint4(0x00000000u,0x00000000u,0x00000000u,0x54732111u),
    uint4(0x42100022u,0x94433369u,0x00000000u,0x13373000u),
    uint4(0x00037331u,0x00000000u,0x48533449u,0x33100014u),
    uint4(0x01112465u,0x00000000u,0x00000000u,0x00000000u),
    uint4(0x00000000u,0x00000000u,0x00000000u,0x56421110u),
    uint4(0x41000133u,0x94433584u,0x00000000u,0x13373000u),
    uint4(0x00037331u,0x00000000u,0x48643449u,0x61310002u),
    uint4(0x00111255u,0x00000000u,0x00000000u,0x00000000u),
    uint4(0x00000000u,0x00000000u,0x00000000u,0x55211100u),
    uint4(0x20001316u,0x94434684u,0x00000000u,0x13373000u),
    uint4(0x00037331u,0x00000000u,0x46854459u,0x45220001u),
    uint4(0x00011127u,0x00000000u,0x00000000u,0x00000000u),
    uint4(0x00000000u,0x00000000u,0x00000000u,0x72111000u),
    uint4(0x10002254u,0x95445864u,0x00000000u,0x13373000u),
    uint4(0x00037331u,0x00000000u,0x24964459u,0x65131000u),
    uint4(0x00001124u,0x00000000u,0x00000000u,0x00000000u),
    uint4(0x00000000u,0x00000000u,0x00000000u,0x42110000u),
    uint4(0x00013156u,0x95446942u,0x00000000u,0x13373000u),
    uint4(0x00037331u,0x00000000u,0x15585459u,0x64522000u),
    uint4(0x00001112u,0x00000000u,0x00000000u,0x00000000u),
    uint4(0x00000000u,0x00000000u,0x00000000u,0x21110000u),
    uint4(0x00022546u,0x95458551u,0x00000000u,0x13373000u),
    uint4(0x00037331u,0x00000000u,0x125a6559u,0x36513100u),
    uint4(0x00000111u,0x00000000u,0x00000000u,0x00000000u),
    uint4(0x00000000u,0x00000000u,0x00000000u,0x11100000u),
    uint4(0x00131563u,0x9556a531u,0x00000000u,0x13373000u),
    uint4(0x00037332u,0x00000000u,0x01487559u,0x26452100u),
    uint4(0x00000111u,0x00000000u,0x00000000u,0x00000000u),
    uint4(0x00000000u,0x00000000u,0x00000000u,0x11100000u),
    uint4(0x00125462u,0x95578410u,0x00000000u,0x23473000u),
    uint4(0x00038432u,0x00000000u,0x01569659u,0x24661300u),
    uint4(0x00000011u,0x00000000u,0x00000000u,0x00000000u),
    uint4(0x00000000u,0x00000000u,0x00000000u,0x11000000u),
    uint4(0x00316642u,0x95696510u,0x00000000u,0x23483000u),
    uint4(0x00038432u,0x00000000u,0x0135a76au,0x12744310u),
    uint4(0x00000011u,0x00000000u,0x00000000u,0x00000000u),
    uint4(0x00000000u,0x00000000u,0x00000000u,0x11000000u),
    uint4(0x01344721u,0xa67a5310u,0x00000000u,0x23483000u),
    uint4(0x00038432u,0x00000000u,0x0024a86au,0x12545210u),
    uint4(0x00000001u,0x00000000u,0x00000000u,0x00000000u),
    uint4(0x00000000u,0x00000000u,0x00000000u,0x10000000u),
    uint4(0x01254521u,0xa68a4200u,0x00000000u,0x23483000u),
    uint4(0x00038442u,0x00000000u,0x0014897au,0x11366130u),
    uint4(0x00000001u,0x00000000u,0x00000000u,0x00000000u),
    uint4(0x00000000u,0x00000000u,0x00000000u,0x10000000u),
    uint4(0x03166311u,0xa7985100u,0x00000000u,0x24483000u),
    uint4(0x11149542u,0x11111111u,0x00146a8bu,0x11264331u),
    uint4(0x00000001u,0x00000000u,0x00000000u,0x00000000u),
    uint4(0x00000000u,0x00000000u,0x00000000u,0x10000000u),
    uint4(0x13346211u,0xb8a64100u,0x11111111u,0x24594111u),
    uint4(0x33369643u,0x33333333u,0x00137cabu,0x11263431u),
    uint4(0x00000000u,0x00000000u,0x00000000u,0x00000000u),
    uint4(0x00000000u,0x00000000u,0x00000000u,0x00000000u),
    uint4(0x13436211u,0xbac73100u,0x44444444u,0x35696444u),
    uint4(0x11118853u,0x11111111u,0x00125ed5u,0x11255521u),
    uint4(0x00000000u,0x00000000u,0x00000000u,0x00000000u),
    uint4(0x00000000u,0x00000000u,0x00000000u,0x00000000u),
    uint4(0x12555211u,0x5de52100u,0x11111111u,0x35871111u),
    uint4(0x22223664u,0x22222222u,0x00124f73u,0x11146522u),
    uint4(0x00000000u,0x00000000u,0x00000000u,0x00000000u),
    uint4(0x00000000u,0x00000000u,0x00000000u,0x00000000u),
    uint4(0x22564111u,0x37f42100u,0x22222222u,0x46632222u),
    uint4(0x00000674u,0x00000000u,0x11124e50u,0x01135712u),
    uint4(0x00000000u,0x00000000u,0x00000000u,0x00000000u),
    uint4(0x00000000u,0x00000000u,0x00000000u,0x00000000u),
    uint4(0x21753110u,0x05e42111u,0x00000000u,0x47600000u),
    uint4(0x00000674u,0x00000000u,0x10125e50u,0x01136603u),
    uint4(0x00000000u,0x00000000u,0x00000000u,0x00000000u),
    uint4(0x00000000u,0x00000000u,0x00000000u,0x00000000u),
    uint4(0x30663110u,0x05e52101u,0x00000000u,0x47600000u),
    uint4(0x00000674u,0x00000000u,0x10115e50u,0x01126603u),
    uint4(0x00000000u,0x00000000u,0x00000000u,0x00000000u),
    uint4(0x00000000u,0x00000000u,0x00000000u,0x00000000u),
    uint4(0x30662110u,0x05e51101u,0x00000000u,0x47600000u),
    uint4(0x00000563u,0x00000000u,0x00114b40u,0x00125503u),
    uint4(0x00000000u,0x00000000u,0x00000000u,0x00000000u),
    uint4(0x00000000u,0x00000000u,0x00000000u,0x00000000u),
    uint4(0x30552100u,0x04b41100u,0x00000000u,0x36500000u)
};

float bridgeBlock(uint2 p) {
    uint4 row=BridgeField[p.y*4u+(p.x>>5u)];
    uint word=row[(p.x>>3u)&3u];
    return float((word>>((p.x&7u)*4u))&15u);
}

float bridgeAO(float3 w) {
    [branch] if(w.x<285 || w.x>408 || abs(w.y)>2500 || w.z>-170 || w.z<-1940) return 1;
    float2 uv=clamp(float2(w.y+2540,-w.z-40)/40,0,float2(126.999,46.999));
    uint2 p=(uint2)uv;
    float2 t=frac(uv);
    float a=lerp(bridgeBlock(p),bridgeBlock(p+uint2(1,0)),t.x);
    float b=lerp(bridgeBlock(p+uint2(0,1)),bridgeBlock(p+uint2(1,1)),t.x);
    return 1-.04*lerp(a,b,t.y)*smoothstep(170,195,-w.z)*(1-smoothstep(1830,1940,-w.z));
}

float3 wash(float3 base,float3 w,float footprint,float row,float joint,float seam) {
    float depth=smoothstep(-2410,260,w.x);
    float y=(w.y-530+.33*w.x)/1280;
    float key=exp2(-1.6*y*y);
    float3 shade=lerp(float3(.29,.335,.50),float3(.65,.68,.78),depth);
    float3 c=base*(shade+float3(.61,.74,.85)*key*(.45+.55*depth));
    c*=1-.19*max(joint,seam);
    float roll=saturate(28/footprint);
    c+=float3(.10,.15,.19)*roll*(1-smoothstep(0,22+footprint,410-w.x));
#if TRIAL >= 2
    // Paired light and dark facets fade together in the distance.

    float offset=(frac(w.x/404)-.5)*404;
    float width=min(80,16+.84*footprint);
    float v=offset/width;
    float bevel=v*exp2(-2*v*v)*saturate(30/footprint);
    c+=float3(.058,.075,.102)*bevel*roll;
    float grain=Noise(w.xy*.007)+.42*Noise(w.xy*.016);
    c*=1+(.085+.12*key)*(grain-.71)*roll;
#endif
    c=marbleLight(c,w,footprint);
#if TRIAL >= 5
    float edge=1-smoothstep(0,156,2500-abs(w.y));
    c+=float3(.091,.109,.14)*edge*(1-depth*.55);
#endif
    c=groundLight(c,w);
    return c;
}

float pool(float2 d) {
    float2 q=d/float2(185,238);
    return exp2(-dot(q,q));
}

float3 relief(float3 c,float3 w,float2 pixel) {
#if TRIAL >= 2
    float2 p=float2(abs(w.y),w.z);
    if(w.x>285 && w.x<425 && p.x<2501 && w.z<0 && w.z>-1940) {
        float key=exp2(-abs(w.y-540)*.00125);
        float inset=smoothstep(-187,-190,w.z)*exp2(-abs(w.z+187)*.014);
        float arc=length(float2(.923*p.x,w.z+1940));
        float reveal=exp2(-abs(arc-1683)*.018)*step(w.x,330);
        c*=bridgeAO(w);
        float3 warm=float3(.217,.064,.012);
        c+=warm*(pool(p-float2(1941.000,-425.870))+pool(p-float2(2371.000,-425.870)))*smoothstep(-143,-228,w.z);
        if(w.z>-110) c*=float3(.72,.79,.92)+key*float3(.36,.44,.49);
        if(w.x>345 && w.x<382 && p.x<1814 && w.z<-200)
            c*=float3(.69,.75,.91)+key*float3(.58,.68,.80);
    }
#endif
#if TRIAL >= 3
    if(w.x<-7250 && w.x>-15100) {
        float3 n=SceneNormal(pixel);
        float k=smoothstep(.22,.85,dot(n,float3(-.18,.83,.52)));
        float high=smoothstep(300,2380,w.z);
        float3 moon=float3(.086,.162,.237)*k;
        float mist=exp2(-abs(w.z-440)*.002);
        float3 town=c*lerp(float3(.61,.57,.74),float3(.92,.97,1),k)+moon*(.31+.69*high);
        float strength=.19+.81*smoothstep(540,1480,w.z);
        c=lerp(c,lerp(town,float3(.196,.238,.427),mist*.33),strength);
    }
#endif
    return c;
}

float3 paving(float3 c,float3 w,float pixel,float3 ray) {
    float x=abs(w.x), y=abs(w.y);
    float footprint=pixel/max(.006,abs(ray.z));
    float bloom=exp(-y*.0026);
    float3 tile=float3(.382,.406,.554)+bloom*float3(.01,.06,.098);
#ifdef FULL_DECK
    float3 base=tile;
#else
    float3 base=lerp(tile,c,.12);
#endif
    float across=pixel+footprint*abs(ray.y);
    float seam=stoneJoint(y,across);
#ifdef FULL_DECK
    // Continue the front paving rhythm to the back of the bridge.
    float row=abs(frac(w.x/404)-.5)*404;
    float joint=(1-smoothstep(0,7+footprint,row))*saturate(8/footprint);
#else
    float joint=(1-smoothstep(0,7+footprint,abs(x-202)))*saturate(8/footprint);
#endif
    base=wash(base,w,footprint,row,joint,seam);
#ifndef PLAIN_PAVING
    // A broad nested lozenge cut into the same slab. Let it dissolve
    // when the floor is seen edge on, rather than flashing the fillets.
    float d=x+y*.445;
    float aa=clamp(footprint*.62,3,200);
    float outside=1-smoothstep(322-aa,322+aa,d);
    float inside=1-smoothstep(229-aa,229+aa,d);
    float heart=1-smoothstep(138-aa,138+aa,d);
    float strength=saturate(116/aa);
    float3 blue=float3(.117,.18,.313);
    base=lerp(base,blue,(outside-inside+.58*heart)*.83*strength);
#endif
    return base;
}

float3 fittings(float3 c,float3 w,float pixel,float3 ray) {
    float y=abs(w.y);
#ifdef FULL_DECK
    if(w.x>=-2410.5 && w.x<411 && y<2500.5 && w.z>=-110 && w.z<.5) {
        if(abs(w.z)<.5)
#else
    if(w.x>=-410.5 && w.x<411 && y<2500.5 && w.z>=-110 && w.z<.5) {
        if(y>=2360)
            c=lerp(c,float3(.90,.48,.082),.75);
        else if(abs(w.z)<.5)
#endif
            c=paving(c,w,pixel,ray);
        else if(w.x>398) {
            float3 face=float3(.214,.224,.339)+float3(.005,.167,.224)*exp(-y*.003);
            face*=.872+.17*saturate(w.z*.009+1);
            face+=.13*smoothstep(-13,0,w.z);
            c=face*(1-.185*stoneJoint(y,pixel));
            c=lerp(float3(.077,.078,.135),c,smoothstep(-110,-99,w.z));
        }
    }
    if(w.x>380 && w.x<410 && y<2500.5 && w.z<-110 && w.z>=-187) {
        float shine=exp(-abs(w.z+157)*.095);
        // Shade the rolled lip over a pixel on each side of the joint.
        float aa=clamp(pixel*1.35,3.8,9);
        float3 metal=float3(.555,.231,.049)*(.81+.57*shine);
        float3 shade=lerp(float3(.025,.038,.078),float3(.077,.078,.135),
                          smoothstep(-121,-110,w.z));
        metal*=.35+.65*smoothstep(-187,-178,w.z);
        c=lerp(metal,shade,smoothstep(-151-aa,-151+aa,w.z));
    }
    if(y<1814 && w.z<-200 && w.z>=-1940 && w.x>=334 && w.x<381) {
        // Only the forward face of each band gets the polished finish.
        if(abs(w.x-354)<.65) {
            float a=atan2(w.z+1940,y*.92);
            float joint=abs(frac(a*10.185916+.5)-.5)*150;
            float groove=1-smoothstep(0,5+pixel,joint);
            float edge=1-smoothstep(3,14+pixel,joint);
            float gleam=exp(-y*.0023);
            float3 blue=lerp(float3(.032,.048,.118),float3(.043,.165,.29),gleam);
            float radial=length(float2(y*.923,w.z+1940));
            float tint=.94+.09*Hash(float2(floor(a*10.185916),9));
            float rim=1-smoothstep(0,29,abs(radial-1452));
            c=blue*(.81+.22*saturate((radial-1440)/210))*tint;
            c+=float3(.012,.024,.038)*(edge-groove+.42*rim);
            c*=1-.41*groove;
        } else if(abs(w.x-371)<.65 || abs(w.x-380)<.65) {
            float glint=.5+.5*cos(y*.008);
            c=float3(.56,.269,.06)*(.81+.24*glint)+float3(.08,.15,.13)*exp(-y*.002);
        } else if(abs(w.x-335)<.65) {
            c=lerp(c,float3(.017,.029,.067),.86);
        }
    }
    // The thin returns face the sky. Avoid a chain of tiny white
    // reflections along the outer gold molding and beside the crest.
    if(w.z<-210 && w.z>-1940 && y<1814 && w.x>295.6 && w.x<380) {
        float outer=length(float2(y*(1683.0/1813),w.z+1940));
        if(abs(outer-1683)<1.5 && w.x<379.35)
            c=float3(.31,.144,.049);
    }
    if(w.x>405 && w.x<424 && y>80 && y<451 && w.z<-151 && w.z>-422 && (w.z<-187 || (w.x>409 && y>365))) {
        float beam=exp(-y*.004);
        float cut=frac((w.z+417-.324*(y-83))/44.66);
        float3 brass=float3(.485,.244,.065)+float3(.012,.43,.39)*beam;
        float shade=1-.49*(1-smoothstep(.02,.23,cut))+.24*smoothstep(.75,.99,cut);
        c=lerp(brass*shade,min(c,1.15),.11);
    }
    // A shadow pocket in the spandrel receives the existing ivy roots.
    if(abs(w.x-295)<.55 && w.z<=-187 && w.z>-395 && y>1200) {
        float d=max(abs(y-1550)-212,abs(w.z+260)-54);
        float mask=1-smoothstep(-pixel,pixel,d);
        float3 stone=lerp(float3(.037,.024,.051),float3(.144,.102,.164),smoothstep(0,6,-w.z-284));
        c=lerp(c,stone,mask*.94);
    }
    if(w.x>304 && w.x<342 && y>1260 && y<1825 && w.z<-187 && w.z>-943)
        c+=float3(.009,.036,.027)*saturate((c.g-c.r)*57);
    return c;
}

// The gate axes after the recessed group transform, in centimetres.
// Filter the joint width by the world footprint of a pixel. The courses
// share a continuous cylinder, so a moving camera never sees between blocks.
float3 masonry(float3 c, float3 w, float footprint) {
    float ax=abs(w.y);
    float dy=ax<2790 ? 2086 : 3494;
    float2 r=float2(w.x+1349,ax-dy);
    float h=dy<2500 ? 1660 : (w.y>0 ? 2550 : 2050);
    if(abs(length(r)-224)<2 && w.z>300 && w.z<h-154) {
        float rows=round((h-456)/174);
        float pitch=(h-456)/rows;
        float z=(w.z-301)/pitch;
        float u=atan2(r.y,r.x)*1.27324+.5*fmod(floor(z),2);
        float2 cell=float2(u,z);
        float2 edge=(.5-abs(frac(cell)-.5))*float2(175.93,pitch);
        float d=min(edge.x,edge.y);
        float seam=1-smoothstep(1.0,6.0+footprint,d);
        float bevel=1-smoothstep(3,14+footprint,d);
        float tint=Hash(floor(cell));
        c*=.93+.13*tint;
        c=lerp(c,c*float3(.37,.45,.57)+float3(.018,.012,.02),seam);
        c+=float3(.084,.052,.044)*(bevel-seam)*saturate(frac(z)*3);
    }
    return c;
}
#endif

float3 crossing(float3 c,float3 w,float3 ray) {
    float3 paired=float3(w.x,abs(w.y),w.z);
    c=litGlass(c,paired,float3(435,1941,-465.62),0.53);
    c=litGlass(c,paired,float3(435,2371,-465.62),0.53);
return c;
}

// The last course folds down over the lip. Work in centimetres along the cut
// so veins and slab colour continue around the corner. Keep the shadowed input.
float3 dressedStone(float3 c,float3 w,float pixel,float3 ray) {
    bool top=abs(w.z)<.5;
    [branch] if(onDeck(w) && (top || w.x>398)) {

        float2 p=float2(top ? w.x : 410-w.z,w.y);
        float span=top ? pixel/max(.006,abs(ray.z)) : pixel;
        float across=pixel+(top ? span*abs(ray.y) : 0);
        float farFade=1-smoothstep(46,156,span);
        float nearFade=1-smoothstep(12,56,span);

        // Vary the mineral mix from slab to slab. Its contribution reaches zero
        // smoothly at every cut, including where the hash changes.
        float2 cell=(p+float2(202,0))/float2(404,295);
        float2 edge=(.5-abs(frac(cell)-.5))*float2(404,295);
        float2 interior=smoothstep(0,float2(25,18)+float2(span,across)*1.6,edge);
        float slab=Hash(floor(cell)+float2(12,21))-.5;
        float mixAmount=slab*interior.x*interior.y;

        // Long milky plumes with a soft grey mineral boundary. Dissolve the
        // narrowest detail first as the floor turns edge-on.
        float2 uv=float2(p.y+.44*p.x,p.x-.44*p.y);
        float cloud=Noise(uv*float2(.0036,.0019)+3.6);
        float warp=Noise(uv*.0087+19.2)-.5;
        float lith=Noise(uv*float2(.0053,.0016)+float2(.59*cloud+.38*warp,6.7+.23*warp));
        float vein=lith-.54;
        float strand=exp2(-vein*vein*170);
        float pearl=exp2(-1300*vein*vein);
        float body=(cloud-.5)*.136+mixAmount*.154;
        float relief=.045*strand+nearFade*(.084*pearl-.074*exp2(-235*(vein+.079)*(vein+.079)));
        c*=1+farFade*(body+relief-.013);

        // A broad polish catch along the dressed front edge, interrupted at joints.
        float bevel=1-smoothstep(0,top ? 55+span : 34,abs(p.x-410));
        float polish=bevel*interior.y*(.46+.54*cloud)*farFade;
        c*=1+float3(.091,.11,.123)*polish;
    }
    return c;
}

// The sky rolls over the crown of the brass. Widen its reflection to a
// pixel and lose contrast as a strip becomes too small to resolve.
float3 brassRoll(float3 c,float t,float width,float pixel,float y,float3 ray) {
    float span=width+pixel;
    float resolve=width/span;
    float u=(t-.69-.09*ray.z)*resolve;
    float catchLight=exp2(-26*u*u);
    float turn=smoothstep(.04,.44,t)*(1-smoothstep(.44,.8,t));
    float poolY=(y-520+ray.y*128)/450;
    float sky=.52+.48*exp2(-poolY*poolY);
    float3 metal=c*float3(.88,.77,.64)*(1-.36*turn);
    metal+=float3(.42,.288,.128)*catchLight*sky;
    metal+=float3(.035,.044,.052)*(1-smoothstep(0,.35,t));
    return lerp(c,metal,resolve);
}

float3 enamel(float3 c,float3 w,float pixel,float3 ray) {
    float y=abs(w.y);
    // Keep the dark recess above the sill and its filtered seam intact.
    if(w.x>397 && w.x<404 && y<2500 && w.z>=-187 && w.z<-151) {
        float t=saturate((w.z+187)/36);
        float3 metal=brassRoll(c,t,36,pixel,w.y,ray);
        c=lerp(c,metal,smoothstep(0,9,-151-w.z));
    }
    else if(y<1814 && w.z<-200 && w.z>=-1940 && w.x>=353 && w.x<=381) {

        // Same semi-axes as overlook.vault. The profile follows the entire
        // ellipse, including the foot where the radius is 130 cm longer.
        float2 p=float2(y,w.z+1940);
        if(abs(w.x-371)<.65 || abs(w.x-380)<.65) {
            bool inner=abs(w.x-371)<.65;
            float width=inner ? 38 : 22;
            float r=inner ? 1395 : 1661;
            float h=length(p*float2(r/(r+130),1))-r;
            float k=length(p*float2((r+width)/(r+width+130),1))-(r+width);
            float t=saturate(h/(h-k));
            c=brassRoll(c,t,width,pixel,w.y,ray);
        }
        else if(abs(w.x-354)<.65) {

            float lo=length(p*float2(1433./1563.,1))-1433;
            float hi=1661-length(p*float2(1661./1791.,1));
            float t=saturate(lo/(lo+hi));
            float rim=smoothstep(0,31+pixel,min(lo,hi));
            // Broad moonlit reflection on the convex blue tiles. Leave their
            // radial joints dark and pick up the brass on the two turned edges.
            float side=(w.y-530+ray.y*195)/1160;
            float key=exp2(-side*side);
            float v=(t-.68+.16*side+.12*ray.z)*4.5;
            float glaze=exp2(-v*v);
            float joint=smoothstep(.012,.053,c.g);
            float3 body=c*lerp(float3(.49,.54,.74),float3(.88,1.04,1.13),rim);
            body+=float3(.028,.075,.105)*glaze*(.22+.78*key)*joint*rim;
            body+=float3(.033,.023,.009)*(1-rim)*joint;
            c=body;
        }
    }
    return c;
}

// Positive world Y is screen left. The two banks catch the same gust at
// different times. A little vertical shear leads the movement at the tips.
float valleyGust(float3 w) {
    float wave=.00141*(w.y-.43*w.z+.16*w.x)-.9*Time;
    return smoothstep(-.72,.88,sin(wave)+.37*sin(1.81*wave+.19*Time));
}

// Displace the satin lighting in its own coordinates. The bar is fixed.
// The lower folds lag behind the upper ones as the material fills.
float bannerDrift(float3 w,float drop) {
    float swing=1.74*Time-.0026*w.y-.0058*drop;
    float pulse=sin(swing+.34*sin(.91*Time))+.28*sin(1.82*swing+.006*drop);
    return -(3+14*valleyGust(w))*pulse*smoothstep(56,840,drop);
}

// A soft crown measured from the planted root. The sloping axis follows
// the roll of the trunk. Keep the root and the lowest boughs in shade.
float crownLift(float3 w,float3 root,float height,float lean) {
    float3 q=w-root;
    q.y-=q.z*lean;
    float h=saturate(q.z/height);
    float r=height*(.38-.29*h);
    float crown=1-smoothstep(.43,1,dot(q.xy,q.xy)/(r*r));
    return crown*smoothstep(.14,.66,h)*(1-smoothstep(1,1.08,q.z/height));
}

float3 breeze(float3 c,float3 w,float3 pigment,float2 pixel) {
    float y=abs(w.y);
    [branch] if(w.x > -2110 || w.x < -6800 || y<2250 || w.z < -820 || w.z>2700) return c;
    float lift=0;
    [branch] if(w.x>-4400) {
        if(w.y>0) {
            lift=crownLift(w,float3(-3209,4060,-527),2025,.087);
            lift=max(lift,crownLift(w,float3(-2719,5160,88),1745,.105));
            lift=max(lift,crownLift(w,float3(-3368,5580,94),1310,0));
            lift=max(lift,crownLift(w,float3(-3368,6220,172),2290,-.052));
        } else {
            lift=crownLift(w,float3(-2997,-4300,-311),1210,-.105);
            lift=max(lift,crownLift(w,float3(-3098,-4732,-163),2155,.017));
            lift=max(lift,crownLift(w,float3(-3398,-5930,299),1710,.105));
            lift=max(lift,crownLift(w,float3(-2844,-6290,156),2350,-.087));
        }
    } else {
        if(w.y>0) {
            lift=crownLift(w,float3(-5856,3040,-945),1170,-.052);
            lift=max(lift,crownLift(w,float3(-5858,4260,-623),1240,.087));
            lift=max(lift,crownLift(w,float3(-5405,4890,-526),1120,-.070));
        } else {
            lift=crownLift(w,float3(-5930,-3890,-741),1280,.070);
            lift=max(lift,crownLift(w,float3(-5447,-5010,-509),1780,-.017));
            lift=max(lift,crownLift(w,float3(-6084,-3110,-936),1180,0));
        }
    }
    [branch] if(lift<=0) return c;

    // Model a small change of branch angle under moonlight. Opposite
    // faces alternate in brightness instead of pulsing the whole tree.
    float3 n=SceneNormal(pixel);
    float gust=valleyGust(w);
    float phase=.0062*w.y-.008*w.z-2.14*Time;
    float bend=sin(phase+.73*sin(.013*w.z-.003*w.x-.86*Time));
    float exposure=saturate(.49+.48*n.z+.17*n.x);
    float needles=smoothstep(.001,.043,max(pigment.g-pigment.r,c.g-c.r));
    float flutter=lift*needles*exposure*(.25+.75*gust)*bend;
    return max(0,c+(c*.23+float3(.006,.021,.029))*flutter*(.49-.74*n.y));
}

// Both imported banners have the same orientation. Their local Y axis
// runs across the cloth toward screen left, even on the opposite pier.
float3 satin(float3 c,float3 w,float pixel,float3 ray) {
    float u=w.y-sign(w.y)*2156;
    float drop=-w.z-290;
    // Imported cloth spans X=456..487. The wall ends at 419. Keep the
    // rod, lamp brackets and glass out of the lit part of the hem.
    if(w.x<455 || w.x>489 || abs(u)>195 || drop<37 || drop>990) return c;
    float inner=1-smoothstep(129,161,abs(u));
    float mask=lerp(inner,1,smoothstep(260,300,drop))*smoothstep(37,59,drop);
    float red=(c.r-c.g)/max(.016,c.r+c.g);
    mask*=smoothstep(.10,.39,red);
    float diamond=abs(u)+abs(drop-264);
    mask*=smoothstep(125,155,diamond);

    // Gathers fall from the bar, opening into a broad fold in the tail.
    float v=drop*.001;
    float x=u+21*sin(v*5.4)+9*sin(v*9.3+u*.013);
    x+=bannerDrift(w,drop);
    float p=(x-19)*(.051-.013*v)+.45*sin(.019*x+v*4);
    float facing=sin(p);
    float crest=saturate(.5+.5*cos(p-.63));
    float sheen=crest*crest;
    sheen*=sheen;
    float grazing=saturate(9*abs(ray.x)/max(.1,pixel));
    float shade=.86+.23*facing+.07*cos(.022*x+3*v);
    float3 glint=lerp(float3(.29,.112,.053),float3(.136,.071,.165),
                      smoothstep(122,510,drop));
    float3 cloth=c*shade+glint*sheen*min(.87,c.r*1.35);
    return lerp(c,cloth,mask*grazing);
}

// The glass and chased metal share the original five diamond castings.
float3 regalia(float3 c,float3 w,float pixel,float3 ray) {
    float y=abs(w.y);
    float h=w.z+361;
    [branch] if(w.x>=436 && w.x<507 && y<186 && abs(h)<285) {
        float2 p=float2(w.y/185,h/284);
        float d=abs(p.x)+abs(p.y);
        float aa=clamp(pixel/160,.015,.11);
        float bevel=smoothstep(.86-aa,.98+aa,d);
        float u=p.x-.06*ray.y;
        float v=p.y+.045*ray.z;
        float plane=smoothstep(-aa,aa,u)*.52+smoothstep(-aa,aa,v)*.48;
        float stripe=exp2(-62*(u+v*.63-.32)*(u+v*.63-.32));
        float facet=smoothstep(-aa,aa,abs(u)-abs(v)*.72);
        float3 metal=lerp(float3(.107,.048,.021),float3(1,.63,.18),.28+.67*plane);
        metal+=float3(.37,.45,.43)*stripe;
        float3 cold=lerp(float3(.008,.045,.089),float3(.049,.39,.61),plane);
        float3 rim=cold*(.46+.8*bevel)+float3(.045,.15,.19)*stripe;
        if(w.x>448 && w.x<466) rim=metal*(.38+.58*facet)+float3(.012,.14,.18);
        if(w.x>=466 && w.x<484) {
            rim=cold*(.36+.9*abs(p.y)+.65*facet);
            rim+=float3(.018,.28,.41)*exp2(-abs(d-.54)*22);
        }
        if(w.x>=484 && w.x<500) rim=float3(.74,2.22,2.61)*(.6+.65*plane);
        if(w.x>=500) {
            float3 glass=lerp(float3(.003,.128,.39),float3(.12,1.48,2.1),plane);
            rim=glass*(.68+.46*facet)+float3(.32,.54,.56)*stripe;
            rim+=float3(.14,.80,1.05)*exp2(-d*4);
        }
        float cut=1-smoothstep(.0,.08+aa,abs(d-.74));
        rim+=float3(.035,.22,.31)*cut*(.41+.59*stripe);
        return lerp(min(c,1.79),rim,.75);
    }
    [branch] if(w.x>=405.5 && w.x<418 && y>80 && y<448 && w.z<-151 && w.z>-475) {
        // The rolled sill also reaches X=407. Only the feather tips rise into it.
        if(w.z>=-187 && (w.x<=409 || y<365)) return c;
        float a=(y-80)/368;
        float f=exp2(-46*(a-.57)*(a-.57));
        float wave=(h+110-.36*(y-83))/43.4;
        float height=.5-.5*cos(wave*6.283);
        float3 bronze=lerp(float3(.13,.044,.014),float3(.84,.427,.094),height);
        bronze+=float3(.24,.27,.25)*f+float3(.03,.47,.59)*exp2(-5*a);
        return lerp(c,bronze,.77);
    }
    // Quiet mineral variation behind the arch. Restrict it to masonry planes.
    [branch] if((abs(w.x-295)<.55 || abs(w.x-310)<.55) && y<2500 && w.z<-187 && w.z>-1940) {
        float2 p=w.yz;
        float veins=Noise(p*.006)+.47*Noise(p*.016);
        float tone=Noise(p*.0023);
        float variation=(veins-.735)*.31+(tone-.5)*.24;
        c*=1+variation;
        c+=float3(.006,.006,.014)*smoothstep(.85,1.29,veins);
    }
    [branch] if(y>1813 && y<2500 && w.x>331 && w.x<435 && w.z<-194 && w.z>-1940) {
        float2 p=w.yz;
        float g=Noise(p*.004)+.38*Noise(p*.012)-.69;
        float u=abs(y-2156);
        float catchEdge=smoothstep(196,235,u)*(1-smoothstep(235,260,u));
        float spill=exp2(-abs(w.z+451)*.004);
        float iron=smoothstep(-1685,-1699,w.z)*(1-smoothstep(-1733,-1758,w.z));
        float3 rock=c*(.88+.34*g+.23*catchEdge);
        rock+=float3(.008,.015,.029)*catchEdge;
        rock+=float3(.036,.015,.003)*spill*smoothstep(128,217,u);
        c=lerp(rock,c*float3(.48,.58,.77),iron);
    }
    return c;
}

// Approximate the imported conifers with tapering crowns. Distances are
// measured from each trunk in the Alpine terrace layout.
float firMask(float3 w,float3 root,float height) {
    float z=(w.z-root.z)/height;
    float radius=height*(.34-.28*saturate(z));
    float d=length(w.xy-root.xy);
    float needles=(1-smoothstep(radius*.78,radius,d))*smoothstep(.015,.07,z)*(1-smoothstep(1,1.12,z));
    float foot=(1-smoothstep(0,.35*height,d))*(1-smoothstep(25,112,abs(w.z-root.z)));
    return needles-foot;
}

float3 finishCastle(float3 c,float3 w,float3 n,float3 pigment) {
    float pine=0,foot=0;
    if(w.x>-10550 && w.x<-8610 && w.z>230 && w.z<1920) {
        { float tree=firMask(w,float3(-10036,4392,443),1322); pine=max(pine,tree); foot=max(foot,-tree); }
        { float tree=firMask(w,float3(-9821,4006,443),524); pine=max(pine,tree); foot=max(foot,-tree); }
    }
    c*=1-.56*foot;
    // Subpixel bevels can turn a specular flash into a single bright pixel.
    // Roll the peaks back towards the diffuse colour of the distant wall.
    float3 shoulder=float3(.093,.124,.22);
    float3 excess=max(0,c-shoulder);
    c=min(c,shoulder)+excess/(1+excess*8);
    float moon=saturate(dot(n,float3(.26,.65,.71)));
    float2 p=float2(w.y+.37*w.x,w.z);
    float pixel=(CameraOrigin.x-w.x)*.471*Screen.w;
    float wash=Noise(p*.004);
    float fleck=Noise(p*.014);
    float value=dot(max(0,pigment),float3(.24,.62,.14));
    float bounce=value/(.36+value);
    float3 tint=saturate(pigment/(.08+value)*.60);
    float beds=0;
    float leaf=max(pine,beds);
    float3 fir=c*float3(.34,.62,.64)+float3(.006,.009,.021);
    float rim=moon*moon*(.39+.74*fleck);
    fir*=.42+.51*wash+.49*bounce;
    fir+=float3(.026,.098,.091)*rim+float3(.011,.072,.062)*bounce;
    fir+=float3(.014,.019,.032)*smoothstep(1020,310,w.z);
    fir+=float3(.019,.087,.063)*beds*(.26+.73*moon)*wash;
    fir*=1-beds*(.11+.36*smoothstep(535,310,w.z));
    fir+=float3(.32,.08,.105)*beds*smoothstep(.04,.31,tint.r-tint.g);

    // Block faces vary in tone. Blur thin joints as the camera recedes.
    float2 blocks=(p+float2(0,12))/float2(151,82);
    blocks.x+=frac(floor(blocks.y)*.5);
    float2 b=frac(blocks);
    float joint=min(min(b.x,1-b.x)*151,min(b.y,1-b.y)*82);
    float cell=Noise(floor(blocks)*3.91);
    float fade=1-smoothstep(16,31,pixel);
    float relief=smoothstep(0,pixel+5,joint);
    float3 wall=c*(.74+.28*wash+.17*fleck+.165*(cell-.5)+.22*(bounce-.42));
    wall*=1-.126*(1-relief)*fade;
    wall+=float3(.012,.018,.024)*moon*fade*smoothstep(45,76,b.y*82);
    wall+=float3(.041,.017,.007)*wash*cell;
    wall+=float3(.011,.018,.033)*moon*moon;

    // Scalloped slate courses. The visible lip follows the course above.
    float roof=smoothstep(.17,.37,n.z)*(1-smoothstep(.83,.97,n.z))*smoothstep(510,850,w.z);
    // The opening and its narrow mouldings belong to the same stone face.
    // Avoid swapping between slate and stone on alternating bevel samples.
    float hall=smoothstep(-10600,-10420,w.x)*smoothstep(-9940,-10120,w.x)
        *smoothstep(545,419,abs(w.y+1865))*smoothstep(1950,1790,w.z);
    roof*=1-hall;
    float2 tile=p/float2(101,65);
    float dx=abs(frac(tile.x+.5*floor(tile.y))-.5);
    float edge=frac(tile.y)*65-36*dx*dx;
    float glint=1-smoothstep(1,pixel+7,abs(edge-9));
    float shingle=Noise(floor(float2(tile.x+.5*floor(tile.y),tile.y))*2.45);
    float3 slate=c*float3(.54,.75,1.03)*(.74+.32*shingle+.27*wash);
    slate+=float3(.019,.062,.105)*moon*(.32+.87*wash);
    slate*=1-.26*fade*(1-smoothstep(-3,6+pixel,edge));
    slate+=float3(.056,.097,.124)*glint*moon*fade;
    wall=lerp(wall,slate,roof);

    // The hall's amber glass spills onto the recess, below the ridge.
    float2 halo=(w.yz-float2(-1865,1075))/float2(321,236);
    float arch=abs(w.y+1865)*1.354+w.z;
    if(abs(w.x+10399)<113 && abs(w.y+1865)<406)
        wall*=1-.43*exp2(-abs(arch-1740)*.014);
    wall+=float3(.124,.044,.009)*exp2(-2.2*dot(halo,halo))*smoothstep(-11090,-10390,w.x);
    if(abs(w.x+10292)<24 && abs(w.y+1865)<465 && abs(arch-1778)<31)
        wall=float3(.174,.121,.078)*(.54+.28*wash+.33*moon);
    float crown=smoothstep(570,475,abs(w.y+2010))*smoothstep(-13500,-13100,w.x)*smoothstep(-11830,-12000,w.x);
    float brass=exp2(-abs(w.z-3348)*.039)+.67*exp2(-abs(w.z-3732)*.031);
    wall+=float3(.195,.099,.034)*crown*brass*(.48+.52*moon);
    // The lancet hood casts a narrow shadow on its inset glass.
    float jamb=abs(w.y+1865);
    float surround=jamb*1.65+w.z;
    if(w.x>-10335 && w.x<-10286 && jamb<290 && w.z>535 && w.z<1640) {
        float upright=smoothstep(223,237,jamb)*smoothstep(1110,1070,w.z);
        float hood=smoothstep(1442,1468,surround)*smoothstep(1556,1530,surround);
        wall+=float3(.032,.042,.058)*max(hood,upright)*(.5+.5*moon);
        if(w.x>-10302 && abs(w.z-1532)+jamb*1.42<102)
            wall+=float3(.124,.077,.034);
    }
    // Deepen the town's eaves so the lower roofs separate in silhouette.
    if(w.y<-3700 || w.y>3900) {
        float eave=exp2(-abs(w.z-584)*.026)+exp2(-abs(w.z-711)*.024);
        if(w.y>3900) eave=exp2(-abs(w.z-849)*.024)+exp2(-abs(w.z-547)*.024);
        wall*=1-.32*eave*(1-roof);
        wall+=float3(.016,.023,.04)*roof;
    }
    float3 plaster=float3(.072,.086,.173)+float3(.115,.046,.017)*exp2(-2.2*dot(halo,halo));
    wall=lerp(wall,plaster,hall*.22);
    float amount=lerp(.18,1,smoothstep(152,591,w.z))*lerp(.74,1,smoothstep(5100,3170,abs(w.y+650)));
    return lerp(lerp(c,wall,amount),fir,leaf);
}

float3 precinct(float3 c,float3 w,float2 px,float3 pigment) {
    [branch] if(w.x>=-7250 || w.x<=-15100) return c;
    float3 n=SceneNormal(px);
    float lit=saturate(dot(n,float3(.12,.77,.62)));
    float light=smoothstep(.012,.14,c.r-c.g);
    float mist=smoothstep(740,-380,w.z);
    float depth=smoothstep(9300,13800,-w.x);
    float3 stone=c*float3(.84,.84,1.02);
    stone+=float3(.012,.023,.052)*depth;
    stone+=float3(.044,.075,.119)*lit*lit*(1-.79*mist);
    float deck=smoothstep(-1680,-220,w.z);
    float3 fog=lerp(float3(.061,.094,.185),float3(.088,.098,.212),deck);
    stone=lerp(stone,fog,mist*(.31+.26*depth));
    // Warm bounce on the recess below the apex, fading out over the piers.
    float2 q=(w.yz-float2(-1865,1075))/float2(306,248);
    float halo=exp2(-2.2*dot(q,q))*smoothstep(-10850,-10410,w.x);
    stone+=float3(.065,.024,.009)*halo;
    // Cool graduated terraces with warm stone beneath the roof lines.
    float lower=smoothstep(1800,410,w.z);
    float town=smoothstep(3300,4300,abs(w.y));
    float high=smoothstep(1320,3190,w.z);
    float blue=smoothstep(.2,.8,n.z);
    stone+=float3(.011,.026,.057)*blue;
    stone*=1-.21*high;
    stone+=float3(.034,.013,.008)*town*lower*deck;
    float shaft=smoothstep(-600,140,w.z)*(1-smoothstep(140,1260,w.z));
    float drift=Noise(w.yz*float2(.00062,.0017));
    stone+=float3(.04,.053,.089)*shaft*(.30+.7*drift);
    // Lancets are cut into the tower shafts just below the galleries.
    float tower=1-smoothstep(334,489,abs(w.y+2010));
    if(w.x<-12140 && w.x>-12530 && tower>0 && w.z>1940 && w.z<2830) {
        float2 p=float2(w.y+2010,w.z-2552);
        float u=abs(p.x-round(p.x/208.74)*208.74);
        float h=abs(p.y+3)+u*.8;
        float band=(1-smoothstep(206,297,h))*(1-smoothstep(44,79,u));
        stone*=1-.33*band*tower;
        stone+=float3(.023,.037,.056)*smoothstep(25,65,u)*(1-smoothstep(70,98,u))*band;
    }
    // The lead roof turns from indigo to cool silver at the eaves.
    float top=smoothstep(1930,2480,w.z);
    float edge=smoothstep(.15,.69,n.z);
    float west=smoothstep(-.43,.88,n.y);
    float3 lead=stone*float3(.78,.93,1.04)+float3(.016,.047,.07)*west;
    stone=lerp(stone,lead,edge*top);
    if(w.x<-11830 && w.x>-13410 && abs(w.y+2010)<647 && w.z>2940) {
        float brass=exp2(-abs(w.z-3348)*.031)+.74*exp2(-abs(w.z-3732)*.028);
        stone+=float3(.18,.085,.025)*brass*(.35+.65*west);
    }
    // Break the flat faces into cool and warmer planes below the eaves.
    float dusk=smoothstep(275,627,w.z)*(1-smoothstep(1020,1850,w.z));
    stone+=float3(.028,.014,.013)*dusk*(1-edge)*(.2+.8*west);
    stone=finishCastle(stone,w,n,pigment);
    return lerp(stone,c*float3(1.11,1.04,.98),light);
}
// The high camera sees over the near cliffs into the valley floor.
// Project a continuous layer in front of the distant bridge and below its arches.
float3 lowMist(float3 c,float3 w,float3 ray) {
    if(w.x > -4360) return c;
    float2 p=planeAt(ray,-7250);
    float depth=smoothstep(4360,5600,-w.x);
    float amount=smoothstep(-230,-1030,p.y)*smoothstep(530,1650,CameraOrigin.z);
    float bank=smoothstep(750,1590,abs(p.x));
    float glow=exp2(-abs(p.x+460)*.00062);
    float3 haze=lerp(float3(.068,.102,.214),float3(.149,.238,.354),glow);
    haze*=1-.15*bank;
    return lerp(c,haze,depth*amount*.91);
}

// Cool reflected light in the gorge and softer distance at the base of the pines.
float3 valley(float3 c,float3 w,float3 ray,float2 pixel) {
    if(w.x>=-1820 || onDeck(w)) return c;
    // The distant piers disappear into cloud well before the ravine floor.
    if(w.x<=-7230) {
        float2 p=planeAt(ray,-8020);
        float drift=Noise(p*float2(.00067,.0021));
        float haze=smoothstep(-480,-2130,p.y+215*drift);
        float glow=exp2(-abs(p.x+460)*.00056);
        float3 air=lerp(float3(.069,.103,.213),float3(.136,.214,.346),glow);
        return lerp(c,air,haze*.94);
    }
    float3 n=SceneNormal(pixel);
    float y=abs(w.y);
    float facing=saturate(dot(n,float3(.19,.62,.76)));
    float dist=smoothstep(2780,6110,-w.x);
    float basin=smoothstep(-440,-2410,w.z);
    float2 q=float2(w.y+w.x*.41,w.z+.16*y);
    float eddy=Noise(q*float2(.0013,.003));
    float low=exp2(-abs(w.z+1640+418*eddy)*.0018);
    float3 air=lerp(float3(.061,.108,.223),float3(.155,.245,.37),low);
    float inner=1-smoothstep(1630,2680,y);
    float3 shale=lerp(float3(.021,.031,.081),float3(.087,.156,.23),facing);
    float green=smoothstep(.004,.07,c.g-c.r);
    float3 canopy=c*float3(.64,.99,.96)+float3(.004,.022,.032)*facing;
    float3 bed=lerp(shale,c,.28);
    bed=lerp(bed,canopy,green*.63);
    float3 stone=lerp(c,bed,inner*smoothstep(-470,-950,w.z));
    float moss=smoothstep(.58,.94,n.z)*smoothstep(-1330,-730,w.z);
    stone+=float3(.003,.038,.023)*moss;
    float soft=saturate(.39*dist+.25*basin+.25*low);
    float3 fog=lerp(stone,air,soft);
    float cover=smoothstep(-170,-1200,w.z)+dist*.62;
    c=lerp(c,fog,saturate(cover)*(.36+.61*dist));
    float woods=smoothstep(2510,3450,y)*smoothstep(-1170,-380,w.z);
    float rim=pow(saturate(.6*n.z+.68*n.y+.16*n.x),3);
    float leaf=smoothstep(.003,.051,c.g-c.r);
    c+=float3(.009,.051,.035)*woods*leaf*(rim+.26);
    // Soft shade and mottled turf beneath the firs on the middle slope.
    if(w.x<-4810 && w.x>-7050 && y>2300 && w.z<-168) {
        float rise=smoothstep(-1430,-980,w.z)*smoothstep(-170,-420,w.z);
        float grove=rise*smoothstep(2300,2770,y)*smoothstep(6940,5960,-w.x);
        float tufts=Noise(w.xy*.007)+.45*Noise(w.yz*.018);
        float top=smoothstep(.35,.91,n.z);
        c*=1-grove*(.19+.23*top+.13*(1-tufts));
        c+=float3(.016,.052,.044)*grove*top*tufts;
    }
    return c;
}

void hillFir(float3 w,float3 base,float height,inout float root,inout float foliage) {
    float z=(w.z-base.z)/height;
    float d=length(w.xy-base.xy)/height;
    float width=.37-.29*saturate(z);
    foliage=max(foliage,(1-smoothstep(.72*width,width,d))*smoothstep(.012,.10,z)*smoothstep(1.07,.91,z));
    root=max(root,smoothstep(.34,.0,d)*smoothstep(.16,.02,abs(z)));
}

// The alluvial fan recedes into the valley below the last span.
float3 hillLight(float3 c,float3 w,float2 px,float3 pigment) {
    if(w.x<-10000 || w.x>-7250 || w.y<-5481 || w.y>-619) return c;
    float3 n=SceneNormal(px);
    float3 light=float3(.28,.65,.71);
    float key=saturate(dot(n,light));
    float2 q=float2(w.y+w.x*.48,w.z+w.y*.37);
    float grain=Noise(q*.009);
    float fold=Noise(q*float2(.0021,.0046));
    float root=0, foliage=0;
        hillFir(w,float3(-8630,-3430,551.1),658,root,foliage);
    hillFir(w,float3(-8470,-3110,466.37),373,root,foliage);
    hillFir(w,float3(-9020,-3960,237.83),394,root,foliage);
    hillFir(w,float3(-8510,-1450,144.59),495,root,foliage);
    hillFir(w,float3(-8710,-1030,72.47),741,root,foliage);
    hillFir(w,float3(-7730,-2940,-256.9),537,root,foliage);
    hillFir(w,float3(-7790,-1440,-349.36),385,root,foliage);
    float soil=smoothstep(.35,.91,n.z);
    float lobes=smoothstep(-2600,-3090,w.y)*smoothstep(-4250,-3700,w.y);
    float upper=231+442*lobes;
    float airy=smoothstep(-125,-1670,w.z);
    float ridge=1-smoothstep(upper,upper+120,w.z);
    float road=smoothstep(-9070,-9230,w.x)*smoothstep(-2230,-2050,w.y)*smoothstep(185,283,w.z);
    ridge*=1-road;
    float3 rock=lerp(float3(.038,.054,.118),float3(.069,.102,.168),key);
    float seam=abs(frac(q.y*.0038+.33*fold+.16*grain)-.5);
    rock*=.72+.24*fold+.23*grain-.14*(1-smoothstep(.013,.079,seam));
    float moss=soil*smoothstep(-890,260,w.z)*(.25+.75*fold);
    rock+=float3(.007,.058,.039)*moss;
    float fracture=abs(frac(q.y*.0017+fold*.36+.09*grain)-.5);
    rock*=.87+.28*fold+.12*grain-.14*(1-smoothstep(0,.035,fracture));
    // Scatter reflected light across the recessed, downward facing lip.
    float split=Noise(float2(w.y*.0035,w.z*.004+.002*w.x));
    float underside=smoothstep(.22,-.48,n.z);
    rock+=float3(.017,.029,.048)*underside*(.15+.85*split);
    float mineral=abs(frac(q.y*.005+grain*.16+fold*.35)-.5);
    rock+=float3(.013,.019,.027)*(1-smoothstep(.01,.14,mineral))*split;
    float3 land=lerp(c,rock,.88*ridge);
    land+=float3(.004,.045,.032)*smoothstep(.04,.19,pigment.g-pigment.r)*ridge;
    land*=1-.39*root;
    land+=float3(.018,.012,.014)*fold*ridge;
    float2 at=(w.yz-float2(-1865,405))/float2(311,185);
    land+=float3(.068,.034,.013)*exp2(-dot(at,at))*smoothstep(-8750,-9640,w.x);
    float diffuse=dot(max(0,pigment),float3(.28,.62,.10));
    float3 fir=c*float3(.39,.69,.79)+float3(.007,.015,.029);
    fir*=.66+.48*grain+.36*diffuse/(.24+diffuse);
    fir+=float3(.018,.084,.067)*key*key*(.45+.73*fold);
    land=lerp(land,fir,foliage);
    float stepFace=smoothstep(-8990,-9170,w.x)*smoothstep(-10500,-10250,w.x)
        *smoothstep(333,190,abs(w.y+1865))*smoothstep(275,377,w.z)*smoothstep(595,520,w.z);
    land+=float3(.037,.045,.055)*stepFace*soil;
    float cloud=exp2(-abs(w.z+803+226*fold)*.003);
    float3 air=lerp(float3(.064,.102,.213),float3(.121,.173,.28),cloud);
    return lerp(land,air,saturate(.11+.55*airy+.15*cloud)*ridge);
}

float3 lodgeLight(float3 c,float3 w,float2 px) {
    if(w.y<4360 || w.y>6450 || w.z<300 || w.x<-11100 || w.x>-8700) return c;
    float u=abs(w.y-4810);
    // Recessed oak with a slate surround under the existing lodge lintel.
    if(abs(w.x+9658)<4 && u<91 && w.z>505 && w.z<=762) {
        float z=w.z-527;
        float jamb=max(u-69,z-210);
        float edge=smoothstep(-3,6,jamb);
        float joint=1-smoothstep(0,7,u);
        float panel=smoothstep(0,7,min(19-abs(u-33),50-abs(z-78)));
        float3 oak=lerp(float3(.049,.044,.088),float3(.023,.021,.055),max(panel*.56,joint));
        float3 trim=float3(.091,.091,.156)*(.74+.26*smoothstep(-90,90,w.y-4810));
        c=lerp(oak,trim,edge);
        c+=float3(.126,.055,.012)*(1-smoothstep(11,19,u+abs(z-163)));
        c*=.53+.47*smoothstep(0,38,235-z);
    }
    float2 stepLight=float2(w.y-4810,w.z-524);
    c+=float3(.11,.053,.019)*exp2(-dot(stepLight,stepLight)*.000021)*smoothstep(-9820,-9510,w.x);
    float h=w.z+.932*u;
    float3 n=SceneNormal(px);
    float facing=saturate(n.y*.58+n.z*.8);
    c*=.93+.18*facing;
    float2 d=float2(w.y-4810,w.z-991);
    c+=float3(.115,.046,.008)*exp2(-dot(d,d)*.000036);
    if(abs(w.x+9481)<7 && u<68 && w.z>895 && w.z<1101-1.03*u)
        {
        float lead=max(1-smoothstep(2,15,u),1-smoothstep(3,14,abs(w.z-1014)));
        c+=float3(.63,.235,.05)*(1-.68*lead);
    }
    if(abs(w.x+9434)<8 && h>1190 && h<1297 && u<225)
        c+=float3(.095,.058,.018);
    return c;
}

float loft(float3 w,float3 centre) {
    // A pointed reveal with a centre mullion. Filter the lead in screen
    // pixels and fade its contrast as the two panes approach one pixel.
    float3 d=abs(w-centre);
    float pixel=max(1,2*abs(w.x-CameraOrigin.x)*Screen.z/abs(WorldToClip[1][0]));
    float z=w.z-centre.z;
    float edge=max(max(d.y-38,-z-49),z+.83*d.y-38);
    float glass=1-smoothstep(-7,6,edge);
    float aa=clamp(pixel*.58,4,16);
    float lead=1-smoothstep(0,7+aa,d.y);
    float bar=1-smoothstep(0,5+aa,abs(z+5));
    float light=1-(.77-.46*smoothstep(12,28,pixel))*max(lead,.79*bar);
    return (1-smoothstep(4,9,d.x))*glass*light*(1-.18*smoothstep(-31,32,z));
}

float3 townLight(float3 c,float3 w,float2 px) {
    if(w.y>-3700 || w.y<-6800 || w.z<-130 || w.z>1710 || w.x<-11900 || w.x>-9100) return c;
    float3 n=SceneNormal(px);
    float west=saturate(n.y*.63+n.z*.74);
    float sky=smoothstep(.24,.54,n.z);
    float wash=Noise(w.yz*.0047);
    c*=.84+.24*west+.11*wash;
    c+=float3(.038,.013,.008)*wash*(1-sky);
    float glow=loft(w,float3(-10882,-4140,1331))+
               loft(w,float3(-10121,-4680,678))+
               loft(w,float3(-10891,-5480,755));
    c+=float3(.41,.146,.039)*glow;
    float2 shop=(w.yz-float2(-4615,384))/float2(226,136);
    c+=float3(.123,.047,.012)*exp2(-dot(shop,shop))*smoothstep(-10300,-10160,w.x);
    if(abs(w.x+9995)<3 && abs(w.y+4615)<214 && w.z>470 && w.z<522)
        c+=float3(.145,.055,.018);
    return c;
}


// The return on each recessed panel catches light on its lower lip.
// Filter short cuts in world units so they close up as the camera retreats.
float chisel(float d,float width,float aa) {
    return saturate(.5+(width-abs(d))/aa)*saturate(2*width/aa);
}

float3 spandrel(float3 c,float3 w,float pixel,float3 ray) {
    float y=abs(w.y), z=-w.z;
    [branch] if(w.x< -2410 || w.x>411 || z<0 || z>1940 || y>2500) return c;
    float aa=max(1,pixel*1.25);
    float2 p=float2(y,1940-z);
    float3 bronze=float3(.54,.235,.058);
    float3 ice=float3(.17,.28,.43);
    float key=exp2(-abs(w.y-515)*.0011);
    // Return the arch joints into the shaded underside of the vault.
    [branch] if(w.x<335 && z>=599 && y<1471) {
        float inner=length(p*float2(1340./1470.,1))-1340;
        if(abs(inner)<1.5) {
            float pitch=abs(frac(atan2(p.y,p.x*.912)*10.185916+.5)-.5)*132;
            float depth=335-w.x;
            float width=aa/max(.065,abs(ray.z*p.y+ray.y*w.y*.83)/1340);
            float roll=exp2(-depth*.0017);
            float rib=abs(frac((depth-94)/444+.5)-.5)*444;
            c*=1-.115*chisel(pitch,7,aa)-.16*chisel(rib,24,width);
            c+=ice*roll*(.18*chisel(rib-27,10,width)+.07*chisel(pitch-8,4,aa));
            c+=float3(.025,.081,.106)*roll*smoothstep(0,110,depth);
        }
    }
    if(abs(w.x-410)<.55 && z<110) {
        float seam=abs(frac(w.y/295+.5)-.5)*295;
        c*=1-.19*smoothstep(60,106,z)-.13*chisel(seam,4,aa);
        c+=ice*(.18+.28*key)*chisel(z-15,4,aa);
        c+=float3(.091,.039,.008)*exp2(-abs(y-2156)*.004)*smoothstep(28,110,z);
    }
    if(abs(w.x-389)<.55 && z>110 && z<151) {
        c*=.64+.4*smoothstep(116,149,z);
        c+=bronze*.26*chisel(z-147,4,aa);
    }
    [branch] if(abs(w.x-354)<.55 && y<1792 && z>278) {
        // Each tapered blue block has a stepped field. Keep the wide
        // arrises around its joints and the original polished brass bands.
        float lo=length(p*float2(1433./1563.,1))-1433;
        float hi=1661-length(p*float2(1661./1791.,1));
        float a=atan2(p.y,p.x*.92)*10.185916;
        float u=(frac(a)-.5)*153;
        float v=.5*(lo-hi);
        float edge=min(75-abs(u),113-abs(v));
        float relief=min(60-abs(u),86-abs(v));
        relief=min(relief,(111-abs(u)-abs(v))*.707);
        float carved=.12+.88*step(.5,frac(a*.5));
        float catchLight=saturate(.51+.45*v/90+.23*u/60);
        c*=.78+.22*smoothstep(0,14+aa,edge);
        c*=1-carved*(.21*chisel(relief,7,aa)+.14*smoothstep(0,25,relief));
        c+=ice*carved*(.07+.24*catchLight+.09*key)*chisel(relief-8,5,aa);
        c+=ice*.09*chisel(edge-6,3,aa);
        float ornament=1-step(.5,abs(frac((a-1.5)/4+.5)-.5)*4);
        float d=abs(u)+.63*abs(v);
        float gem=saturate(.5+(32-d)/aa);
        float bevel=smoothstep(-aa,aa,u+.39*v);
        float3 metal=bronze*(.46+.76*bevel)+ice*.22;
        c=lerp(c,metal,ornament*gem);
        c=lerp(c,float3(.026,.11,.21)+ice*.38*bevel,ornament*saturate(.5+(22-d)/aa));
    }
    [branch] if(abs(w.x-381)<.55 && abs(y-2156)<236 && z>505 && z<1690) {
        float u=abs(y-2156);
        float cut=min(190-u,1610-z-u*.62);
        float shade=smoothstep(691,1240,z);
        c*=1-shade*(.26*smoothstep(-aa,aa,cut)+.28*chisel(cut,8,aa));
        c+=shade*ice*(.15*chisel(cut+9,6,aa)+.19*exp2(-abs(z-1690)*.014));
    }
    [branch] if(abs(w.x-295)<.55 && z>=187) {
        float r=length(p*float2(1683./1813.,1))-1683;
        float inset=min(min(r-76,z-264),1720-y);
        inset=min(inset,(1344+z-y)*.707);
        float k=smoothstep(-aa,aa,inset);
        float footing=smoothstep(0,55,r)*smoothstep(187,257,z);
        c*=.54+.46*footing;
        c*=1-.23*k-.31*chisel(inset,9,aa);
        c+=float3(.079,.067,.11)*chisel(inset+11,6,aa)*footing;
        c+=bronze*.21*chisel(inset-18,4,aa)*footing;
        c+=ice*.095*exp2(-abs(inset-34)*.013)*k;
        c+=bronze*.11*chisel(r-34,6,aa)*smoothstep(187,265,z);
    }
    return c;
}

// The five nested diamonds and three overlapping feathers follow the
// keystone in make.py. All cuts use centimetres on the front of the stone.
float3 diadem(float3 c,float3 w,float pixel,float3 ray) {
    float u=abs(w.y);
    float h=w.z+361;
    if(w.x<405.5 || w.x>508 || u>448 || abs(h)>286) return c;
    float aa=max(1,pixel*.78);
    float left=smoothstep(-aa,aa,w.y);
    float up=smoothstep(-aa,aa,h);

    if(w.x>=436 && u/185+abs(h)/284<1.008) {
        float2 p=float2(w.y/64,h/119);
        float2 a=abs(p);
        float d=a.x+a.y;
        float sweep=w.y+.39*h+22*ray.y;
        float silver=exp2(-.00076*(sweep-61)*(sweep-61));
        float lip=.35*left+.65*up;
        float3 metal=lerp(float3(.21,.072,.018),float3(1.34,.74,.19),lip);
        metal+=float3(.88,.81,.56)*silver;
        float3 face=float3(.009,.027,.077)+float3(.033,.13,.23)*lip;

        if(w.x>=452.5 && u/157+abs(h)/251<1.01) {
            float edge=133*(1-u/157-abs(h)/251);
            float roll=smoothstep(0,10,edge);
            face=metal*(.38+.58*roll)+float3(.11,.23,.33)*(1-roll);
        }
        if(w.x>=468.5 && u/132+abs(h)/215<1.01) {
            // Dark enamel well with a bevel catching moonlight from above.
            float edge=112*(1-u/132-abs(h)/215);
            float shine=exp2(-.019*(edge-10)*(edge-10));
            face=float3(.004,.027,.082)+float3(.005,.11,.21)*(1-lip+silver);
            face+=float3(.11,.32,.49)*shine*(.16+.84*lip);
        }
        if(w.x>=484.5 && u/87+abs(h)/150<1.01) {
            float ridge=exp2(-.018*(d*56-66)*(d*56-66));
            face=float3(.021,.31,.52)+float3(.25,1.08,1.33)*ridge*(1.1-.73*lip+.33*silver);
        }
        if(w.x>=500.5 && d<1.02) {
            // A kite cut. The broad triangular faces meet at a central
            // table, with a second, opposing reflection in the lower half.
            float seam=aa/62;
            float side=smoothstep(-seam,seam,a.x-.68*a.y);
            float table=1-smoothstep(.43-seam,.43+seam,d);
            float light=lerp(.19+.71*up,.54+.39*left-.31*up,side);
            float3 glass=lerp(float3(.001,.043,.31),float3(.021,1.12,1.76),light);
            glass=lerp(glass,float3(.17,1.31,1.76)*(.55+.55*up),table);
            float caustic=exp2(-abs(d-.46)*12);
            float glint=sweep-28;
            float flash=exp2(-.0038*glint*glint-.00045*(h-33)*(h-33));
            face=glass+float3(.19,.62,.75)*caustic+float3(1.68,1.76,1.84)*flash;
        }
        return lerp(c,face,.91);
    }

    h+=54;
    if(w.x<418 && u>80 && h>=-57 && h<198) {
        // Measure the bevel against the actual rising edge of each vane.
        // On the stacked front faces the outermost vane is the highest.
        float row=clamp(floor((w.x-410.9)/3),0,2);
        float x=u-83-35*row;
        float z=h+56-56*row;
        float bottom=max(.361*x,87+1.04*(x-241));
        float top=min(43+.426*x,83+.2843*(x-94));
        if(x<0 || x>292 || z<bottom-1 || z>top+1) return c;
        float v=saturate((z-bottom)/max(1,top-bottom));
        float bank=smoothstep(.39,.66,v);
        float roll=exp2(-.018*(top-z-5)*(top-z-5));
        float band=x-.22*z+37*ray.y*sign(w.y)-182+row*13;
        float glint=exp2(-.00047*band*band);
        float3 gold=lerp(float3(.34,.115,.029),float3(.87,.41,.094),bank);
        gold+=float3(.64,.51,.29)*glint+float3(.68,.57,.34)*roll;
        gold*=.57+.43*smoothstep(1,11,z-bottom);
        gold+=float3(.027,.27,.39)*exp2(-.021*max(0,u-155));
        return lerp(c,gold*float3(.74,.67,.59),.87);
    }
    return c;
}

// The imported cloth, moulded rod, two brackets and pier share a centre.
// Keep the thread widths in world space and filter them at match distance.
float mantleThread(float d,float radius,float aa) {
    return saturate(.5+(radius-abs(d))/aa)*saturate(2*radius/aa);
}

float3 mantle(float3 c,float3 w,float pixel,float3 ray) {
    float u=w.y-sign(w.y)*2156;
    float x=abs(u);
    float h=-w.z-290;
    if(w.x<378 || w.x>488 || x>324 || h< -102 || h>1400) return c;
    float aa=clamp(pixel/max(.64,abs(ray.x)),1,16);
    float y=x-215;
    float brass=.5+.5*cos(u*.099+.7);
    float3 bronze=float3(.28,.092,.028);
    float3 gilt=float3(.94,.49,.108);
    float3 moon=float3(.84,.72,.51);
    float3 dark=float3(.031,.039,.079);

    // Satin fills the raised red field. Follow the established diamond and
    // fold the long border into a pair of pointed chevrons below it.
    [branch] if(w.x>=455 && x<173 && h>38 && h<990) {
        float dye=smoothstep(.04,.31,(c.r-c.g)/max(.014,c.r+c.g));
        float body=dye*smoothstep(38,68,h);
        float3 silk=c*lerp(float3(1,.83,.88),float3(.88,.81,.93),smoothstep(220,740,h));
        float woven=saturate(.17+.85*c.r+.09*cos(.045*u+.006*h));
        float3 thread=lerp(bronze,moon,woven*.71)*float3(1,.91,.72);
        float outside=abs(h-264)+x;
        float below=h+x-476;
        float band=max(x-131,below*.707);
        float inner=mantleThread(band+14,2.7,aa);
        float rim=mantleThread(band,5.2,aa);
        float crown=mantleThread((outside-159)*.707,3.8,aa);
        float drop=x*.83+abs(h-508)*.51;
        float pendant=saturate(.5+(18-drop)/aa);
        float stitch=mantleThread(x,2.8,aa)*smoothstep(424,449,h)*(1-smoothstep(533,642,h));
        float embroidery=max(max(inner*.73,rim),max(crown,max(stitch,pendant)));
        silk=lerp(silk,thread,embroidery*.87);
        silk=lerp(silk,bronze,mantleThread(drop,6,aa)*.73);
        c=lerp(c,silk,body);
        // Keep the pale imported insignia intact. A warm facet catches
        // the light across the centre of its inner lozenge.
        float center=1-smoothstep(52-aa,52+aa,outside);
        float upper=smoothstep(-aa,aa,264-h);
        c=lerp(c,c*lerp(float3(.84,.63,.49),float3(1,.93,.8),upper),center*.71);
        float field=1-smoothstep(96,129,outside);
        return c*(1-.53*field);
    }

    // Cast end sockets around the hanging rod and the bases of the lamps.
    [branch] if(w.x>439 && abs(y)<54 && h>=-6 && h<260) {
        float low=abs(h-229);
        if(h>=199) {
            float border=max(abs(y)-39,low-20);
            float3 plate=lerp(dark,float3(.118,.124,.197),saturate(.5-.009*y));
            plate+=bronze*mantleThread(border,4,aa)*.74;
            plate+=gilt*mantleThread(abs(y)+low,10,aa)*.63;
            return lerp(c,plate,.82);
        }
        // No overlay on the luminous glass. Give the cap and foot a
        // dark lip with a warm fillet and cool reflection on the shoulder.
        if(h>103 && h<169) return c;
        float band=max(mantleThread(h-96,5,aa),mantleThread(h-184,5,aa));
        band=max(band,mantleThread(h-31,4,aa));
        float glint=exp2(-.005*(y+13)*(y+13));
        float3 mount=lerp(dark,bronze,.42+.25*brass)+glint*moon*.3;
        return lerp(lerp(c,mount,.32),gilt,band*.69);
    }

    [branch] if(w.x>=439 && h>=-6 && h<37 && x<246) {
        float roll=exp2(-abs(h-7)*.146);
        return lerp(c,bronze+gilt*(.18+.31*roll+.09*brass),.55);
    }

    // Light falls away vertically on the stone and pools beneath each
    // lantern. The narrow shadow behind the rod seats it on the wall.
    [branch] if(w.x>=380 && w.x<431 && x<324) {
        float2 offset=float2(y*.008,(h-134)*.0053);
        float spill=exp2(-dot(offset,offset));
        float seat=(1-smoothstep(240,272,x))*exp2(-abs(h-38)*.06);
        float foot=exp2(-.00046*y*y-.00089*(h-248)*(h-248));
        float shadow=exp2(-.000049*(u-17)*(u-17))*(1-smoothstep(341,936,h));
        float weight=smoothstep(-102,-63,h)*(1-smoothstep(283,324,x));
        c*=1-weight*(.27*seat+.35*foot+.23*shadow);
        c+=weight*float3(.106,.033,.005)*spill;
    }
    return c;
}

// Follow the five edges of the original bevelled feathers. The vane
// nearest the camera covers the ones behind it at their shared edges.
// The thick side faces of the castings can be several pixels wide
// off centre. Give those returns a stable reflected colour as well.
float3 castingReturn(float3 c,float3 w) {
    float u=abs(w.y), v=abs(w.z+361);
    [branch] if(u>459 || v>290 || w.x<286 || w.x>508) return c;
    float rim=u+.65141*v-185;
    if(abs(rim)<1.6 && w.x<437.5)
        return float3(.018,.049,.097)+float3(.014,.032,.061)*saturate((w.x-300)/136);
    if(u<202 && w.x>436 && w.x<451 && rim<1 && rim>-23) {
        float t=smoothstep(-1,15,-rim);
        return lerp(float3(.024,.068,.121),float3(.035,.107,.166),t);
    }
    if(w.x<342 || w.x>418 || u<89 || w.z>-209 || w.z<-475) return c;
    [unroll] for(int k=2;k>=0;k--) {
        float x=u-83-35*k, z=w.z+471-56*k;
        float outer=min(43+.425532*x,83+.284264*(x-94))-z;
        float inner=z-max(.360996*x,87+1.04*(x-241));
        float d=min(inner,outer);
        if(w.x>=342.5+3*k && w.x<=406.6+3*k && x>=0 && abs(d)<1.1) {
            float3 bronze=float3(.137,.079,.049);
            return bronze+float3(.11,.071,.04)*saturate((w.x-347)*.015);
        }
    }
    return c;
}

float3 featherEdge(float3 c,float3 w,float3 ray,float px) {
    [unroll] for(int k=2;k>=0;k--) {
        float2 p=w.yz+(410.92+3*k-w.x)*ray.yz/ray.x;
        float x=abs(p.x)-83-35*k;
        float z=p.y+471-56*k;
        float bottom=min((z-.361*x)*.94,(z-87-1.04*(x-241))*.693);
        float top=min((43+.426*x-z)*.92,(83+.2843*(x-94)-z)*.962);
        float dist=min(bottom,top);
        if(x>0 && dist>-px*1.3) {
            float3 gold=lerp(float3(.29,.146,.069),float3(.88,.585,.306),smoothstep(-2*px,2*px,bottom-top));
            float3 shadow=float3(.048,.059,.096);
            float3 edge=lerp(shadow,gold,smoothstep(-.86*px,.98*px,dist));
            return lerp(edge,c,smoothstep(.15*px,1.9*px,abs(dist)));
        }
    }
    return c;
}

// Resolve the gold edges at their own depth. A pixel straddling a
// bevel must have the same finish whichever triangle won the depth test.
float3 steady(float3 c,float3 w,float3 ray) {
    c=castingReturn(c,w);
    float y=abs(w.y);
    [branch] if(w.x<294 || w.x>418 || w.z>-75 || w.z<-1940 || y>2500) return c;
    float px=clamp(2*abs(CameraOrigin.x-380)*Screen.z/abs(WorldToClip[1][0]),.65,14);
    float3 shade=float3(.024,.031,.067);
    [branch] if(w.z>-212 && w.x<411) {
        // The underside of the deck steps back from X 401 to X 389.
        float z=w.z+(401-w.x)*ray.z/ray.x;
        float delta=z+110;
        if(abs(delta)<px*2.7 && w.x>=388) {
            float3 front=float3(.135,.142,.228)+float3(0,.089,.129)*exp(-y*.003);
            float3 roll=lerp(shade,front,smoothstep(-px,px,delta));
            c=lerp(roll,c,smoothstep(px*.8,px*2.7,abs(delta)));
        }
        float h=z+187;
        if(abs(h)<px*2.6 && w.x<405) {
            float3 edge=lerp(float3(.038,.027,.049),float3(.254,.111,.025),smoothstep(-px,px,h));
            c=lerp(edge,c,smoothstep(.86*px,2.6*px,abs(h)));
        }
    }
    [branch] if(w.z<-236 && y<1814 && w.x<381) {
        float2 p=w.yz+(380-w.x)*ray.yz/ray.x+float2(0,1940);
        float dist=length(p*float2(1683./1813.,1))-1683;
        float low=length(p*float2(1661./1791.,1))-1661;
        float nearEdge=min(abs(dist),abs(low));
        [branch] if(nearEdge<2.8*px) {
            float t=saturate(low/(low-dist));
            float3 metal=float3(.56,.269,.06)*(.93+.12*cos(p.x*.008))+float3(.08,.15,.13)*exp(-abs(p.x)*.002);
            metal=brassRoll(metal,t,22,px,p.x,ray);
            float3 base=dist+low>0 ? float3(.035,.024,.051) : float3(.016,.039,.096);
            float amount=smoothstep(-.92*px,.92*px,min(low,-dist));
            float3 arc=lerp(base,metal,amount);
            c=lerp(arc,c,smoothstep(.95*px,2.8*px,nearEdge));
        }
    }
    [branch] if(y>98 && y<462 && w.z<-202 && w.z>-478)
        c=featherEdge(c,w,ray,px);
    return c;
}

#define PALETTE 5
// Local to the crossing. Fade before the lodge and the castle foothill.
float viaductMist(float3 w) {
    float bridge=smoothstep(8140,8920,-w.x)*(1-smoothstep(9800,10760,-w.x));
    bridge*=smoothstep(-1330,-470,w.y)*(1-smoothstep(4360,5390,w.y));
    return bridge*smoothstep(575,-420,w.z);
}

// Stage only. Dusk has already returned for visible fighter pixels.
// Resolve light on the landscape before adding the floating paper lamps.
float3 eveningGrade(float3 c,float3 w,float3 ray) {
    float lum=dot(c,float3(.213,.715,.072));
    float warm=smoothstep(.024,.20,c.r-c.g);
    float distant=smoothstep(2200,7100,-w.x);
    float high=smoothstep(1600,3200,w.z);
    float deck=onDeck(w) ? 1 : 0;
    float3 result=c;
    [branch] if(w.x<-2420) {
        float2 p=planeAt(ray,-26500)/13000;
        float2 q=p-float2(-.232,.291);
        float sky=smoothstep(14400,19000,-w.x);
        float horizon=exp2(-62*(p.y-.093)*(p.y-.093));
        float mist=exp2(-abs(w.z-175)*.0011)*distant*(1-sky);
        float key=exp2(-6*dot(q,q));
        float shadow=1-smoothstep(.025,.31,lum);
#if PALETTE == 4
        // Layer cool air between the near firs and the occupied hillside.
        // Leave the moon, windows and bright part of the aurora alone.
        float bank=smoothstep(2600,5300,-w.x)*(1-smoothstep(7300,9350,-w.x));
        float distanceFade=smoothstep(9400,13200,-w.x);
        float3 night=c*float3(.88,.94,1.04);
        float3 violet=c*float3(1.04,.98,1);
        result=lerp(night,violet,distanceFade);
        result+=bank*float3(.006,.009,.014)*shadow;
        result+=sky*horizon*float3(.061,.012,.006);
        result+=float3(.011,.013,.018)*key*shadow;
        result=lerp(result,float3(.223,.192,.329),viaductMist(w)*.34);
        result+=mist*float3(.017,.010,.018);
        // Keep the windows legible without pushing detail into the play plane.
        result=lerp(result,c,.44*high*(1-sky));
#elif PALETTE == 1
        // Pearly air over a cooler stone town.
        result=lerp(c,lum.xxx,.18*shadow)*float3(.88,1.065,1.02);
        result+=float3(.036,.054,.071)*mist+float3(.014,.032,.039)*key;
        result+=float3(.048,.019,.016)*sky*horizon;
#elif PALETTE == 2 || PALETTE == 5
        // Indigo roofs with a pool of turquoise mist under the crossing.
        result=c*float3(.76,.895,1.05)*lerp(.69,1.0,smoothstep(.02,.38,lum));
        result+=float3(.001,.036,.048)*key*shadow;
        result+=float3(.004,.041,.046)*mist;
        result+=float3(.047,.004,.046)*sky*horizon;
#if PALETTE == 5
        // Carry moonlight down the piers behind the fighters. A hint of
        // violet keeps cyan team outlines distinct from the pale stone.
        // Taper inside the end piers so the haze never paints a
        // bright vertical strip down either abutment.
        float air=viaductMist(w)*smoothstep(-660,620,w.y)
                 *(1-smoothstep(3160,4480,w.y));
        result=lerp(result,float3(.29,.284,.45),air*.39);
        float bank=smoothstep(2800,5100,-w.x)*(1-smoothstep(6900,8300,-w.x));
        result*=1-bank*shadow*float3(.09,.08,.035);
#endif
#else
        // The last peach light behind the skyline warms the stone haze.
        result=c*float3(1.05,.88,.92)*(.83+.17*smoothstep(.03,.24,lum));
        result+=float3(.161,.041,.012)*horizon*sky;
        result+=float3(.064,.021,.018)*mist;
        result+=float3(.008,.015,.045)*key;
#endif
        float town=distant*(1-sky)*(1-warm);
        result=lerp(result,lum.xxx,.092*town*(1-high));
        result=lerp(result,c*float3(1.04,.98,.90),warm*.82);
        result=lerp(result,c,.85*smoothstep(.42,1.22,lum));
        return max(0,result);
    }
    // Preserve the rolling gold edge, cool the shade and keep the deck neutral.
    float blue=smoothstep(.008,.12,c.b-c.r);

#if PALETTE == 4
    // Keep the surface grey and let its back edge pick up the sky.
    float depth=smoothstep(320,-2370,w.x)*deck;
    float moonlit=exp2(-abs(w.y-490)*.00085);
    float3 paving=c*lerp(float3(1.02,1.02,1.01),float3(.89,.94,1.01),depth);
    paving+=float3(.014,.019,.027)*depth*moonlit;
    float3 under=c*float3(.91,.935,.994);
    result=lerp(under,paving,deck);
    // The projected sill spans several faces. Preserve the resolved
    // colour across their shared edge, independent of the depth winner.
    float3 grade=lerp(result,c*float3(.91,.92,.95),warm*(1-deck));
    float weight=max(depth,smoothstep(36,94,abs(w.z+110)));
    return lerp(c,grade,weight);
#elif PALETTE == 1
    result=c*lerp(float3(.96,1.03,1.03),float3(1.05,1.06,1.03),deck);
#elif PALETTE == 2 || PALETTE == 5
    result=c*lerp(float3(.78,.89,1.03),float3(.97,1.01,1.05),deck);
#else
    result=c*lerp(float3(.96,.87,.96),float3(1.08,1.01,1.0),deck);
#endif
#if PALETTE != 4
    float3 metal=c*float3(1.07,1.01,.92);
    float3 finish=lerp(lerp(c,result,blue),metal,warm*.72);
#if PALETTE == 5
    // Keep the lit deck and its underside continuous across the bevel.
    float weight=max(deck*smoothstep(320,-2370,w.x),smoothstep(36,94,abs(w.z+110)));
    return lerp(c,finish,weight);
#else
    return finish;
#endif
#endif
}

float4 Dusk(ScreenIn i) : SV_Target {
    float3 w=SceneWorld(i.pos.xy,i.uv);
    float3 ray=normalize(w-CameraOrigin.xyz);
    float3 c=SceneColor(i.uv);
#ifdef MATCH
    // Preserve the actual fighter lighting and the effects drawn over the body.
    float cz=FighterDepth.Load(int3(i.pos.xy,0));
    if(cz>0 && cz>=SceneDepthTex.Load(int3(i.pos.xy,0))*.9999) return float4(c,1);
#endif
    float2 p=planeAt(ray,0);
    if(w.x < -15100 || SceneDepth(i.pos.xy)>80000) {
        c=sky(ray);
    } else {
#ifdef MATCH
        // Four bilinear samples cover the narrow bevels on the gate and railings.
        // Leave the play plane and fighter colour alone.
        float2 d=Screen.zw*.69;
        if(w.x < -320 || w.z < -68) {
            float3 a=SceneColor(i.uv+d)+SceneColor(i.uv-d);
            float3 b=SceneColor(i.uv+float2(d.x,-d.y))+SceneColor(i.uv+float2(-d.x,d.y));
            float3 avg=(a+b)*.25;
            float3 folded=float3(w.x,abs(w.y),w.z);
            float farMix=smoothstep(1.1,5.8,length(w-CameraOrigin.xyz)*.5*Screen.w);
            bool foliage=folded.x>299 && folded.x<344 && folded.z<-190 && folded.y>1250;
            bool wing=folded.x>395 && folded.y<500 && folded.z<-90;
            float weight=.68;
            if(wing || foliage) {
                // Keep the colour of the reflection as the highlight narrows.
                float peak=max(c.r,max(c.g,c.b));
                float amount=lerp(.26,.86,farMix);
                c*=lerp(1,2.4/max(2.4,peak),amount);
                weight+=.24*amount;
            }
            c=lerp(c,avg,weight);
        }
#endif
        float3 n=SceneNormal(i.pos.xy);
        float side = saturate(dot(n,float3(-.2,.7,.67)));
        float shadow=0;

#ifdef MATCH
        const int taps=6;
#else
        const int taps=12;
#endif
        for(int j=0;j<taps;j++){
            float a=j*2.399;
            float2 off=float2(cos(a),sin(a))*(.0017+.00074*j)*Screen.y;
            float2 px=clamp(i.pos.xy+off,.5,Screen.xy-.5);
            float3 v=SceneWorld(px,px*Screen.zw)-w;
            float ds=max(1,dot(v,v));
            shadow+=saturate(dot(n,v)*rsqrt(ds)-.12)*saturate(1-ds/125000);
        }
#ifdef MATCH
        c*=1-min(.49,.185*shadow);
#else
        c*=1-min(.65,.155*shadow);
#endif
        c*=float3(.34,.43,.64);
        if(w.x>488 && abs(w.y)<91 && w.z<-186 && w.z>-530) c*=float3(.04,1.4,6);
#ifdef MATCH
        else {
            float warm=smoothstep(.5,.8,c.r)*smoothstep(.33,.51,c.g)*(1-smoothstep(.65,1,c.b));
            c*=lerp(1,float3(1.42,.84,.57),warm);
        }

#else
        else if(c.r>.6 && c.g>.4 && c.b<.85) c*=float3(1.5,.83,.5);
#endif
        c+=float3(.04,.115,.15)*side;
        if(w.z>-.25 && w.z<7 && abs(w.x)<409 && abs(w.y)<2070) {
            c*=float3(.68,.76,.82);
        }
        // Keep the lamps warm after grading the reflected moonlight.
        if (w.z>200 && w.x>-715 && abs(w.y)<3600 && c.r>1.3 && c.b<1.6){
            c.gb*=float2(.76,.38);
        }
#ifdef MATCH
        c=fittings(c,w,length(w-CameraOrigin.xyz)*.5*Screen.w,ray);
        float span=length(w-CameraOrigin.xyz)*.5*Screen.w;
        float3 finish=c;
        finish=dressedStone(finish,w,span,ray);
        finish=enamel(finish,w,span,ray);
        finish=satin(finish,w,span,ray);
        finish=regalia(finish,w,span,ray);
        finish=spandrel(finish,w,span,ray);
        finish=diadem(finish,w,span,ray);
        finish=mantle(finish,w,span,ray);
        finish=steady(finish,w,ray);
        c=lerp(c,finish,1.0000);
#endif
        c=lerp(c,float3(.069,.085,.17),smoothstep(600,15000,-w.x)*.79);
    }
#ifdef ARENA
    if(w.x>-15100 && w.x<-470)
        c=lerp(c,c*float3(.46,.52,.65)+float3(.012,.014,.032),smoothstep(3300,2000,w.z)*.76);
    if(w.x>-15100) {
        float depth=smoothstep(-420,-1630,w.z);
        float dim=smoothstep(316,-400,w.x);
        c*=lerp(1,float3(.49,.38,.32),depth*dim);
        float2 hall=float2(abs(w.y)-1180,w.z+2230);
        float2 cell=float2(hall.x-round(hall.x/649)*649,hall.y);
        float dist=length(cell);
        float torch=smoothstep(800,1020,abs(w.y))*smoothstep(3530,3320,abs(w.y));
        torch*=smoothstep(-1150,-490,w.x)*smoothstep(380,-90,w.x);
        c+=torch*float3(1,.285,.025)*(exp(-dist*.004)*.85+exp(-dist*.021)*6);
        float edge=smoothstep(303,392,w.x);
        c+=depth*edge*float3(.045,.109,.137)*saturate(SceneNormal(i.pos.xy).z+.32);
        float2 bay=float2(abs(w.y)-3850,w.z+792);
        bay.x-=round(bay.x/790)*790;
        c+=float3(1,.21,.03)*smoothstep(3410,3610,abs(w.y))*smoothstep(6630,6290,abs(w.y))
            *smoothstep(-1180,-640,w.x)*smoothstep(0,-251,w.x)*1.58*exp(-length(bay)*.009);
    }
    if(w.x>-1700 && w.y < -4130 && w.z>1480 && w.z<3900) {
        float green=saturate((c.g-c.r)*21)*smoothstep(1480,1900,w.z)*smoothstep(-4130,-4800,w.y);
        c=lerp(c,c.g*float3(2.94,.76,1.76)+float3(.123,.018,.062),green);
    }
    if(w.x>-15100 && w.z<-600) {
        float frontMix=smoothstep(-750,340,w.x);
        float detail=Noise(w.yz*.009);
        c*=lerp(1,float3(.68,.58,.67)+detail*.22,frontMix*smoothstep(-630,-1640,w.z));
        if(w.x>356 && w.x<430) {
            float y=abs(w.y);
            float h=y<3260 ? -2970 : (y<4710 ? -2190 : -770);
            float d=abs(w.z-h+23);
            if(y<3260 || (y>3090 && y<4710) || (w.y<-4940 && y<6120))
                c+=float3(.92,.44,.079)*exp(-d*.052);
        }
    }
#endif
#ifdef MATCH
    // Keep vegetation and the gate foundations darker than the playable lip.
    if(w.x > -15000 && !(abs(w.y)<=2500.5 && w.x>=-2410.5 && w.x<411 && w.z>=-110 && w.z<.5)) {
        float sideFade=smoothstep(2110,2540,abs(p.x))*smoothstep(715,70,p.y)*smoothstep(300,-300,w.x);
        c=lerp(c,c*float3(.18,.28,.46)+float3(.016,.03,.046),sideFade);
    }
#endif
    float3 pigment=c;
    c=studyLight(c,w,ray,i.pos.xy);
    c=vaultLight(c,w);
    c=relief(c,w,i.pos.xy);
    // Separate the two banks in value and soften their bases into the valley.
    if(w.x<-1800 && w.x>-7150 && abs(w.y)>2100 && !onDeck(w)) {
        float3 n=SceneNormal(i.pos.xy);
        float upland=smoothstep(-1540,-620,w.z);
        float sky=smoothstep(.28,.99,n.z)*(.12+.88*upland);
        float west=saturate(.49+(.44*n.y+.37*n.z)*(.39+.61*upland));
        float3 shale=lerp(float3(.018,.014,.055),float3(.058,.098,.195),west);
        float3 cap=lerp(float3(.045,.109,.177),float3(.14,.265,.393),west);
        float bed=w.z+.21*abs(w.y)+.08*w.x;
        float strata=.5+.5*cos(.021*bed+1.7*sin(bed*.005));
        float crack=abs(frac(bed*.0027+.23*sin(w.y*.008)+.08*sin(w.z*.009))-.5);
        shale*=.91+.1*strata-.14*(1-smoothstep(0,.033,crack));
        shale+=float3(.013,.006,.018)*smoothstep(-1780,-320,w.z);
        float3 rock=lerp(shale,cap,sky*sky);
        float green=smoothstep(.002,.059,c.g-c.r);
        rock=lerp(rock,float3(.008,.047,.075)+c*float3(.58,.75,.73),green*.72*upland);
        float depth=smoothstep(3100,5210,-w.x);
        float mist=saturate(depth*.68+.55*smoothstep(510,2570,-w.z));
        float crown=smoothstep(-1470,-210,w.z);
        c=lerp(lerp(rock,c,.17+.58*crown),float3(.111,.14,.278),mist);
    }

    c=valleyLight(c,w,i.pos.xy);
    c=precinct(c,w,i.pos.xy,pigment);
    c=hillLight(c,w,i.pos.xy,pigment);
    c=lodgeLight(c,w,i.pos.xy);
    c=townLight(c,w,i.pos.xy);
    c=breeze(c,w,pigment,i.pos.xy);
    c=stoneWindows(c,w);
    c=shaft(c,ray,w);
    c=lowMist(c,w,ray);
    c=valley(c,w,ray,i.pos.xy);
    c=eveningGrade(c,w,ray);
    if(w.x<-13000)c+=procession(ray,-13000);
    if(w.x<-6700)c=flotilla(c,ray,-6700,7,0,.62);
    if(w.x<-5700)c=releasePair(c,ray,-5700);
#ifdef MATCH
    c=crossing(c,w,ray);
#elif defined(ARENA)
    if(w.x<180 && p.y>-2950){
        c=fall(c,ray,180,2796,-248,239,3800,9);
        c=fall(c,ray,180,-2796,-248,214,3800,31);
    }
#else
    if(w.x<695){
        c=fall(c,ray,695,2796,-248,239,2850,9);
        c=fall(c,ray,695,-2796,-248,214,2520,31);
    }
#endif
#ifdef ARENA
    p.y+=1700;
#endif
#ifdef MATCH
    // Neither mist nor spray can reach the upper part of the frame.
    if(p.y < -760) {
#endif
    float veil=Fbm(p*float2(.0009,.002)+float2(Time*.07,3),4);
    c=lerp(c,float3(.079,.23,.287),smoothstep(1380,3370,-p.y+veil*490)*.76);


#ifdef MATCH
    }
#endif
    if(w.x<-2540)c=flotilla(c,ray,-2540,19,1,.95*smoothstep(2540,5200,-w.x));
#ifdef ARENA
    p.y-=1700;
    float2 g=(p+float2(53*Time,113*Time))/211;
    float2 id=floor(g);
    float2 leaf=(frac(g)-.5-(Hash2(id)-.5)*.62)*211;
    leaf.x+=24*sin(id.y*4+Time*1.6);
    float petals=smoothstep(4290,5260,p.x)*smoothstep(7440,6390,p.x)
        *smoothstep(120,610,p.y)*smoothstep(3220,2520,p.y);
    c+=petals*float3(2,.48,.54)*exp(-dot(leaf,leaf)*.013)*step(.5,Hash(id));
    float haze=smoothstep(3320,4310,-p.y+veil*490);
    c=lerp(c,float3(.032,.15,.205)+.064*veil,haze);
    c+=float3(.012,.067,.086)*exp(-abs(p.y+3690)*.0019);
    for(int k=0;k<4;k++){
        float2 delta=float2(abs(p.x)-1180-k*649,p.y+2250);
        c+=float3(.92,.24,.016)*(.82+.13*sin(Time*3+k))*exp(-length(delta)*.006);
    }
#endif
    c+=fireflies(ray,w);
    return float4(c,1);
}
