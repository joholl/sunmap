const dienst = 'https://geoservices.bayern.de/od/wms/gdi/v1/denkmal';
const layer = 'einzeldenkmalO';
const seite = 200;
const breite = 10 * seite;

export function monumente(ost, nord, zeichnen) {
    const kacheln = new Map();
    const masken = new Map();
    const updates = new Map();
    let laeuft = 0;
    let treffer;

    function url(kachel, abfrage) {
        const links = (ost + kachel.ost) * 1000;
        const unten = (nord + kachel.nord) * 1000;
        const parameter = new URLSearchParams({
            SERVICE:'WMS', VERSION:'1.3.0', LAYERS:layer, STYLES:'', CRS:'EPSG:25832',
            BBOX:[links,unten,links+1000,unten+1000].join(','), WIDTH:breite, HEIGHT:breite,
            FORMAT:'image/png', TRANSPARENT:'TRUE', ...abfrage
        });
        return `${dienst}?${parameter}`;
    }

    async function laden(kachel) {
        kachel.abbruch = new AbortController();
        laeuft++;
        const {signal} = kachel.abbruch;
        try {
            const antwort = await fetch(url(kachel,{REQUEST:'GetMap'}), {signal:AbortSignal.any([signal,AbortSignal.timeout(15000)])});
            if (!antwort.ok) throw new Error(antwort.statusText);
            const bild = await createImageBitmap(await antwort.blob());
            const flaeche = new OffscreenCanvas(breite,breite);
            const kontext = flaeche.getContext('2d',{willReadFrequently:true});
            kontext.drawImage(bild,0,0);
            bild.close();
            if (signal.aborted) return;
            for (let zeile=0;zeile<10;zeile++) {
                for (let spalte=0;spalte<10;spalte++) {
                    const rgba = kontext.getImageData(spalte*seite,(9-zeile)*seite,seite,seite).data;
                    let maske;
                    for (let pixel=0;pixel<seite*seite;pixel++) {
                        if (!rgba[pixel*4+3]) continue;
                        maske ??= new Uint8Array(seite*seite);
                        maske[pixel] = 1;
                    }
                    if (!maske) continue;
                    const id = (((kachel.nord*10+zeile)<<16) | ((kachel.ost*10+spalte)&65535))>>>0;
                    kachel.ids.push(id);
                    masken.set(id,{maske,kachel,spalte,zeile});
                    updates.set(id,maske);
                }
            }
            flaeche.width = 0;
        } catch {
            if (!signal.aborted) kachel.fehler = true;
        } finally {
            laeuft--;
            weiter();
            zeichnen();
        }
    }

    function weiter() {
        for (const kachel of kacheln.values()) {
            if (laeuft >= 2) break;
            if (!kachel.abbruch) laden(kachel);
        }
    }

    globalThis.denkmalGebiet = ids => {
        const sichtbar = new Set();
        for (const id of ids) {
            const ost = Math.floor(((id<<16)>>16)/10);
            const nord = Math.floor((id>>16)/10);
            const key = `${ost}/${nord}`;
            sichtbar.add(key);
            if (!kacheln.has(key)) kacheln.set(key,{ost,nord,ids:[]});
        }
        for (const [key,kachel] of kacheln) {
            if (sichtbar.has(key)) continue;
            kachel.abbruch?.abort();
            kacheln.delete(key);
            for (const id of kachel.ids) {
                masken.delete(id);
                updates.set(id,new Uint8Array());
            }
        }
        weiter();
    };
    globalThis.denkmalMasken = () => {
        const daten = [...updates].flat();
        updates.clear();
        return daten;
    };
    globalThis.denkmalStatus = () => {
        if (laeuft) return 'Lade Monumente …';
        if ([...kacheln.values()].some(kachel=>kachel.fehler)) return 'Monumente unvollständig · zum Wiederholen aus- und einschalten';
        return masken.size ? '' : 'Keine Monumente im geladenen Gebiet';
    };

    async function beschreibung(ort) {
        const {signal} = ort.abbruch;
        try {
            const antwort = await fetch(url(ort.kachel,{
                REQUEST:'GetFeatureInfo', QUERY_LAYERS:layer, INFO_FORMAT:'application/vnd.ogc.gml',
                I:ort.spalte, J:ort.zeile
            }), {signal:AbortSignal.any([signal,AbortSignal.timeout(10000)])});
            if (!antwort.ok) throw new Error(antwort.statusText);
            const xml = new DOMParser().parseFromString(await antwort.text(),'application/xml');
            const wert = name => xml.querySelector(name)?.textContent.trim();
            if (!wert('aktennummer')) throw new Error('Kein Eintrag');
            ort.text = [wert('tradobjbez') || wert('funktion') || 'Baudenkmal',wert('adresse'),
                wert('beschreibung'),wert('aktennummer')].filter(Boolean).join('\n');
            const grenzen = xml.getElementsByTagNameNS('*','coordinates')[0]?.textContent.trim().split(/[\s,]+/).map(Number);
            if (grenzen?.length === 4) ort.grenzen = grenzen;
        } catch {
            ort.text = 'Denkmalinformationen nicht verfügbar';
        }
        if (!signal.aborted) zeichnen();
    }

    globalThis.denkmalInfo = (id, rechts, hoch) => {
        const block = masken.get(id);
        const spalte = Math.floor(rechts/500);
        const zeile = seite-1-Math.floor(hoch/500);
        const aktiv = block?.maske[zeile*seite+spalte];
        if (aktiv) {
            const horizontal = block.spalte*seite+spalte;
            const vertikal = (9-block.zeile)*seite+zeile;
            const [west,sued,ostrand,nordrand] = treffer?.grenzen ?? [];
            const meterOst = (ost+block.kachel.ost)*1000+horizontal/2;
            const meterNord = (nord+block.kachel.nord+1)*1000-vertikal/2;
            if (treffer?.kachel === block.kachel && ((treffer.spalte === horizontal && treffer.zeile === vertikal) ||
                (meterOst>=west && meterOst<=ostrand && meterNord>=sued && meterNord<=nordrand))) return treffer.text;
            treffer?.abbruch.abort();
            clearTimeout(treffer?.timer);
            const ort = {kachel:block.kachel,spalte:horizontal,zeile:vertikal,abbruch:new AbortController(),text:'Lade Denkmalinformationen …'};
            treffer = ort;
            ort.timer = setTimeout(()=>beschreibung(ort),220);
            return ort.text;
        }
        clearTimeout(treffer?.timer);
        treffer?.abbruch.abort();
        treffer = undefined;
        return '';
    };
}