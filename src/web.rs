use crate::daten::{self, Ausschnitt, Kachel, Wolke};
use futures_util::{stream, StreamExt};
use std::io::{Cursor, Read};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
    sync::{Arc, OnceLock},
};
use wasm_bindgen::prelude::*;

static ORT: OnceLock<(String, glam::Vec3)> = OnceLock::new();
static KONTEXT: OnceLock<egui::Context> = OnceLock::new();
thread_local! {
    static GEBIET: RefCell<Vec<[i32;2]>> = RefCell::default();
    static GRENZEN: Cell<[f32;4]> = const {Cell::new([0.;4])};
    static NEU: Cell<bool> = const { Cell::new(false) };
    static BILDER_PRUEFEN: Cell<bool> = const { Cell::new(false) };
    static LAEDT: Cell<bool> = const { Cell::new(false) };
    static MITTE: Cell<[f32;2]> = const { Cell::new([0.;2]) };
}

#[wasm_bindgen]
pub fn erweitern(kilometer: &[i32]) {
    BILDER_PRUEFEN.set(true);
    let neu: Vec<_> = kilometer
        .chunks_exact(2)
        .map(|paar| [paar[0], paar[1]])
        .collect();
    if GEBIET.with_borrow(|alt| *alt != neu) {
        let mut rand = [
            f32::INFINITY,
            f32::INFINITY,
            f32::NEG_INFINITY,
            f32::NEG_INFINITY,
        ];
        for &[ost, nord] in &neu {
            let [links, unten] = ursprung(ost, nord).map(|mm| mm as f32 / 1000.);
            rand = [
                rand[0].min(links),
                rand[1].min(unten),
                rand[2].max(links + 1000.),
                rand[3].max(unten + 1000.),
            ];
        }
        GRENZEN.set(rand);
        GEBIET.replace(neu);
    }
    NEU.set(true);
    if let Some(ctx) = KONTEXT.get() {
        ctx.request_repaint();
    }
}

pub fn aktualisieren(ziel: glam::Vec3) -> bool {
    let [west, sued] = daten::ecke(0);
    MITTE.set([ziel.x - west, ziel.y - sued]);
    NEU.replace(false)
}

#[wasm_bindgen]
pub fn mitte() -> Vec<f32> {
    MITTE.get().to_vec()
}

fn ursprung(ost: i32, nord: i32) -> [i32; 2] {
    [daten::WEST + ost * 1000000, daten::SUED + nord * 1000000]
}

pub fn raster(id: usize) -> [i32; 2] {
    [id as i16 as i32, (id >> 16) as i16 as i32]
}

pub fn bloecke([west, sued, ost, nord]: [i32; 4]) -> Vec<usize> {
    let mut ids = vec![];
    GEBIET.with_borrow(|gebiet| {
        for &[spalte, zeile] in gebiet {
            let links = spalte * 10;
            let unten = zeile * 10;
            for reihe in unten.max(sued * 2)..=(unten + 9).min(nord * 2 + 1) {
                for feld in links.max(west * 2)..=(links + 9).min(ost * 2 + 1) {
                    ids.push((feld as u16 as usize) | ((reihe as u16 as usize) << 16));
                }
            }
        }
    });
    ids.sort_unstable();
    ids
}

pub fn grenzen() -> [f32; 4] {
    GRENZEN.get()
}
pub fn titel() -> &'static str {
    &ORT.get().unwrap().0
}
pub fn ziel() -> glam::Vec3 {
    ORT.get().unwrap().1
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub async fn anzeigen(
    canvas: web_sys::HtmlCanvasElement,
    name: String,
    lat: f64,
    lon: f64,
    hoehe: f32,
    ost: f32,
    nord: f32,
) -> Result<(), JsValue> {
    let korrektur = ((lon - 9.).to_radians().tan() * lat.to_radians().sin())
        .atan()
        .to_degrees();
    crate::sonne::STANDORT
        .set(crate::sonne::Standort {
            lat,
            lon,
            nord: korrektur,
            hoehe,
        })
        .map_err(|_| fehler("Standort bereits geladen"))?;
    let [west, sued] = daten::ecke(0);
    let _ = ORT.set((name, glam::Vec3::new(ost + west, nord + sued, 0.)));
    let runner = eframe::WebRunner::new();
    let optionen = eframe::WebOptions {
        depth_buffer: 32,
        ..Default::default()
    };
    runner
        .start(
            canvas,
            optionen,
            Box::new(|cc| Ok(Box::new(crate::Sunmap::neu(cc)))),
        )
        .await?;
    Ok(())
}

#[derive(Clone)]
pub struct Lader {
    naechster: Rc<RefCell<Option<Ausschnitt>>>,
    aktiv: Rc<Cell<bool>>,
    cache: Rc<RefCell<HashMap<usize, (usize, Kachel)>>>,
    pub ausgabe: Rc<Cell<Option<Arc<Wolke>>>>,
    ctx: egui::Context,
}
pub fn starten(ctx: egui::Context) -> Lader {
    let _ = KONTEXT.set(ctx.clone());
    Lader {
        naechster: Default::default(),
        aktiv: Default::default(),
        cache: Default::default(),
        ausgabe: Default::default(),
        ctx,
    }
}

pub fn laedt() -> bool {
    LAEDT.get()
}

#[wasm_bindgen]
pub fn neu_zeichnen() {
    if let Some(ctx) = KONTEXT.get() {
        ctx.request_repaint();
    }
}

pub fn denkmal_info(messung: Option<&crate::messung::Messung>) -> String {
    let Some((id, ort)) = messung.and_then(|wert| wert.gebaeude) else {
        return denkmal_treffer(-1., 0, 0);
    };
    let [ost, nord] = [ort.x, ort.y].map(|wert| (wert * 1000.).round() as i32);
    denkmal_treffer(
        id as f64,
        (ost - daten::WEST).rem_euclid(100000),
        (nord - daten::SUED).rem_euclid(100000),
    )
}

impl Lader {
    fn zeigen(&self, plan: &[(usize, usize)], meldung: &str) {
        let cache = self.cache.borrow();
        let teile = plan
            .iter()
            .filter_map(|(id, _)| cache.get(id).map(|(_, teil)| teil.clone()))
            .collect();
        let wolke = daten::abschliessen(plan, teile, meldung.to_owned());
        self.ausgabe.set(Some(wolke));
        self.ctx.request_repaint();
    }

    async fn laden(&self, id: usize, anzahl: usize, seite: usize) -> Result<Kachel, JsValue> {
        let bisher = self.cache.borrow().get(&id).cloned();
        let nur_bild = bisher.as_ref().is_some_and(|(ziel, _)| *ziel == anzahl);
        let alt = bisher.map(|(_, teil)| teil);
        let [spalte, zeile] = raster(id);
        let [km_ost, km_nord] = [spalte, zeile].map(|wert| wert.div_euclid(10));
        let index = (spalte.rem_euclid(10) + 10 * zeile.rem_euclid(10)) as usize;
        let luftbild = alt
            .as_ref()
            .and_then(|teil| teil.luftbild.clone())
            .filter(|bild| bild.len() == seite * seite * 4);
        let start = alt.as_ref().map_or(0, |teil| teil.punkte.len());
        let antwort = lese_teil(
            km_ost,
            km_nord,
            index,
            if nur_bild { start } else { anzahl },
            start,
            if luftbild.is_none() { seite } else { 0 },
        )
        .await?;
        let daten = antwort
            .get(0)
            .unchecked_into::<js_sys::Uint8Array>()
            .to_vec();
        if !daten.len().is_multiple_of(10) {
            return Err(fehler("Unvollständiger Messpunkt im Cache"));
        }
        let luftbild = luftbild.or_else(|| {
            let bild = antwort.get(1);
            if bild.is_null() {
                return None;
            }
            let bild = bild.unchecked_into::<js_sys::Uint8Array>();
            (bild.length() as usize == seite * seite * 4).then(|| Arc::new(bild.to_vec()))
        });
        if daten.is_empty() {
            if let Some(mut teil) = alt {
                teil.luftbild = luftbild;
                if !nur_bild {
                    teil.fein = anzahl == usize::MAX;
                }
                return Ok(teil);
            }
        }
        let mut punkte = Vec::with_capacity(start + daten.len() / 10);
        if let Some(teil) = alt {
            punkte.extend_from_slice(&teil.punkte[..start]);
        }
        let hoehe = (crate::sonne::standort().hoehe * 1000.) as i32;
        let [links, unten] = ursprung(km_ost, km_nord);
        punkte.extend(daten.chunks_exact(10).map(|punkt| {
            let zahl = |start: usize| {
                i32::from_le_bytes([0, punkt[start], punkt[start + 1], punkt[start + 2]]) >> 8
            };
            let code = ((zahl(6) - hoehe) * 32 + i32::from(punkt[9])) as f32;
            [
                (zahl(0) + links) as f32 / 1000.,
                (zahl(3) + unten) as f32 / 1000.,
                code,
            ]
        }));
        Ok(Kachel {
            id,
            fein: anzahl == usize::MAX,
            punkte: Arc::new(punkte),
            luftbild,
        })
    }

    pub fn anfordern(&self, wunsch: Ausschnitt) {
        LAEDT.set(wunsch.ids.is_empty());
        self.naechster.replace(Some(wunsch));
        if self.aktiv.replace(true) {
            return;
        }
        let lader = self.clone();
        wasm_bindgen_futures::spawn_local(async move {
            while let Some(wunsch) = lader.naechster.replace(None) {
                lader.ausfuehren(wunsch).await;
            }
            lader.aktiv.set(false);
            LAEDT.set(false);
        });
    }

    async fn ausfuehren(&self, wunsch: Ausschnitt) {
        let karte = wunsch.ids.is_empty();
        let mut meldung = String::new();
        let mut plan = wunsch.plan();
        if karte {
            let ziel = glam::Vec2::from(MITTE.get()) + glam::Vec2::from(daten::ecke(0));
            plan.sort_by_cached_key(|&(id, _)| {
                let mitte = glam::Vec2::from(daten::ecke(id)) + glam::Vec2::splat(50.);
                mitte.distance_squared(ziel).to_bits()
            });
        }
        let aktiv: HashMap<_, _> = plan.iter().copied().collect();
        let mobil = touchgeraet();
        let bildseite = |ziel| {
            if ziel <= 4096 || (mobil && ziel <= 16384) {
                125
            } else if ziel <= 16384 || (mobil && ziel <= 65536) {
                250
            } else {
                500
            }
        };
        let bilder_pruefen = BILDER_PRUEFEN.replace(false);
        self.cache.borrow_mut().retain(|id, (bisher, teil)| {
            if bilder_pruefen && teil.luftbild.is_none() {
                return false;
            }
            let Some(&ziel) = aktiv.get(id) else {
                return false;
            };
            if teil.punkte.len() >= ziel {
                if teil.punkte.len() > ziel * 2 {
                    teil.punkte = Arc::new(teil.punkte[..ziel].to_vec());
                    *bisher = ziel;
                }
                teil.fein = false;
            } else if teil.punkte.len() < *bisher {
                teil.fein = ziel == usize::MAX;
            }
            true
        });
        let mut erste_anzeige = karte && !self.cache.borrow().is_empty();
        let mut zuletzt = 0.;
        for grenze in [4096, 32768, usize::MAX] {
            if !karte && grenze != usize::MAX {
                continue;
            }
            let mut fehlt = Vec::new();
            for &(id, ziel) in &plan {
                let mut anzahl = ziel.min(grenze);
                let seite = bildseite(ziel);
                if let Some((bisher, teil)) = self.cache.borrow().get(&id) {
                    if teil.punkte.len() >= anzahl || teil.punkte.len() < *bisher {
                        if teil
                            .luftbild
                            .as_ref()
                            .is_none_or(|bild| bild.len() == seite * seite * 4)
                        {
                            continue;
                        }
                        anzahl = *bisher;
                    }
                }
                fehlt.push((id, anzahl, seite));
            }
            if fehlt.is_empty() {
                continue;
            }
            if erste_anzeige {
                self.zeigen(&plan, "");
                erste_anzeige = false;
            }
            let offen = fehlt
                .into_iter()
                .take_while(|_| self.naechster.borrow().is_none());
            let mut abrufe = stream::iter(offen)
                .map(|(id, anzahl, seite)| async move {
                    (id, anzahl, self.laden(id, anzahl, seite).await)
                })
                .buffer_unordered(4);
            while let Some((id, anzahl, antwort)) = abrufe.next().await {
                match antwort {
                    Ok(teil) => {
                        self.cache.borrow_mut().insert(id, (anzahl, teil));
                    }
                    Err(_) => {
                        meldung = "Kachel konnte nicht geladen werden".into();
                        continue;
                    }
                }
                if karte
                    && self.naechster.borrow().is_none()
                    && js_sys::Date::now() - zuletzt >= 32.
                {
                    self.zeigen(&plan, &meldung);
                    zuletzt = js_sys::Date::now();
                }
            }
            if self.naechster.borrow().is_some() {
                return;
            }
        }
        self.zeigen(&plan, &meldung);
    }
}

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_name = denkmalGebiet)]
    pub fn denkmal_gebiet(ids: &[u32]);
    #[wasm_bindgen(js_name = denkmalMasken)]
    pub fn denkmal_masken() -> js_sys::Array;
    #[wasm_bindgen(js_name = denkmalStatus)]
    pub fn denkmal_status() -> String;
    #[wasm_bindgen(js_name = denkmalInfo)]
    fn denkmal_treffer(id: f64, ost: i32, nord: i32) -> String;
    pub fn touchgeraet() -> bool;
    pub fn neu_laden();
    #[wasm_bindgen(catch)]
    async fn lese_teil(
        ost: i32,
        nord: i32,
        index: usize,
        anzahl: usize,
        start: usize,
        bildseite: usize,
    ) -> Result<js_sys::Array, JsValue>;
    fn fortschritt(anteil: f64);
    fn speichere(index: usize, daten: &[u8]);
}

fn fehler(err: impl std::fmt::Display) -> JsValue {
    js_sys::Error::new(&err.to_string()).into()
}

#[wasm_bindgen]
pub fn sortieren(daten: &mut [u8]) {
    let (punkte, rest) = daten.as_chunks_mut::<10>();
    assert!(rest.is_empty());
    daten::progressiv(punkte, |punkt| {
        let zahl = |start: usize| {
            i32::from_le_bytes([0, punkt[start], punkt[start + 1], punkt[start + 2]]) >> 8
        };
        [
            (zahl(0) % 100000) as f32 / 1000.,
            (zahl(3) % 100000) as f32 / 1000.,
            zahl(6) as f32 / 1000.,
        ]
    });
}

#[wasm_bindgen]
pub fn entpacken(
    paket: Vec<u8>,
    ost: i32,
    nord: i32,
    ziel_x: f64,
    ziel_y: f64,
) -> Result<f64, JsValue> {
    let daten = {
        let mut zip = zip::ZipArchive::new(Cursor::new(paket)).map_err(fehler)?;
        let mut datei = zip.by_name(&format!("{ost}_{nord}.laz")).map_err(fehler)?;
        if datei.size() > 1_073_741_824 {
            return Err(fehler("Diese Kachel ist zu groß für den Browser."));
        }
        let mut daten = Vec::with_capacity(datei.size() as usize);
        datei.read_to_end(&mut daten).map_err(fehler)?;
        daten
    };
    fortschritt(0.08);
    let mut leser = las::Reader::new(Cursor::new(daten)).map_err(fehler)?;
    let anzahl = leser.header().number_of_points();
    let mut teile = vec![Vec::<u8>::new(); 100];
    let mut naechster = f64::INFINITY;
    let mut bezug = 0.;
    for index in 0..anzahl {
        if index % 100000 == 0 {
            fortschritt(0.08 + 0.67 * index as f64 / anzahl as f64);
        }
        let punkt = leser
            .read_point()
            .map_err(fehler)?
            .ok_or_else(|| fehler("Unvollständige LAZ-Datei"))?;
        let lokal = |wert: f64, km: i32| ((wert - f64::from(km) * 1000.) * 1000.).round() as i32;
        let ost_mm = lokal(punkt.x, ost);
        let nord_mm = lokal(punkt.y, nord);
        if !(0..1000000).contains(&ost_mm) || !(0..1000000).contains(&nord_mm) {
            continue;
        }
        let klasse = u8::from(punkt.classification);
        let abstand = (punkt.x - ziel_x).powi(2)
            + (punkt.y - ziel_y).powi(2)
            + if klasse == 2 { 0. } else { 10000. };
        if abstand < naechster {
            naechster = abstand;
            bezug = punkt.z.round();
        }
        let teil = &mut teile[(ost_mm / 100000 + 10 * (nord_mm / 100000)) as usize];
        for wert in [ost_mm, nord_mm, (punkt.z * 1000.).round() as i32] {
            teil.extend_from_slice(&wert.to_le_bytes()[..3]);
        }
        teil.push(klasse.min(31));
    }
    if !naechster.is_finite() {
        return Err(fehler("Keine Messpunkte im gewählten Gebiet."));
    }
    for (index, teil) in teile.iter_mut().enumerate() {
        fortschritt(0.75 + index as f64 * 0.002);
        sortieren(teil);
        speichere(index, teil);
    }
    Ok(bezug)
}
