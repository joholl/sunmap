import { kachelindex } from './speicher.js';

const element = selector => document.querySelector(selector);
const utm = 'EPSG:25832';
proj4.defs(utm, '+proj=utm +zone=32 +ellps=GRS80 +units=m +no_defs');
ol.proj.proj4.register(proj4);
const nachKarte = punkt => ol.proj.transform(punkt,utm,'EPSG:3857');
const nachUtm = punkt => ol.proj.transform(punkt,'EPSG:3857',utm);
const start = nachKarte([622000,5367500]);
const ansicht = new ol.View({center:start, zoom:13.6, minZoom:7, maxZoom:20, enableRotation:false,
    extent:ol.proj.transformExtent([8.9,47.16,13.9,50.59],'EPSG:4326','EPSG:3857')});
const strasse = new ol.layer.Tile({source:new ol.source.OSM({
    attributions:'© <a href="https://www.openstreetmap.org/copyright">OpenStreetMap-Mitwirkende</a>'
})});
const foto = new ol.layer.Tile({visible:false,source:new ol.source.TileWMS({
    attributions:'© Bayerische Vermessungsverwaltung · DOP20 · <a href="https://creativecommons.org/licenses/by/4.0/">CC BY 4.0</a>',
    url:'https://geoservices.bayern.de/od/wms/dop/v1/dop20',projection:utm,
    params:{LAYERS:'by_dop20c',FORMAT:'image/jpeg',STYLES:''},crossOrigin:'anonymous'
})});
const raster = new ol.source.Vector();
const auswahl = new Map();
const groessen = new Map();
const symbole = [];
const touchZiele = matchMedia('(pointer:coarse),(max-width:560px)');
let lokal = new Set();
let ohneBild = new Set();
let aktiv, anker, viewer;
let ergaenzen = false;
const rahmen = element('iframe');
const hinweis = element('[role=alert]');
const knopf = element('#laden');
const mitte = ({ost,nord}) => [ost*1000+500,nord*1000+500];
const ausId = id => {
    const [ost,nord] = id.split('_').map(Number);
    return {id,ost,nord};
};
const bei = ([ost,nord]) => ausId(`${Math.floor(ost/1000)}_${Math.floor(nord/1000)}`);
const mb = bytes => `${(bytes/1e6).toLocaleString('de-DE',{maximumFractionDigits:1})} MB`;
const stil = (linie,fuellung,breite) => new ol.style.Style({stroke:new ol.style.Stroke({color:linie,width:breite}),fill:new ol.style.Fill({color:fuellung})});
const normal = stil('#18373480','#ffffff03',1);
const luft = stil('#ffffffe0','#ffffff03',1);
const gespeichert = stil('#087453','#16a57942',2);
const gewaehlt = stil('#b77c00','#ffdc6961',3);
const gitter = new ol.layer.Vector({source:raster,style:feature => {
    const id = feature.getId();
    if (auswahl.has(id)) return gewaehlt;
    if (lokal.has(id)) return gespeichert;
    return foto.getVisible() ? luft : normal;
}});
const karte = new ol.Map({target:'plan',view:ansicht,layers:[strasse,foto,gitter],
    controls:[new ol.control.Attribution({collapsible:false})],
    interactions:ol.interaction.defaults.defaults({doubleClickZoom:false})});

function meldung(text='') {
    hinweis.hidden = !text;
    hinweis.textContent = text;
}

function status() {
    const fehlt = [...auswahl.keys()].filter(id => !lokal.has(id));
    const bilder = [...auswahl.keys()].some(id=>ohneBild.has(id));
    const anzahl = auswahl.size;
    const offen = fehlt.some(id => !groessen.has(id));
    const unklar = fehlt.some(id => groessen.get(id) === null);
    const bytes = fehlt.reduce((summe,id) => summe+(groessen.get(id)||0),0);
    element('#anzahl').textContent = anzahl ? `${anzahl} ${anzahl===1?'Kachel':'Kacheln'} · ${anzahl} km²` : ergaenzen ? 'Gebiet erweitern' : 'Gebiet auswählen';
    element('#menge').textContent = !anzahl ? (ansicht.getZoom()<12?'Für das Raster näher zoomen':`${lokal.size} lokal gespeichert`) :
        !fehlt.length ? (bilder ? 'Laser lokal · Luftbild fehlt' : 'Lokal gespeichert') : offen ? 'Größe wird ermittelt …' : unklar ? 'Größe nicht verfügbar' : `${mb(bytes)} Laserdaten`;
    element('#leeren').hidden = !anzahl;
    element('#lokal').disabled = !lokal.size;
    knopf.disabled = offen || (!anzahl && !viewer);
    knopf.querySelector('span').textContent = fehlt.length ? 'Herunterladen' : bilder ? 'Bilder ergänzen und öffnen' : anzahl ? 'In 3D öffnen' : viewer ? 'Zurück zu 3D' : 'Herunterladen';
    knopf.querySelector('svg').style.display = fehlt.length || (!anzahl && !viewer) ? '' : 'none';
}

function zeichnen() {
    raster.clear();
    for (const symbol of symbole.splice(0)) karte.removeOverlay(symbol);
    const [links,unten,rechts,oben] = ol.proj.transformExtent(ansicht.calculateExtent(karte.getSize()),'EPSG:3857',utm,8);
    const nahansicht = ansicht.getZoom()>=12;
    const ids = new Set([...lokal,...auswahl.keys()]);
    if (nahansicht) {
        for (let ost=Math.floor(links/1000);ost<=rechts/1000;ost++) {
            for (let nord=Math.floor(unten/1000);nord<=oben/1000;nord++) ids.add(`${ost}_${nord}`);
        }
    }
    for (const id of ids) {
        const teil = ausId(id);
        const [ost,nord] = mitte(teil);
        if (ost<links-500 || ost>rechts+500 || nord<unten-500 || nord>oben+500) continue;
        const form = ol.geom.Polygon.fromExtent([ost-500,nord-500,ost+500,nord+500]).transform(utm,'EPSG:3857');
        const feature = new ol.Feature(form);
        feature.setId(id);
        raster.addFeature(feature);
        if (!nahansicht || (ansicht.getZoom()<13 && !lokal.has(id) && !auswahl.has(id))) continue;
        const [pixelX,pixelY] = karte.getPixelFromCoordinate(nachKarte([ost,nord])) ?? [-1,-1];
        const [breite,hoehe] = karte.getSize();
        const rand = touchZiele.matches ? 23 : 17;
        if (pixelX<rand || pixelY<rand || pixelX>breite-rand || pixelY>hoehe-rand) continue;
        const taste = document.createElement('button');
        const direkt = lokal.has(id) && !auswahl.has(id);
        taste.className = lokal.has(id) ? 'kachel geladen' : 'kachel';
        taste.title = `${id} · ${direkt?'In 3D öffnen':auswahl.has(id)?'Auswahl aufheben':groessen.get(id)?mb(groessen.get(id)):'Zum Download auswählen'}`;
        taste.setAttribute('aria-label',taste.title);
        if (!direkt) taste.setAttribute('aria-pressed',String(auswahl.has(id)));
        taste.append(lucide.createElement(auswahl.has(id)?lucide.icons.Check:lokal.has(id)?lucide.icons.Box:lucide.icons.Download));
        taste.onclick = () => direkt ? starten({...teil,zielX:ost,zielY:nord}) : waehlen(teil,mitte(teil));
        const symbol = new ol.Overlay({element:taste,position:nachKarte([ost,nord]),positioning:'center-center'});
        karte.addOverlay(symbol);
        symbole.push(symbol);
    }
    status();
}

function auftrag(teil,vorschau=false,signal) {
    return new Promise((fertig,fehler) => {
        const arbeit = new Worker('./import.js',{type:'module'});
        const abbrechen = () => {
            arbeit.terminate();
            fehler(new DOMException('Abgebrochen','AbortError'));
        };
        signal?.addEventListener('abort',abbrechen,{once:true});
        arbeit.onerror = err => {
            signal?.removeEventListener('abort',abbrechen);
            arbeit.terminate();
            fehler(new Error(err.message || 'Import abgebrochen. Speicher prüfen.'));
        };
        arbeit.onmessage = ({data}) => {
            if (data.text) {
                if (!vorschau) {
                    element('#phase').textContent = `${teil.id} · ${data.text}`;
                    element('#detail').textContent = `${aktiv.schritt} · ${Math.floor(data.prozent)} % ${data.detail}`;
                    element('progress').value = data.prozent;
                }
                return;
            }
            signal?.removeEventListener('abort',abbrechen);
            arbeit.terminate();
            if (data.fehler) fehler(new Error(data.fehler));
            else fertig(data.meta);
        };
        arbeit.postMessage({...teil,vorschau});
    });
}

async function waehlen(teil, [zielX,zielY]) {
    if (aktiv) return;
    meldung();
    const {id} = teil;
    if (auswahl.delete(id)) return zeichnen();
    auswahl.set(id,{...teil,zielX,zielY});
    zeichnen();
    if (lokal.has(id) || groessen.get(id)) return;
    try { groessen.set(id,await auftrag(teil,true)); }
    catch { groessen.set(id,null); }
    status();
}

function kilometer() {
    return Int32Array.from([...lokal].flatMap(id => {
        const {ost,nord} = ausId(id);
        return [ost-anker.ost,nord-anker.nord];
    }));
}

function anzeigen(drei) {
    for (const teil of document.querySelectorAll('#plan,header,aside,section')) teil.inert=drei;
    rahmen.hidden = !drei;
    rahmen.style.visibility = '';
    element('nav').hidden = !drei;
    if (drei) rahmen.contentWindow.focus();
    else element('#plan').focus();
}

async function oeffnen(fokus,signal) {
    signal.throwIfAborted();
    if (viewer && ergaenzen) {
        viewer.erweitern(kilometer());
        anzeigen(true);
        return;
    }
    const {zielX,zielY} = fokus;
    anker = fokus;
    const [lon,lat] = proj4(utm,'EPSG:4326',[zielX,zielY]);
    viewer = null;
    ergaenzen = false;
    const geladen = new Promise((fertig,fehler) => {
        rahmen.onload = () => {
            if (rahmen.contentWindow.location.href === 'about:blank') return;
            if (typeof rahmen.contentWindow.starten !== 'function') {
                fehler(new Error('3D-Ansicht konnte nicht geladen werden. Bitte Seite neu laden.'));
                return;
            }
            fertig();
        };
        rahmen.onerror = () => fehler(new Error('3D-Ansicht nicht erreichbar.'));
    });
    const abbruch = new Promise((_,fehler) => signal.addEventListener('abort',()=>{
        rahmen.src='about:blank';
        fehler(signal.reason);
    },{once:true}));
    rahmen.src = './viewer.html?v=monumente1';
    try {
        await Promise.race([geladen,abbruch]);
        signal.throwIfAborted();
        rahmen.style.visibility='hidden';
        rahmen.hidden = false;
        viewer = await Promise.race([rahmen.contentWindow.starten({...fokus,lat,lon,kilometer:kilometer()}),abbruch]);
        signal.throwIfAborted();
        anzeigen(true);
    } finally {
        rahmen.onload = rahmen.onerror = null;
    }
}

function ende() {
    aktiv = null;
    element('#fortschritt').hidden = true;
    element('#auswahl').hidden = false;
    zeichnen();
}

async function starten(direkt) {
    if (aktiv) return;
    const teile = direkt ? [direkt] : [...auswahl.values()];
    if (!teile.length) return anzeigen(true);
    meldung();
    aktiv = new AbortController();
    const {signal} = aktiv;
    element('#auswahl').hidden = !direkt;
    element('#fortschritt').hidden = Boolean(direkt);
    element('#phase').textContent = '3D-Ansicht vorbereiten';
    element('#detail').textContent = '';
    element('progress').value = 0;
    try {
        const adapter = await navigator.gpu?.requestAdapter();
        signal.throwIfAborted();
        if (!adapter) throw new Error('WebGPU ist nicht verfügbar. Bitte Hardwarebeschleunigung prüfen.');
        const downloads = direkt ? [] : teile.filter(teil=>!lokal.has(teil.id)||ohneBild.has(teil.id));
        for (const [index,teil] of downloads.entries()) {
            aktiv.schritt = `${index+1} / ${downloads.length}`;
            const meta=await auftrag(teil,false,signal);
            lokal.add(teil.id);
            if (meta.bildFehlt) ohneBild.add(teil.id);
            else ohneBild.delete(teil.id);
        }
        element('#phase').textContent = '3D-Ansicht vorbereiten';
        element('#detail').textContent = '';
        element('progress').removeAttribute('value');
        if (direkt) ergaenzen = false;
        await oeffnen(teile[0],signal);
        auswahl.clear();
    } catch (err) {
        anzeigen(false);
        if (err.name !== 'AbortError') meldung(err.message || '3D-Ansicht konnte nicht geöffnet werden.');
    } finally {
        if (signal.aborted) {
            try { ({lokal,ohneBild}=await kachelindex()); }
            catch { meldung('Browserspeicher nicht verfügbar.'); }
        }
        ende();
    }
}
knopf.onclick = () => starten();
element('#logo, header strong').onclick = () => location.reload();
element('#abbruch').onclick = () => aktiv?.abort();
element('#leeren').onclick = () => {auswahl.clear();meldung();zeichnen();};
function zurKarte(erweitern) {
    if (!viewer) return;
    ergaenzen = erweitern;
    const [ost,nord] = viewer.mitte();
    ansicht.setCenter(nachKarte([anker.ost*1000+ost,anker.nord*1000+nord]));
    ansicht.setZoom(14);
    anzeigen(false);
    zeichnen();
}
element('#wechsel').onclick = () => zurKarte(false);
element('#ergaenzen').onclick = () => zurKarte(true);
element('#plus').onclick = () => ansicht.adjustZoom(1);
element('#minus').onclick = () => ansicht.adjustZoom(-1);
element('#heim').onclick = () => ansicht.animate({center:start,zoom:13.6,duration:300});
let position = 0;
element('#lokal').onclick = () => ansicht.animate({center:nachKarte(mitte(ausId([...lokal][position++%lokal.size]))),zoom:14,duration:300});
for (const name of ['strasse','foto']) {
    element('#'+name).onclick = () => {
        foto.setVisible(name==='foto');
        strasse.setVisible(name==='strasse');
        for (const taste of document.querySelectorAll('#strasse,#foto')) taste.setAttribute('aria-pressed',String(taste.id===name));
        gitter.changed();
    };
}
karte.on('singleclick',event => {
    if (ansicht.getZoom()<12) return ansicht.animate({center:event.coordinate,zoom:13.6,duration:300});
    const punkt = nachUtm(event.coordinate);
    waehlen(bei(punkt),punkt);
});
karte.on('moveend',zeichnen);
lucide.createIcons();
kachelindex().then(index=>{({lokal,ohneBild}=index);zeichnen();}).catch(()=>meldung('Browserspeicher nicht verfügbar.'));