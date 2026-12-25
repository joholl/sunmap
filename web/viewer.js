import init, { anzeigen, erweitern, mitte } from './sunmap.js';
import { lesen } from './speicher.js';

const bilder = new Map();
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

async function luftbild(key) {
    const blob = await lesen(key);
    return blob && createImageBitmap(blob).catch(() => null);
}

async function ausschnitt(id,index) {
    const spalte = index % 10, zeile = Math.floor(index / 10);
    const key = `${id}/dop/${Math.floor(spalte/5)+2*Math.floor(zeile/5)}`;
    const quelle = bilder.get(key) ?? luftbild(key);
    bilder.delete(key);
    bilder.set(key,quelle);
    if (bilder.size > 6) {
        const alt = bilder.keys().next().value;
        bilder.get(alt).then(bild => bild?.close());
        bilder.delete(alt);
    }
    const bild = await quelle;
    if (!bild) {
        if (bilder.get(key) === quelle) bilder.delete(key);
        return null;
    }
    kontext.drawImage(bild, spalte%5*500, (4-zeile%5)*500,500,500,0,0,500,500);
    return kontext.getImageData(0,0,500,500).data;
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
    globalThis.lese_teil = async (deltaOst,deltaNord,index,anzahl,start=0,mitBild=true) => {
        const id = `${ost+deltaOst}_${nord+deltaNord}`;
        return Promise.all([punktdaten(id,index,anzahl,start),mitBild ? ausschnitt(id,index) : null]);
    };
    await init();
    erweitern(kilometer);
    await anzeigen(document.querySelector('#karte'),`UTM 32 · ${ost} / ${nord}`,lat,lon,hoehe,zielX-ost*1000,zielY-nord*1000);
    return {erweitern, mitte};
}

window.starten = starten;