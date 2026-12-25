import { lesen } from './speicher.js';

const version = new URL(import.meta.url).search || '?v=monumente1';

function monumenteVorbereiten(ost,nord,zeichnen) {
    let gebiet, laedt = false, status = '';
    globalThis.denkmalMasken = () => [];
    globalThis.denkmalInfo = () => '';
    globalThis.denkmalStatus = () => status;
    globalThis.denkmalGebiet = ids => {
        gebiet = ids.slice();
        if (!gebiet.length || laedt) return;
        laedt = true;
        status = 'Lade Monumente …';
        import('./monumente.js' + version).then(({monumente}) => {
            monumente(ost,nord,zeichnen);
            globalThis.denkmalGebiet(gebiet);
        }).catch(() => {
            status = 'Monumente nicht verfügbar. Bitte Seite neu laden.';
            zeichnen();
        });
    };
}

const bilder = new Map();
let bildBytes = 0;
const groberZeiger = matchMedia('(pointer: coarse)');
globalThis.touchgeraet = () => groberZeiger.matches;
globalThis.neu_laden = () => window.parent.location.reload();
const flaeche = document.createElement('canvas');
flaeche.width = flaeche.height = 500;
const kontext = flaeche.getContext('2d', {willReadFrequently:true});
let migration;
const laufend = new Map();

async function punktdaten(id,index,anzahl,start=0) {
    const key = `${id}/${index}`;
    let blob = await lesen(key);
    if (!blob) throw new Error('Unvollständiger Speicher');
    if (!(blob instanceof Blob)) {
        if (!laufend.has(key)) {
            migration ??= new Worker('./import.js',{type:'module'});
            const worker = migration;
            const auftrag = new Promise((fertig,fehler) => {
                const empfang = ({data}) => {
                    if (data.key !== key) return;
                    worker.removeEventListener('message',empfang);
                    worker.removeEventListener('error',abbruch);
                    if (data.fehler) fehler(new Error(data.fehler));
                    else fertig(data.blob);
                };
                const abbruch = () => fehler(new Error('Cache-Umstellung fehlgeschlagen'));
                worker.addEventListener('message',empfang);
                worker.addEventListener('error',abbruch);
                worker.postMessage({id,index,block:blob},[blob.buffer]);
            });
            laufend.set(key,auftrag.finally(()=>laufend.delete(key)));
        }
        blob = await laufend.get(key);
    }
    return new Uint8Array(await blob.slice(start*10,anzahl*10).arrayBuffer());
}

async function luftbild(key,seite) {
    const blob = await lesen(key);
    const optionen = seite === 500 ? {} : {resizeWidth:5*seite,resizeHeight:5*seite,resizeQuality:'low'};
    return blob && createImageBitmap(blob,optionen).catch(() => null);
}

async function ausschnitt(id,index,seite) {
    const spalte = index % 10, zeile = Math.floor(index / 10);
    const pfad = `${id}/dop/${Math.floor(spalte/5)+2*Math.floor(zeile/5)}`;
    const key = `${pfad}/${seite}`;
    const bytes = (5*seite)**2*4;
    const quelle = bilder.get(key) ?? {bitmap:luftbild(pfad,seite),bytes};
    if (!bilder.has(key)) bildBytes += bytes;
    bilder.delete(key);
    bilder.set(key,quelle);
    const limit = groberZeiger.matches ? 50000000 : 150000000;
    while (bildBytes > limit) {
        const alt = bilder.keys().next().value;
        const eintrag = bilder.get(alt);
        bildBytes -= eintrag.bytes;
        eintrag.bitmap.then(bild => bild?.close());
        bilder.delete(alt);
    }
    const bild = await quelle.bitmap;
    if (!bild) {
        if (bilder.get(key) === quelle) {
            bilder.delete(key);
            bildBytes -= bytes;
        }
        return null;
    }
    const quelleSeite = bild.width / 5;
    kontext.drawImage(bild, spalte%5*quelleSeite, (4-zeile%5)*quelleSeite,quelleSeite,quelleSeite,0,0,seite,seite);
    return kontext.getImageData(0,0,seite,seite).data;
}

async function boden(bezug,zielX,zielY) {
    const ost = Math.round((zielX%1000)*1000);
    const nord = Math.round((zielY%1000)*1000);
    const index = Math.min(9,Math.floor(ost/100000)) + 10*Math.min(9,Math.floor(nord/100000));
    const daten = await punktdaten(bezug,index,4096);
    const wert = offset => (daten[offset] | daten[offset+1]<<8 | daten[offset+2]<<16) << 8 >> 8;
    let hoehe, distanz = Infinity;
    for (let offset=0;offset<daten.length;offset+=10) {
        if (daten[offset+9]!==2) continue;
        const abstand = (wert(offset)-ost)**2+(wert(offset+3)-nord)**2;
        if (abstand<distanz) {
            distanz = abstand;
            hoehe = Math.round(wert(offset+6)/1000);
        }
    }
    return hoehe ?? (await lesen(bezug)).hoehe;
}

export async function starten({id:bezug,ost,nord,lat,lon,zielX,zielY,kilometer}) {
    const hoehe = await boden(bezug,zielX,zielY);
    globalThis.lese_teil = async (deltaOst,deltaNord,index,anzahl,start=0,bildseite=500) => {
        const id = `${ost+deltaOst}_${nord+deltaNord}`;
        const punkte = start === anzahl ? new Uint8Array() : punktdaten(id,index,anzahl,start);
        return Promise.all([punkte,bildseite ? ausschnitt(id,index,bildseite) : null]);
    };
    const {default:init, anzeigen, erweitern, mitte, neu_zeichnen} = await import('./sunmap.js' + version);
    await init({module_or_path:new URL('./sunmap_bg.wasm' + version,import.meta.url)});
    monumenteVorbereiten(ost,nord,neu_zeichnen);
    erweitern(kilometer);
    await anzeigen(document.querySelector('#karte'),`UTM 32 · ${ost} / ${nord}`,lat,lon,hoehe,zielX-ost*1000,zielY-nord*1000);
    return {erweitern, mitte};
}

window.starten ??= starten;
