import init, { entpacken, sortieren } from './sunmap.js';
import { lesen, schreiben } from './speicher.js';

const basis = 'https://geoservices.bayern.de/services/poly2metalink/';
const melden = (text, prozent, detail = '') => postMessage({text, prozent, detail});
const mb = bytes => `${(bytes / 1e6).toFixed(1)} MB`;

async function abruf(url, body) {
    const adresse = new URL(url);
    if (adresse.protocol !== 'https:' || !['geoservices.bayern.de', 'geodaten.bayern.de'].includes(adresse.hostname)) {
        throw new Error('Unerwartete Downloadadresse des Landesamts.');
    }
    const antwort = await fetch(adresse, {
        method: body ? 'POST' : 'GET', body, signal: AbortSignal.timeout(600000), cache: 'no-store'
    });
    if (!antwort.ok) throw new Error(`Landesamt: HTTP ${antwort.status}`);
    return antwort;
}

async function download(ost, nord, vorschau = false) {
    const links = ost * 1000 + 450, unten = nord * 1000 + 450;
    const rechts = links + 100, oben = unten + 100;
    const polygon = `SRID=25832;POLYGON((${links} ${unten},${rechts} ${unten},${rechts} ${oben},${links} ${oben},${links} ${unten}))`;
    melden('Laserdaten anfragen', 3);
    const info = await (await abruf(basis + 'shortInfo/laser', polygon)).json();
    if (info.tileCount !== 1 || !info.isZippable) throw new Error('Keine einzelne Laserkachel für dieses Gebiet verfügbar.');
    if (vorschau) return info.sizeInBytes;
    const key = `auftrag/${ost}_${nord}`;
    let start = await lesen(key);
    if (!start || start.ablauf < Date.now()) {
        start = await (await abruf(basis + 'zip/start/laser/' + crypto.randomUUID(), polygon)).json();
        await schreiben([[key, {...start, ablauf:Date.now()+600000}]]);
    }
    melden('Bayern erstellt das ZIP', 6, mb(info.sizeInBytes));
    const ende = Date.now() + 300000;
    let status = start;
    let versuche = 0;
    while (status.status === 'RUNNING') {
        if (Date.now() > ende) throw new Error('Das Landesamt benötigt zu lange. Bitte später erneut versuchen.');
        await new Promise(fertig => setTimeout(fertig, 2500));
        try {
            status = await (await abruf(start.url)).json();
            versuche = 0;
        } catch (err) {
            if (++versuche >= 5) {
                await schreiben([[key, null]]);
                throw new Error('Keine gültige Statusmeldung vom Landesamt. Bitte erneut versuchen.');
            }
            melden('ZIP-Status erneut abrufen', 6, `${versuche} / 5`);
        }
    }
    await schreiben([[key, null]]);
    if (status.status !== 'FINISHED_OK') throw new Error('Das Landesamt konnte das ZIP nicht bereitstellen.');
    const antwort = await abruf(status.url);
    const gesamt = Number(antwort.headers.get('Content-Length')) || info.sizeInBytes;
    const strom = antwort.body.getReader();
    const teile = [];
    let bytes = 0, zuletzt = 0;
    for (;;) {
        const {value, done} = await strom.read();
        if (done) break;
        teile.push(value);
        bytes += value.byteLength;
        if (performance.now() - zuletzt > 100) {
            melden('Download', 8 + 42 * Math.min(bytes / gesamt, 1), `${mb(bytes)} / ${mb(gesamt)}`);
            zuletzt = performance.now();
        }
    }
    return new Uint8Array(await new Blob(teile).arrayBuffer());
}

async function laser({id, ost, nord, zielX, zielY}) {
    const vorhanden = await lesen(id);
    if (vorhanden) {
        melden('Aus lokalem Speicher', 88);
        return vorhanden;
    }
    const paket = await download(ost, nord);
    melden('ZIP entpacken', 50);
    await init();
    const eintraege = [];
    let anzahl = 0;
    globalThis.fortschritt = anteil => melden('Messpunkte verarbeiten', 50 + 38 * anteil);
    globalThis.speichere = (index, daten) => {
        anzahl += daten.length / 10;
        eintraege.push([`${id}/${index}`, new Blob([daten])]);
    };
    const hoehe = entpacken(paket, ost, nord, zielX, zielY);
    const meta = {hoehe, anzahl};
    melden('Punktwolke speichern', 87, `${anzahl.toLocaleString('de-DE')} Punkte`);
    eintraege.push([id, meta]);
    await schreiben(eintraege);
    return meta;
}

async function luftbild({id, ost, nord}, nummer) {
    const key = `${id}/dop/${nummer}`;
    if (await lesen(key)) return;
    const links = ost * 1000 + nummer % 2 * 500;
    const unten = nord * 1000 + Math.floor(nummer / 2) * 500;
    const parameter = new URLSearchParams({SERVICE:'WMS', VERSION:'1.3.0', REQUEST:'GetMap',
        LAYERS:'by_dop20c', STYLES:'', CRS:'EPSG:25832', BBOX:[links,unten,links+500,unten+500].join(','),
        WIDTH:2500, HEIGHT:2500, FORMAT:'image/jpeg'});
    const antwort = await abruf('https://geoservices.bayern.de/od/wms/dop/v1/dop20?' + parameter);
    const bild = await antwort.blob();
    if (bild.type !== 'image/jpeg') throw new Error('Luftbild fehlt');
    await schreiben([[key, bild]]);
}

self.onmessage = async ({data}) => {
    try {
        if (data.block) {
            const {block,id,index} = data;
            await init();
            sortieren(block);
            const blob = new Blob([block]);
            await schreiben([[`${id}/${index}`,blob],[`${id}/klein/${index}`,undefined]]);
            postMessage({key:`${id}/${index}`,blob});
            return;
        }
        if (data.vorschau) {
            postMessage({meta:await download(data.ost, data.nord, true)});
            return;
        }
        const meta = await laser(data);
        let bildFehlt = false;
        for (let nummer = 0; nummer < 4; nummer++) {
            melden('Luftbilder', 89 + 2 * nummer, `${nummer + 1} / 4`);
            try { await luftbild(data, nummer); }
            catch (err) { bildFehlt = true; console.warn(err); }
        }
        postMessage({meta:{...meta,bildFehlt}});
    } catch (err) {
        postMessage({key:`${data.id}/${data.index}`,fehler: err.name === 'QuotaExceededError' ? 'Zu wenig freier Browserspeicher.' : err.message});
    }
};