let verbindung;

function oeffnen() {
    return verbindung ??= new Promise((fertig, fehler) => {
        const anfrage = indexedDB.open('sunmap-v1', 1);
        anfrage.onupgradeneeded = () => anfrage.result.createObjectStore('daten');
        anfrage.onsuccess = () => fertig(anfrage.result);
        anfrage.onerror = () => fehler(anfrage.error);
    });
}

export async function kachelindex() {
    const bank = await oeffnen();
    return new Promise((fertig, fehler) => {
        const anfrage = bank.transaction('daten').objectStore('daten').getAllKeys();
        anfrage.onsuccess = () => {
            const keys = new Set(anfrage.result);
            const lokal = new Set(anfrage.result.filter(key => /^\d+_\d+$/.test(key)));
            const ohneBild = new Set([...lokal].filter(id => [0,1,2,3].some(nummer => !keys.has(`${id}/dop/${nummer}`))));
            fertig({lokal,ohneBild});
        };
        anfrage.onerror = () => fehler(anfrage.error);
    });
}

export async function lesen(id) {
    const bank = await oeffnen();
    return new Promise((fertig, fehler) => {
        const anfrage = bank.transaction('daten').objectStore('daten').get(id);
        anfrage.onsuccess = () => fertig(anfrage.result);
        anfrage.onerror = () => fehler(anfrage.error);
    });
}

export async function schreiben(eintraege) {
    const bank = await oeffnen();
    return new Promise((fertig, fehler) => {
        const vorgang = bank.transaction('daten', 'readwrite');
        vorgang.oncomplete = () => fertig();
        vorgang.onabort = () => fehler(vorgang.error);
        const daten = vorgang.objectStore('daten');
        for (const [id, wert] of eintraege) {
            if (wert === undefined) daten.delete(id);
            else daten.put(wert, id);
        }
    });
}