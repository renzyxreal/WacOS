// Material Golden Gate: mesmas constantes e equações do oráculo Rust.
// O fundo permanece em texturas GPU; nenhum quadro volta para a CPU.
struct Surface {
    float4 rect, params, reflection, fadeSpec, glowTop, gain, rangeLip;
};
cbuffer Frame : register(b0) {
    float4 extent; // largura/altura em pixels, densidade, número de superfícies
    float4 groupRect;
    float4 tuning; // escuro, tinta, recorte superior em DIP, raio do kernel
    float4 softInfo; // passo, LOD
    float4 motion; // óptica, cobertura, dissolução, exposição da face
    float4 visibility; // exposição do aro, difusão ao redor, texto, reservado
    float4 splines[18];
    float4 weights[48];
    float4 softWeights[4];
};
Texture2D<float4> sourceImage : register(t0);
Texture2DArray<float4> levelsImage : register(t1);
Texture2D<float4> zoneImage : register(t2);
Texture2D<float4> softImage : register(t3);
StructuredBuffer<float4> statistics : register(t4);
StructuredBuffer<Surface> surfaces : register(t5);
Texture2D<float4> shadowImage : register(t6);
Texture2D<float4> intermediateImage : register(t7);
SamplerState linearClamp : register(s0);
RWTexture2DArray<float4> levelsOutput : register(u0);
RWTexture2D<float4> imageOutput : register(u1);
RWStructuredBuffer<float4> statisticsOutput : register(u2);

float smooth01(float x) {x=saturate(x);return x*x*(3-2*x);}
float smoothRange(float a,float b,float x) {return smooth01((x-a)/(b-a));}
float luminance(float3 c) {return dot(c,float3(.2126,.7152,.0722));}
float3 quantize(float3 c) {return floor(saturate(c)*255+.5)/255;}
int2 clampedPixel(int2 p) {return clamp(p,int2(0,0),int2(extent.xy)-1);}
float2 uv(float2 p) {return p*extent.z/extent.xy;}
float3 sceneAt(float2 p) {return zoneImage.SampleLevel(linearClamp,uv(p),0).rgb;}
float3 softAt(float2 p) {return softImage.SampleLevel(linearClamp,uv(p),0).rgb;}
bool inFrame(uint2 p) {return all(p<uint2(extent.xy));}
float zoneLevel(float2 p) {
    float2 q=p-groupRect.xy;
    float outside=length(max(-q,0)+max(q-groupRect.zw,0));
    float inside=min(min(q.x,q.y),min(groupRect.z-q.x,groupRect.w-q.y));
    float distance=inside<0 ? -outside : inside;
    float u=min(saturate((distance+40)/60),saturate((p.y-tuning.z)/40));
    return smooth01(u)*4;
}
[numthreads(8,8,1)]
void BlurHorizontal(uint3 id:SV_DispatchThreadID) {
    if(!inFrame(id.xy))return;
    float3 a=0,b=0,c=0,d=0;
    int radius=(int)tuning.w;
    [loop]for(int i=-radius;i<=radius;i++) {
        float3 color=sourceImage.Load(int3(clampedPixel(int2(id.xy)+int2(i,0)),0)).rgb;
        float4 k=weights[abs(i)];a+=color*k.x;b+=color*k.y;c+=color*k.z;d+=color*k.w;
    }
    levelsOutput[uint3(id.xy,0)]=float4(a,1);levelsOutput[uint3(id.xy,1)]=float4(b,1);
    levelsOutput[uint3(id.xy,2)]=float4(c,1);levelsOutput[uint3(id.xy,3)]=float4(d,1);
}
// Dois pesos Gaussianos adjacentes por amostra linear, com o mesmo kernel.
// Cada nível termina no próprio raio; não lê dezenas de pesos zerados.
float3 verticalLevel(uint2 p,int level) {
    float3 color=levelsImage.Load(int4(p,level,0)).rgb*weights[0][level];
    int radius=(int)ceil(2.7*extent.z*(level+1));
    [loop]for(int i=1;i<=radius;i+=2) {
        float a=weights[i][level],b=i+1<=radius?weights[i+1][level]:0,total=a+b;
        float offset=i+b/max(total,1e-20);float2 centre=float2(p)+.5;
        color+=(levelsImage.SampleLevel(linearClamp,float3((centre+float2(0,offset))/extent.xy,level),0).rgb+
                levelsImage.SampleLevel(linearClamp,float3((centre-float2(0,offset))/extent.xy,level),0).rgb)*total;
    }
    return color;
}
[numthreads(8,8,1)]
void BlurVertical(uint3 id:SV_DispatchThreadID) {
    if(!inFrame(id.xy))return;
    float3 a=verticalLevel(id.xy,0),b=verticalLevel(id.xy,1),c=verticalLevel(id.xy,2),d=verticalLevel(id.xy,3);
    levelsOutput[uint3(id.xy,0)]=float4(quantize(a),1);levelsOutput[uint3(id.xy,1)]=float4(quantize(b),1);
    levelsOutput[uint3(id.xy,2)]=float4(quantize(c),1);levelsOutput[uint3(id.xy,3)]=float4(quantize(d),1);
}
float3 filteredLevel(uint2 p,int level) {
    return level==0 ? sourceImage.Load(int3(p,0)).rgb : levelsImage.Load(int4(p,level-1,0)).rgb;
}
[numthreads(8,8,1)]
void FilterZone(uint3 id:SV_DispatchThreadID) {
    if(!inFrame(id.xy))return;
    float level=zoneLevel(float2(id.xy)/extent.z);
    int lower=(int)floor(level),upper=min(lower+1,4);
    float weight=floor((1-(level-lower))*255+.5)/255;
    imageOutput[id.xy]=float4(quantize(lerp(sourceImage.Load(int3(id.xy,0)).rgb,quantize(lerp(filteredLevel(id.xy,upper),filteredLevel(id.xy,lower),weight)),visibility.y)),1);
}
float softWeight(int i) {return softWeights[i/4][i%4];}
[numthreads(8,8,1)]
void SoftHorizontal(uint3 id:SV_DispatchThreadID) {
    if(!inFrame(id.xy))return;float3 c=0;
    [unroll]for(int i=0;i<13;i++) {
        float2 p=float2(id.xy)+.5+float2((i-6)*softInfo.x*extent.z,0);
        c+=zoneImage.SampleLevel(linearClamp,p/extent.xy,softInfo.y).rgb*softWeight(i);
    }
    imageOutput[id.xy]=float4(quantize(c),1);
}
[numthreads(8,8,1)]
void SoftVertical(uint3 id:SV_DispatchThreadID) {
    if(!inFrame(id.xy))return;float3 c=0;
    [unroll]for(int i=0;i<13;i++) {
        float2 p=float2(id.xy)+.5+float2(0,(i-6)*softInfo.x*extent.z);
        c+=intermediateImage.SampleLevel(linearClamp,p/extent.xy,softInfo.y).rgb*softWeight(i);
    }
    imageOutput[id.xy]=float4(quantize(c),1);
}
[numthreads(1,1,1)]
void MeasureSurfaces(uint3 id:SV_DispatchThreadID) {
    if(id.x>=(uint)extent.w)return;Surface s=surfaces[id.x];float3 average=0;
    [unroll]for(int y=0;y<3;y++)[unroll]for(int x=0;x<9;x++)
        average+=softAt(s.rect.xy+s.rect.zw*(float2(x+.5,y+.5)/float2(9,3)))/27;
    float brightness=floor(saturate(luminance(average))*255+.5)/255;
    average=quantize(average);float saturation=(max(average.r,max(average.g,average.b))-min(average.r,min(average.g,average.b)))/max(luminance(average),.08);
    statisticsOutput[id.x]=float4(brightness,saturation,0,0);
}
float2 unit(float2 v) {return v/max(length(v),1e-20);}
float3 sweep(float x,bool wide) {
    int i=x>=1.4375?8:x>=1.375?7:x>=1.25?6:x>=1.125?5:x>=1?4:x>=.875?3:x>=.75?2:x>=.625?1:0;
    float start=i==8?1.4375:.5+i*.125;float u=x-start;float4 c=splines[i+(wide?9:0)];
    return float3(((c.w*u+c.z)*u+c.y)*u+c.x,(3*c.w*u+2*c.z)*u+c.y,6*c.w*u+2*c.z);
}
float shapeDistance(Surface s,float2 p) {
    float r=s.params.x,power=s.params.y;float2 q=abs(p-s.rect.xy-s.rect.zw*.5)-(s.rect.zw*.5-r);
    float2 v=max(q/r,0);float level=pow(pow(v.x,power)+pow(v.y,power),1/power);
    if(level>1e-5) {float2 g=pow(v/level,power-1)/r;return (level-1)/max(length(g),1e-5);}
    return max(abs(p.x-s.rect.x-s.rect.z*.5)-s.rect.z*.5,abs(p.y-s.rect.y-s.rect.w*.5)-s.rect.w*.5);
}
float3 contour(Surface s,float2 p) {
    float r=s.params.x;float2 local=p-s.rect.xy-s.rect.zw*.5;
    if(s.params.z!=1 || s.rect.z<=s.rect.w*1.6) {
        float d=shapeDistance(s,p);float2 n;
        if(s.params.z==3) {
            float2 q=abs(local)-(s.rect.zw*.5-r);
            n=any(q>0)?unit(pow(max(q/r,0),s.params.y-1)*sign(local)):(q.x>q.y?float2(sign(local.x),0):float2(0,sign(local.y)));
        } else n=unit(float2(shapeDistance(s,p+float2(.25,0))-shapeDistance(s,p-float2(.25,0)),shapeDistance(s,p+float2(0,.25))-shapeDistance(s,p-float2(0,.25)))+1e-6);
        return float3(d,n);
    }
    float2 inward=s.rect.zw*.5-abs(local),direction=sign(local);
    if(inward.x>=r*1.5 || inward.y>=r) return inward.x<inward.y?float3(-inward.x,direction.x,0):float3(-inward.y,0,direction.y);
    float2 q=inward/r;bool wide=s.rect.z>s.rect.w*3;float2 ad=unit(1-q+1e-7);
    if(ad.y<0)ad=float2(1,0);else if(ad.x<.5)ad=float2(.5,.866025403784);
    float arc=length(q-1+ad),t=clamp(q.x,.5,1.5);
    [unroll]for(int j=0;j<4;j++){float3 f=sweep(t,wide);float den=1+f.y*f.y+(f.x-q.y)*f.z;if(abs(den)>1e-5)t=clamp(t-((t-q.x)+(f.x-q.y)*f.y)/den,.5,1.5);}
    float3 f=sweep(t,wide);float distance=length(q-float2(t,f.x));float2 n=unit(float2(f.y,-1));
    bool inside=q.x<.5?length(1-q)<=1:q.y>=sweep(q.x,wide).x;
    if(arc<distance){distance=arc;n=-ad;}
    return float3(distance*r*(inside?-1:1),-n*direction);
}
float positive(float x) {float t=x/.08;return x<=0?0:x>=.08?x:.08*t*t*t*(6-8*t+3*t*t);}
float absolute(float x) {return positive(x)+positive(-x);}
float erfApprox(float x) {float a=abs(x),t=1/(1+.3275911*a);float p=(((((1.061405429*t-1.453152027)*t)+1.421413741)*t-.284496736)*t+.254829592)*t;return sign(x)*(1-p*exp(-a*a));}
float rimCoverage(float d,float centre,float width,float pixel) {float a=d-pixel*.5,b=min(d+pixel*.5,0);return b<=a?0:saturate(.886226925*width/pixel*(erfApprox((b-centre)/width)-erfApprox((a-centre)/width)));}
float plateau(float d,float width,float pixel) {
    float a=d-pixel*.5,b=min(d+pixel*.5,0),centre=-.5;if(b<=a)return 0;
    float end=min(b,centre),integral=end>a?.886226925*width*(erfApprox((end-centre)/width)-erfApprox((a-centre)/width)):0;
    return saturate((integral+max(b-max(a,centre),0))/pixel);
}
float2 bentAt(Surface s,float2 p,float2 n,float depth) {
    [branch]if(motion.x>=1){float cap=saturate(1-depth/14.4);return p-n*(80*(1-sqrt(max(1-cap*cap,0))));}
    float transition=1-motion.x;
    float section=lerp(14.4,min(s.rect.z,s.rect.w)*.5,transition*(1-smoothRange(.2,.8,-n.y)));
    float cap=saturate(1-depth/section),sag=80*(1-sqrt(max(1-cap*cap,0)));
    float shallow=29.83108*.27*4*cap*(1-cap)*(1-motion.z)*(1-smoothRange(.2,.8,-n.y));
    float edgeDepth=saturate(depth/8);float lower=29.83108*.65*4*edgeDepth*(1-edgeDepth);
    shallow=lerp(shallow,lower,smoothRange(.2,.8,n.y));
    float lip=29.83108*(1-motion.z)*exp(-depth/lerp(2,1.5,positive(-n.y)));
    if(s.rect.z>s.rect.w*1.6&&s.rect.z<s.rect.w*3)lip*=1-.6*transition*smoothRange(.2,.8,n.y);
    return p-n*lerp(sag,shallow+lip,transition);
}
float3 ray(Surface s,float2 p,float2 n,float depth){return softAt(bentAt(s,p,n,depth));}
float4 shade(Surface s,float2 stats,float2 p,float3 geometry,float density) {
    float d=geometry.x;float2 n=geometry.yz;float aa=1/density,cover=saturate(.5-d/aa),shadow=.012*exp(-max(d,0)/1.2);
    float rimExposure=min(1,visibility.x*(1+3*motion.z*smoothRange(.2,.8,n.y)));
    if(cover<.001)return float4(0,0,0,shadow*rimExposure);
    float depth=max(-d,0),up=positive(-n.y),down=positive(n.y),side=1-absolute(n.y);
    float turn=n.y<0?lerp(pow(up,2.5),smoothRange(s.fadeSpec.x,s.fadeSpec.y,up),s.fadeSpec.z):pow(abs(n.y),2.5);
    float inner=saturate(.5-(d+.35)/aa),edge=d>-.8&&d<.8?min(cover,max(cover-inner,0))*(1-turn):0;
    float3 diffused=ray(s,p,n,depth)*.375;float spread=.6*(1-smoothRange(7.2,14.4,depth));
    if(spread>.001){[unroll]for(int j=-2;j<=2;j++){if(j==0)continue;float offset=min(j*spread,depth);diffused+=ray(s,p+n*offset,n,max(depth-offset,0))*(abs(j)==1?.25:.0625);}}
    else diffused=ray(s,p,n,depth);
    // Liquid Glass dos Ajustes: as contas de glass_strength/veil do oráculo Rust; no meio do controle as duas são zero
    float amount=saturate(tuning.y),dark=tuning.x,clearness=max(1-2*amount,0),solid=.88*max(2*amount-1,0);
    [branch]if(clearness>0)diffused=lerp(diffused,sceneAt(bentAt(s,p,n,depth)),.85*clearness*smoothRange(0,14.4,depth));
    float response=luminance(diffused);
    float dimming=smoothRange(.70,.99,response)*(.10+.08*amount+.02*dark);
    float lift=(1-smoothRange(.08,.20,response))*lerp(.025+.060*amount,.018+.047*amount,dark);
    dimming*=motion.x;lift*=motion.x;
    float3 c=lerp(diffused*(1-dimming),1,lift);float lum=luminance(c),coating=.34*motion.y/(1+max(stats.y-.30,0)*4);
    coating*=1-clearness*(1-.7*smoothRange(.45,.80,lum));
    c=lerp(saturate(lerp(lum,.315,coating)+(c-lum)*lerp(1,1.2,motion.x)),lerp(.34,.17,dark),solid*motion.y);
    float3 transmission=c;
    bool pill=s.rect.z>s.rect.w*1.6,wide=pill&&s.rect.z>s.rect.w*3;
    float strength=lerp(.26,.46,smoothRange(.3,.6,stats.x));strength=lerp(.14,strength,absolute(n.y));
    float span=up*s.glowTop.x+down*s.glowTop.y+side*s.glowTop.z;
    if(pill&&!wide){float darkface=1-smoothRange(.4,.6,stats.x);strength*=1-.08*up*darkface;span*=1-.10*up*darkface;}
    float glow=strength*exp(-depth/max(span,1e-6))*smoothRange(.15,.40,depth);float3 reflected=sceneAt(p);
    float3 glowLight=lerp(1,saturate(reflected*1.8+.05),smoothRange(.25,.5,stats.y));c=lerp(c,max(c,glowLight),glow);
    float cornerSpread=1+s.reflection.z*absolute(n.x)*up,topWidth=s.glowTop.w*lerp(3,1,motion.x)*cornerSpread;
    float lip=saturate(rimCoverage(d,-.10,topWidth,aa)/max(cover,.001)),shoulder=exp(-depth/1.2);
    float lower=.98*exp(-pow((depth-.20)/s.rangeLip.z,2))+.025*shoulder;
    if(pill&&!wide)lip=lerp(lip,saturate(rimCoverage(d,-.25,topWidth*1.2,aa)/max(cover,.001)),1-smoothRange(.4,.6,stats.x));
    if(wide)lip=saturate(plateau(d,topWidth*.85,aa)/max(cover,.001))/.95;lip/=sqrt(cornerSpread);
    if(pill){float along=min(p.x-s.rect.x,s.rect.x+s.rect.z-p.x)/s.params.x;if(wide)lower=exp(-pow(max(depth-.5,0)/(s.rangeLip.z*.85),2));lower*=lerp(.8,1,smoothRange(1.35,1.5,along));}
    float topGain=1+(s.gain.x-1)*pow(up,4),bottomGain=1+(s.gain.y-1)*pow(down,4);
    float sideRim=(s.params.z==1||s.params.z==2)?0:side*.18*exp(-pow((depth-.40)/.35,2));
    float rimStrength=saturate(pow(up,lerp(1.5,s.reflection.x,motion.x))*(.95*lip*topGain+.16*shoulder)+sideRim+pow(down,2.5)*lower*bottomGain);
    if(motion.x<1){float2 reflectedRay=lerp(bentAt(s,p,n,depth),p+n*depth-n*29.83108*(1-motion.z),up);reflected=lerp(reflected,sceneAt(reflectedRay),1-motion.x);}
    float3 rim=saturate((reflected*1.8+.05)*(1-.10*down));rim=lerp(rim,1,saturate(s.fadeSpec.w*pow(up,8)*lip));
    float exposure=s.rangeLip.y>s.rangeLip.x?1-smoothRange(s.rangeLip.x,s.rangeLip.y,luminance(rim)):1;
    rim=saturate(rim*(1+exposure*((s.gain.z-1)*pow(up,4)*lip+(s.gain.w-1)*pow(down,4)*lower)));
    rim*=1-(s.reflection.y*positive(-n.x)+s.reflection.w*positive(n.x))*up;c=lerp(c,max(c,rim),rimStrength);
    [branch]if(motion.x==1&&motion.y==1&&motion.z==0&&motion.w==1&&visibility.x==1){
        float alpha=cover+shadow*(1-cover),face=max(cover-edge*(1-rimStrength),0);return float4(min(c*face,alpha),alpha);
    }
    bool roundControl=!pill&&max(s.rect.z,s.rect.w)<100;
    float faceExposure=motion.w*((wide||roundControl)?1:lerp(.65,1,motion.x));
    if(wide)faceExposure=min(1,faceExposure*(1+3*motion.z*smoothRange(.2,.8,n.y)*exp(-depth/3)));
    float exposureAlpha=max(faceExposure,rimExposure);float3 clear=sceneAt(p);
    c=saturate((transmission*faceExposure+clear*(exposureAlpha-faceExposure)+(c-transmission)*rimExposure)/max(exposureAlpha,.0001));
    float alpha=cover*exposureAlpha+shadow*(1-cover)*rimExposure;
    float face=max(cover*exposureAlpha-edge*(1-rimStrength)*rimExposure,0);
    return float4(min(c*face,alpha),alpha);
}
[numthreads(8,8,1)]
void Compose(uint3 id:SV_DispatchThreadID) {
    if(!inFrame(id.xy))return;float2 p=(float2(id.xy)+.5)/extent.z;
    float level=zoneLevel(float2(id.xy)/extent.z),lower=floor(level),weight=floor((1-(level-lower))*255+.5)/255;
    float reveal=(lower==0?1-weight:1)*visibility.y;
    float3 display=quantize(lerp(filteredLevel(id.xy,min((int)lower+1,4)),filteredLevel(id.xy,(int)lower),weight));
    float4 result=float4(display*reveal,reveal);
    float shadow=shadowImage.Load(int3(id.xy,0)).a*motion.w;result*=1-shadow;result.a+=shadow;
    [loop]for(uint i=0;i<(uint)extent.w;i++) {
        Surface s=surfaces[i];if(any(p<s.rect.xy-20)||any(p>s.rect.xy+s.rect.zw+20))continue;
        int grid=(int)s.params.w;float4 layer=0;
        [loop]for(int y=0;y<grid;y++)[loop]for(int x=0;x<grid;x++) {
            float2 q=(float2(id.xy)+(float2(x,y)+.5)/grid)/extent.z;
            layer+=shade(s,statistics[i].xy,q,contour(s,q),extent.z*grid)/(grid*grid);
        }
        result=layer+result*(1-layer.a);
    }
    imageOutput[id.xy]=saturate(result);
}
