struct Bild {
    kamera: mat4x4<f32>,
    pixel: vec4<f32>,
    gebiet: vec4<f32>,
    licht: vec4<f32>,
    lod: vec4<f32>,
    optionen: vec4<u32>,
}
@group(0) @binding(0) var<uniform> bild: Bild;
struct Punkt { x:f32, y:f32, z:f32 }
@group(0) @binding(1) var<storage,read> punkte: array<Punkt>;
@group(0) @binding(2) var<storage,read_write> tiefen: array<atomic<u32>>;
@group(0) @binding(3) var<storage,read_write> stunden: array<vec2f>;
@group(0) @binding(4) var<storage,read_write> liste: array<u32>;
struct Zeichenbefehl { ecken:u32, anzahl:atomic<u32>, start:u32, basis:u32 }
@group(0) @binding(5) var<storage,read_write> befehl: Zeichenbefehl;
@group(0) @binding(6) var<storage,read> ergebnis: array<vec2f>;
@group(0) @binding(7) var luftbild: texture_2d<f32>;
@group(0) @binding(8) var<storage,read_write> grenzen: array<atomic<u32>,2>;
@group(0) @binding(9) var<storage,read> skalaHoehe: vec2u;
@group(0) @binding(10) var monumente: texture_2d<u32>;
const nullpunkt=4194304u;

fn position(punkt:Punkt) -> vec4<f32> {
    let code=i32(punkt.z);
    return vec4f(punkt.x,punkt.y,f32(code >> 5u)*0.001,f32(code & 31));
}
fn sichtbar(ort:vec4f)->bool {
    return (bild.optionen.w & (1u << u32(ort.w)))!=0u;
}
fn projektion(ort:vec4f)->vec3u {
    let achsen=mat2x2f(bild.licht.y,-bild.licht.x,-bild.licht.x,-bild.licht.y);
    let zelle=round((achsen*ort.xy)/bild.gebiet.z);
    let mitte=round((achsen*bild.gebiet.xy)/bild.gebiet.z);
    let koordinaten=clamp(zelle-mitte+bild.gebiet.w*0.5,vec2f(1.),vec2f(bild.gebiet.w-2.));
    return vec3u(vec2u(koordinaten),u32(1000000.+ort.z*1000.));
}
@compute @workgroup_size(256)
fn werfen(@builtin(global_invocation_id) id:vec3u){
    if(id.x>=arrayLength(&punkte)){return;}
    let ort=position(punkte[id.x]);
    if(!sichtbar(ort)||ort.w==14.){return;}
    let ortLicht=projektion(ort);
    let start=ortLicht.y*u32(bild.gebiet.w)+ortLicht.x-1u;
    for(var spalte=0u;spalte<3u;spalte++){
        atomicMax(&tiefen[start+spalte],ortLicht.z);
    }
}
@compute @workgroup_size(64)
fn horizont(@builtin(global_invocation_id) id:vec3u){
    let breite=u32(bild.gebiet.w);
    if(id.x>=breite){return;}
    var grenze=0.;
    let abfall=1000.*bild.gebiet.z*max(0.,bild.licht.z);
    for(var ort=id.x;ort<breite*breite;ort+=breite){
        grenze=max(f32(atomicLoad(&tiefen[ort])),grenze-abfall);
        atomicStore(&tiefen[ort],u32(grenze));
    }
}
@compute @workgroup_size(256)
fn messen(@builtin(global_invocation_id) id:vec3u){
    if(id.x>=arrayLength(&punkte)){return;}
    let ort=projektion(position(punkte[id.x]));
    let vorne=atomicLoad(&tiefen[ort.y*u32(bild.gebiet.w)+ort.x]);
    if(ort.z+425u>=vorne && bild.licht.z>0.){
        stunden[id.x]+=vec2f(bild.licht.w,bitcast<f32>(bild.optionen.z));
    }
}
fn punktgroesse(tiefe:f32)->f32 {
    let massstab=bild.pixel.z/max(tiefe,.005);
    let nah=1.+.72*smoothstep(5.,16.,massstab);
    return clamp(1.+.32*bild.lod.z*nah*pow(massstab,.7),1.2,18.)*tiefe;
}
@compute @workgroup_size(256)
fn auslesen(@builtin(global_invocation_id) id:vec3u){
    if(id.x>=arrayLength(&punkte)){return;}
    let ort=position(punkte[id.x]);
    if(!sichtbar(ort)){return;}
    let clip=bild.kamera*vec4f(ort.xyz,1.);
    if(clip.z<0. || clip.z>clip.w){return;}
    if(befehl.start!=0u && bild.lod.x>0. && f32(id.x)*clip.w*clip.w>=bild.lod.x){return;}
    let rand=bild.pixel.xy*punktgroesse(clip.w);
    if(any(abs(clip.xy)>vec2f(clip.w)+rand)){return;}
    let mm=i32(round(ort.z*1000.));
    let unten=u32(i32(nullpunkt)-mm);
    let oben=u32(i32(nullpunkt)+mm);
    if(unten>atomicLoad(&grenzen[0])){atomicMax(&grenzen[0],unten);}
    if(oben>atomicLoad(&grenzen[1])){atomicMax(&grenzen[1],oben);}
    liste[atomicAdd(&befehl.anzahl,1u)]=id.x;
}
fn bildpixel(ort:vec2f,seite:u32)->vec2i {
    let lokal=vec2i(round(ort*1000.))+vec2i(1739100,1467800);
    let mm=vec2u((lokal%vec2i(100000)+vec2i(100000))%vec2i(100000));
    let pixel=(mm*seite)/100000u;
    return vec2i(i32(pixel.x),i32(seite-1u-pixel.y));
}
struct Ausgabe { @builtin(position) ort:vec4f, @location(0) farbe:vec3f }
fn hervorheben(aus:Ausgabe,ort:vec4f)->Ausgabe {
    if(bild.optionen.x!=0u && ort.w==6.){
        let seite=textureDimensions(monumente).x;
        if(seite>1u && textureLoad(monumente,bildpixel(ort.xy,seite),0).r!=0u){
            return Ausgabe(aus.ort,mix(aus.farbe,vec3f(1.,.68,.08),.45));
        }
    }
    return aus;
}
@vertex fn zeichnen(@builtin(vertex_index) ecke:u32,
    @location(0) nummer:u32)->Ausgabe {
    let ort=position(punkte[nummer]);
    let modus=bild.optionen.y & 3u;
    let palette=bild.optionen.y >> 2u;
    var aus:Ausgabe;
    let fein=ecke<4u;
    let delta=vec2f(f32(ecke&1u),f32((ecke>>1u)&1u))*2.-1.;
    aus.ort=bild.kamera*vec4f(ort.xyz,1.);
    let groesse=punktgroesse(aus.ort.w);
    aus.ort=aus.ort+vec4f(delta*groesse*bild.pixel.xy,0.,0.);
    var farben=array<vec3f,7>(vec3f(.22,.25,.55),vec3f(.19,.46,.76),vec3f(.13,.74,.72),vec3f(.71,.87,.46),vec3f(1.,.88,.38),vec3f(1.,.53,.33),vec3f(.99,.31,.49));
    let unten=f32(nullpunkt)-f32(skalaHoehe.x);
    let oben=f32(skalaHoehe.y)-f32(nullpunkt);
    let mitte=(unten+oben)*0.5;
    let wert=clamp(3.+6.*(ort.z*1000.-mitte)/max(1000.,oben-unten),0.,5.999);
    aus.farbe=mix(farben[u32(wert)],farben[u32(wert)+1u],fract(wert));
    if(palette==2u){
        let grund=mix(vec3f(.46,.35,.26),vec3f(.88,.69,.40),wert/6.);
        aus.farbe=select(grund,grund+vec3f(.07,.05,.03),ort.w==6.);
    }else if(palette==1u){
        let seite=textureDimensions(luftbild).x;
        if(seite>1u){
            aus.farbe=textureLoad(luftbild,bildpixel(ort.xy,seite),0).rgb;
        }
    }
    if(modus==0u || bild.lod.y>0.){return hervorheben(aus,ort);}
    if(!fein){
        aus.farbe=mix(aus.farbe,vec3f(.32),.64);
        return hervorheben(aus,ort);
    }
    let dauer=select(ergebnis[nummer].x,ergebnis[nummer].y,modus==3u);
    if(modus==1u){
        let sonne=vec3f(1.,.89,.68);
        aus.farbe=select(aus.farbe*vec3f(.35,.44,.6),mix(aus.farbe,sonne,.16),dauer>0.);
    }else{
        var skala=array<vec3f,5>(vec3f(.16,.28,.68),vec3f(.16,.73,.82),vec3f(1.,.89,.38),vec3f(1.,.51,.24),vec3f(.85,.15,.26));
        let anteil=clamp(4.*dauer/max(.0001,bild.pixel.w),0.,3.9999);
        let analyse=mix(skala[u32(anteil)],skala[u32(anteil)+1u],fract(anteil));
        aus.farbe=mix(aus.farbe,analyse,.68);
    }
    return hervorheben(aus,ort);
}
@fragment fn farbe(eingabe:Ausgabe)->@location(0) vec4f {return vec4f(eingabe.farbe,1.);}