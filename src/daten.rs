#[cfg(not(target_arch = "wasm32"))]
use base64::{engine::general_purpose::STANDARD, Engine};
#[cfg(not(target_arch = "wasm32"))]
use rayon::prelude::*;
#[cfg(not(target_arch = "wasm32"))]
use std::collections::HashMap;
use std::sync::{mpsc, Arc};
#[cfg(not(target_arch = "wasm32"))]
use std::{fs, path::Path};

#[cfg(not(target_arch = "wasm32"))]
pub type Schluessel = [i32; 3];
#[cfg(not(target_arch = "wasm32"))]
pub type Umbau = HashMap<Schluessel, (i32, u8)>;

#[cfg(not(target_arch = "wasm32"))]
fn zahl(bytes: &[u8]) -> i32 {
    i32::from_le_bytes([0, bytes[0], bytes[1], bytes[2]]) >> 8
}

#[cfg(not(target_arch = "wasm32"))]
fn lokal(block: &[u8]) -> Schluessel {
    [
        zahl(block),
        zahl(&block[3..]),
        u16::from_le_bytes([block[6], block[7]]) as i32 - 18530,
    ]
}

#[cfg(not(target_arch = "wasm32"))]
fn grunddaten(pfad: &Path) -> Result<Umbau, String> {
    let text = fs::read_to_string(pfad.join("daten.js")).map_err(|err| err.to_string())?;
    let daten = text
        .split_once("const varianten=atob('")
        .and_then(|(_, rest)| rest.split_once("')"))
        .ok_or("Unbekanntes Datenformat")?
        .0;
    let varianten = STANDARD.decode(daten).map_err(|err| err.to_string())?;
    if varianten.len() % 20 != 0 {
        return Err("Unvollständige Neubauzuordnung".into());
    }
    let (alt, neu) = varianten.split_at(varianten.len() / 2);
    let umbau = alt
        .chunks_exact(10)
        .zip(neu.chunks_exact(10))
        .map(|(bestand, planung)| (lokal(bestand), (lokal(planung)[2], planung[8])))
        .collect();
    Ok(umbau)
}

#[test]
fn reutern() {
    let plan = grunddaten(Path::new("../haus/geodaten/lasermap")).unwrap();
    assert_eq!(plan.len(), 2380);
    let mut punkte = Vec::new();
    for nummer in auswahl([0., 0.], 50., 4) {
        punkte.extend(kachel(Path::new("../haus/geodaten/lasermap"), nummer, &plan).unwrap());
    }
    assert_eq!(
        punkte.iter().filter(|punkt| punkt[2] != punkt[3]).count(),
        2380
    );
}

pub type Punkt = [f32; 4];
pub fn progressiv<T: Copy>(punkte: &mut [T], ort: impl Fn(&T) -> [f32; 3]) {
    let mut zufall = 0x9e3779b9u32;
    for index in (1..punkte.len()).rev() {
        zufall ^= zufall << 13;
        zufall ^= zufall >> 17;
        zufall ^= zufall << 5;
        punkte.swap(index, zufall as usize % (index + 1));
    }
    let mut ende = punkte.len();
    let mut radius = 0.35_f32;
    let mut nachfolger = vec![0u32; ende];
    while ende > 1 && radius < 150. {
        let seite = (100. / radius).ceil() as usize + 3;
        let mut gitter = vec![u32::MAX; seite * seite];
        let mut anzahl = 0;
        for index in 0..ende {
            let [ost, nord, hoch] = ort(&punkte[index]);
            let spalte = 1 + ((ost / radius) as usize).min(seite - 3);
            let zeile = 1 + ((nord / radius) as usize).min(seite - 3);
            let zelle = zeile * seite + spalte;
            let zu_nah = [zelle - seite, zelle, zelle + seite]
                .into_iter()
                .any(|mitte| {
                    gitter[mitte - 1..=mitte + 1].iter().any(|&kopf| {
                        let mut treffer = kopf;
                        while treffer != u32::MAX {
                            let [rechts, oben, hoehe] = ort(&punkte[treffer as usize]);
                            if (ost - rechts).powi(2)
                                + (nord - oben).powi(2)
                                + (hoch - hoehe).powi(2)
                                < radius * radius
                            {
                                return true;
                            }
                            treffer = nachfolger[treffer as usize];
                        }
                        false
                    })
                });
            if !zu_nah {
                punkte.swap(anzahl, index);
                nachfolger[anzahl] = gitter[zelle];
                gitter[zelle] = anzahl as u32;
                anzahl += 1;
            }
        }
        ende = anzahl;
        radius *= 2.;
    }
}

#[test]
fn progressive_verteilung() {
    let original: Vec<_> = (0..10000).collect();
    let ort = |id: &i32| [(id % 100) as f32, (id / 100) as f32, 0.];
    let mut daten = original.clone();
    progressiv(&mut daten, ort);
    let mut kopie = original.clone();
    progressiv(&mut kopie, ort);
    assert_eq!(daten, kopie);
    for (index, id) in daten[..64].iter().enumerate() {
        for nachbar in &daten[..index] {
            assert!(glam::Vec3::from(ort(id)).distance(ort(nachbar).into()) >= 5.);
        }
    }
    daten.sort_unstable();
    assert_eq!(daten, original);
}
pub const WEST: i32 = -1739100;
pub const SUED: i32 = -1467800;
#[cfg(not(target_arch = "wasm32"))]
fn punkt([ost, nord, hoch]: Schluessel, klasse: u8, plan: &Umbau) -> Punkt {
    let (neu, typ) = if ost.abs() < 40000 && nord.abs() < 40000 {
        plan.get(&[ost, nord, hoch])
            .copied()
            .unwrap_or((hoch, klasse))
    } else {
        (hoch, klasse)
    };
    [
        ost as f32 / 1000.,
        nord as f32 / 1000.,
        (hoch * 32 + klasse as i32) as f32,
        (neu * 32 + typ as i32) as f32,
    ]
}
#[cfg(not(target_arch = "wasm32"))]
fn kachel(pfad: &Path, nummer: usize, plan: &Umbau) -> Result<Vec<Punkt>, String> {
    let text = fs::read_to_string(pfad.join(format!("kacheln/{nummer}.js")))
        .map_err(|err| format!("Kachel {nummer}: {err}"))?;
    let block = STANDARD
        .decode(text.split('"').nth(1).ok_or("Kachelformat")?)
        .map_err(|err| err.to_string())?;
    if block.len() % 11 != 0 {
        return Err("Unvollständige Kachel".into());
    }
    let links = WEST + nummer as i32 % 30 * 100000;
    let unten = SUED + nummer as i32 / 30 * 100000;
    Ok(block
        .chunks_exact(11)
        .map(|daten| {
            punkt(
                [
                    links + zahl(daten),
                    unten + zahl(&daten[3..]),
                    zahl(&daten[6..]) - 508530,
                ],
                daten[9],
                plan,
            )
        })
        .collect())
}

#[cfg(not(target_arch = "wasm32"))]
fn raster(id: usize) -> [i32; 2] {
    [(id % 30) as i32, (id / 30) as i32]
}
#[cfg(target_arch = "wasm32")]
use crate::web::raster;

pub fn ecke(id: usize) -> [f32; 2] {
    let [ost, nord] = raster(id);
    [
        (WEST + ost * 100000) as f32 / 1000.,
        (SUED + nord * 100000) as f32 / 1000.,
    ]
}

#[cfg(not(target_arch = "wasm32"))]
fn im_bild(id: usize, [west, sued, ost, nord]: [i32; 4]) -> bool {
    let [spalte, zeile] = raster(id).map(|wert| wert.div_euclid(2));
    (west..=ost).contains(&spalte) && (sued..=nord).contains(&zeile)
}

pub fn auswahl(ziel: [f32; 2], radius: f32, limit: usize) -> Vec<usize> {
    #[cfg(not(target_arch = "wasm32"))]
    let kandidaten = 0..900;
    #[cfg(target_arch = "wasm32")]
    let kandidaten = crate::web::bloecke(rand(ziel, radius));
    naechste(kandidaten, ziel, radius, limit)
}

fn naechste(
    kandidaten: impl IntoIterator<Item = usize>,
    ziel: [f32; 2],
    radius: f32,
    limit: usize,
) -> Vec<usize> {
    let mut liste = Vec::new();
    for nummer in kandidaten {
        let [links, unten] = ecke(nummer);
        let ost = links + 50. - ziel[0];
        let nord = unten + 50. - ziel[1];
        if ost.abs().max(nord.abs()) < radius + 65. {
            liste.push((ost.hypot(nord), nummer))
        }
    }
    liste.sort_unstable_by(|links, rechts| links.0.total_cmp(&rechts.0));
    let mut ids = Vec::new();
    let mut min = [f32::INFINITY; 2];
    let mut max = [f32::NEG_INFINITY; 2];
    for (_, id) in liste {
        if ids.len() == limit {
            break;
        }
        let [ost, nord] = ecke(id);
        let unten = [min[0].min(ost), min[1].min(nord)];
        let oben = [max[0].max(ost + 100.), max[1].max(nord + 100.)];
        // 5632 Zellen je Achse passen bei 4 Byte pro Zelle in 128 MiB.
        if (oben[0] - unten[0]).hypot(oben[1] - unten[1]) + 4. <= 5632. * 0.4 {
            min = unten;
            max = oben;
            ids.push(id);
        }
    }
    ids.sort_unstable();
    ids
}

#[derive(Clone)]
pub struct Kachel {
    pub id: usize,
    pub fein: bool,
    pub punkte: Arc<Vec<Punkt>>,
    pub luftbild: Option<Arc<Vec<u8>>>,
}

#[cfg(not(target_arch = "wasm32"))]
fn luftbild(id: usize) -> Option<Arc<Vec<u8>>> {
    let seite = 500;
    let pfad = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("luftbild")
        .join(format!("{id}-{seite}.rgba"));
    let daten = fs::read(pfad).ok()?;
    (daten.len() == seite * seite * 4).then(|| Arc::new(daten))
}
pub struct Wolke {
    pub kacheln: Vec<Kachel>,
    pub fein: usize,
    pub mitte: [f32; 2],
    pub breite: f32,
    pub meldung: String,
}
pub const ORIGINAL: usize = 1 << 30;
impl Wolke {
    pub fn analyse_ids(&self) -> impl Iterator<Item = usize> + '_ {
        self.kacheln
            .iter()
            .filter(|teil| teil.fein)
            .map(|teil| teil.id)
    }
}

pub fn punktbudget(pixel_pro_meter: f32, qualitaet: f32, original: bool) -> f32 {
    if original {
        return 0.;
    }
    let bildflaeche = (100. * pixel_pro_meter).powi(2);
    bildflaeche * qualitaet.max(2.)
}

pub fn punktbedarf(matrix: glam::Mat4, mitte: glam::Vec3, budget: f32) -> Option<usize> {
    let clip = matrix * mitte.extend(1.);
    let rand = |achse: usize| matrix.row(achse).truncate().abs().element_sum() * 50.;
    let hinten = clip.w + rand(3);
    if hinten <= 0. || clip.x.abs() > hinten + rand(0) || clip.y.abs() > hinten + rand(1) {
        return None;
    }
    if budget == 0. {
        return Some(ORIGINAL);
    }
    let vorne = (clip.w - rand(3)).max(0.005);
    let anzahl = (budget / (vorne * vorne)).ceil() as usize;
    Some(anzahl.clamp(256, ORIGINAL).next_power_of_two())
}

#[test]
fn abdeckung_und_original() {
    let matrix = glam::Mat4::IDENTITY;
    let mitte = glam::Vec3::ZERO;
    assert_eq!(punktbudget(2., 4., false), 160000.);
    assert_eq!(punktbudget(2., 0.25, false), 80000.);
    let original = punktbudget(2., 4., true);
    assert_eq!(original, 0.);
    assert_eq!(punktbedarf(matrix, mitte, original), Some(ORIGINAL));
    assert_ne!(ORIGINAL, usize::MAX);
    assert_eq!(punktbedarf(matrix, glam::Vec3::X * 200., original), None);
}

#[test]
fn perspektivischer_bedarf() {
    use glam::{Mat4, Vec3};
    let matrix = Mat4::perspective_rh(1., 2., 1., 5000.);
    let bedarf = |ost, tiefe: f32| punktbedarf(matrix, Vec3::new(ost, 0., -tiefe), 1.0e9);
    assert_eq!(bedarf(0., 300.), bedarf(300., 300.));
    assert!(bedarf(0., 1000.) < bedarf(0., 300.));
    assert_eq!(bedarf(1000., 300.), None);
    assert_eq!(bedarf(0., -100.), None);
}
#[derive(PartialEq, Clone, Default)]
pub struct Ausschnitt {
    pub ids: Vec<usize>,
    karte: Vec<(usize, usize)>,
}
fn rand(ziel: [f32; 2], radius: f32) -> [i32; 4] {
    let breite = radius + 100.;
    let ost = ziel[0] - WEST as f32 / 1000.;
    let nord = ziel[1] - SUED as f32 / 1000.;
    [ost - breite, nord - breite, ost + breite, nord + breite]
        .map(|wert| (wert / 200.).floor() as i32)
}
impl Ausschnitt {
    fn sichtbar(rand: [i32; 4]) -> Vec<usize> {
        #[cfg(target_arch = "wasm32")]
        return crate::web::bloecke(rand);
        #[cfg(not(target_arch = "wasm32"))]
        (0..900).filter(|&id| im_bild(id, rand)).collect()
    }
    pub fn karte(ziel: [f32; 2], radius: f32, matrix: glam::Mat4, budget: f32) -> Self {
        let rand = rand(ziel, radius);
        let karte = Self::sichtbar(rand)
            .into_iter()
            .filter_map(|id| {
                let [ost, nord] = ecke(id);
                punktbedarf(matrix, glam::Vec3::new(ost + 50., nord + 50., 0.), budget)
                    .map(|anzahl| (id, anzahl))
            })
            .collect();
        Self { ids: vec![], karte }
    }
    pub fn plan(self) -> Vec<(usize, usize)> {
        if self.ids.is_empty() {
            return self.karte;
        }
        let mut plan: Vec<_> = self.ids.iter().map(|&id| (id, usize::MAX)).collect();
        plan.extend(
            self.karte
                .into_iter()
                .filter(|(id, _)| self.ids.binary_search(id).is_err()),
        );
        plan
    }
    pub fn punkte_behalten(&mut self, vorher: &Self) {
        for (id, anzahl) in &mut self.karte {
            if let Ok(index) = vorher.karte.binary_search_by_key(id, |teil| teil.0) {
                *anzahl = (*anzahl).max(vorher.karte[index].1);
            }
        }
    }
    pub fn analyse_behalten(&mut self, vorher: &Self) {
        if !vorher.ids.is_empty() {
            self.ids.clone_from(&vorher.ids);
        }
    }
    pub fn mit_analyse(
        mut self,
        ziel: [f32; 2],
        radius: f32,
        limit: usize,
        detailradius: f32,
    ) -> Self {
        if self.ids.is_empty() && radius <= detailradius {
            self.ids = auswahl(ziel, radius, limit);
        }
        self
    }
}
#[test]
fn behalten_nur_im_sichtfeld() {
    let alt = Ausschnitt {
        karte: vec![(1, 16384), (2, 8192), (3, 1024)],
        ..Default::default()
    };
    let mut neu = Ausschnitt {
        karte: vec![(2, 512), (3, 4096), (4, 512)],
        ..Default::default()
    };
    neu.punkte_behalten(&alt);
    assert_eq!(neu.plan(), vec![(2, 8192), (3, 4096), (4, 512)]);
}

#[test]
fn analyse_und_kartenumfeld() {
    let ausschnitt = Ausschnitt {
        ids: vec![1, 3],
        karte: vec![(1, 4096), (2, 8192)],
    };
    assert_eq!(
        ausschnitt.plan(),
        vec![(1, usize::MAX), (3, usize::MAX), (2, 8192)]
    );
}

#[test]
fn getrennte_gebiete() {
    let ziel = ecke(0);
    assert_eq!(naechste([899, 1, 0], ziel, 5000., 100), vec![0, 1]);
    assert_eq!(naechste([899, 1, 0], ecke(899), 5000., 100), vec![899]);
    assert!(im_bild(899, rand(ziel, 5000.)));
    assert!(!im_bild(899, rand(ziel, 100.)));
}

#[test]
fn karte_ohne_radius_sprung() {
    let matrix = glam::Mat4::orthographic_rh(-200., 200., -200., 200., 1., 5000.);
    let nah = Ausschnitt::karte([0.; 2], 499., matrix, 10000.).plan();
    let fern = Ausschnitt::karte([0.; 2], 501., matrix, 10000.).plan();
    assert_eq!(nah, fern);
    assert!(!nah.is_empty());
    assert!(nah.iter().all(|&(_, anzahl)| anzahl == 16384));
}

#[test]
fn detailgrenze() {
    let ziel = [0., 0.];
    let analyse =
        |radius, limit, grenze| Ausschnitt::default().mit_analyse(ziel, radius, limit, grenze);
    assert_eq!(analyse(500., 100, 500.).ids.len(), 100);
    assert!(analyse(501., 100, 500.).ids.is_empty());
    assert_eq!(analyse(501., 16, 600.).ids.len(), 16);
    let alt = analyse(310., 16, 500.);
    let mut zoom = analyse(10., 16, 500.);
    assert_ne!(alt.ids, zoom.ids);
    zoom.analyse_behalten(&alt);
    assert_eq!(alt.ids, zoom.ids);
}
pub struct Lader {
    #[cfg(not(target_arch = "wasm32"))]
    pub ziel: mpsc::Sender<Ausschnitt>,
    #[cfg(target_arch = "wasm32")]
    pub ziel: crate::web::Ladeziel,
    pub ausgabe: mpsc::Receiver<Result<Arc<Wolke>, String>>,
}
impl Lader {
    pub fn anfordern(&self, wunsch: Ausschnitt) {
        #[cfg(not(target_arch = "wasm32"))]
        let _ = self.ziel.send(wunsch);
        #[cfg(target_arch = "wasm32")]
        self.ziel.send(wunsch);
    }
}
#[cfg(target_arch = "wasm32")]
pub use crate::web::starten;
#[cfg(not(target_arch = "wasm32"))]
pub fn starten(pfad: std::path::PathBuf, ctx: eframe::egui::Context) -> Lader {
    let (ziel, anfragen) = mpsc::channel::<Ausschnitt>();
    let (sender, ausgabe) = mpsc::sync_channel(1);
    std::thread::spawn(move || {
        let plan = match grunddaten(&pfad) {
            Ok(daten) => daten,
            Err(err) => {
                let _ = sender.send(Err(err));
                ctx.request_repaint();
                return;
            }
        };
        let mut cache = HashMap::new();
        let mut sortiert: HashMap<usize, Arc<Vec<Punkt>>> = HashMap::new();
        while let Ok(mut wunsch) = anfragen.recv() {
            for neu in anfragen.try_iter() {
                wunsch = neu
            }
            let auftrag = wunsch.plan();
            let aktiv: HashMap<_, _> = auftrag.iter().copied().collect();
            cache.retain(|&(id, anzahl), _| aktiv.get(&id) == Some(&anzahl));
            sortiert.retain(|id, _| aktiv.contains_key(id));
            let fehlt: Vec<_> = auftrag
                .par_iter()
                .filter(|key| !cache.contains_key(*key))
                .map(|&(id, anzahl)| {
                    let daten = if let Some(alle) = sortiert.get(&id) {
                        Ok(alle.clone())
                    } else {
                        kachel(&pfad, id, &plan).map(|mut punkte| {
                            if anzahl != usize::MAX {
                                let [links, unten] = ecke(id);
                                progressiv(&mut punkte, |punkt| {
                                    [punkt[0] - links, punkt[1] - unten, punkt[2] / 32000.]
                                });
                            }
                            Arc::new(punkte)
                        })
                    };
                    let teil = daten.map(|alle| {
                        let punkte = if anzahl >= alle.len() {
                            alle.clone()
                        } else {
                            Arc::new(alle[..anzahl].to_vec())
                        };
                        let behalten = (anzahl != usize::MAX && anzahl >= 32768).then_some(alle);
                        (
                            Kachel {
                                id,
                                fein: anzahl == usize::MAX,
                                punkte,
                                luftbild: luftbild(id),
                            },
                            behalten,
                        )
                    });
                    ((id, anzahl), teil)
                })
                .collect();
            let mut meldung = String::new();
            for (key, ergebnis) in fehlt {
                match ergebnis {
                    Ok((teil, behalten)) => {
                        if let Some(alle) = behalten.filter(|_| sortiert.len() < 64) {
                            sortiert.insert(teil.id, alle);
                        }
                        cache.insert(key, teil);
                    }
                    Err(err) => meldung = err,
                }
            }
            if sender
                .send(Ok(abschliessen(
                    &auftrag,
                    auftrag
                        .iter()
                        .filter_map(|key| cache.get(key).cloned())
                        .collect(),
                    meldung,
                )))
                .is_err()
            {
                break;
            }
            ctx.request_repaint();
        }
    });
    Lader { ziel, ausgabe }
}

pub fn abschliessen(
    plan: &[(usize, usize)],
    mut kacheln: Vec<Kachel>,
    mut meldung: String,
) -> Arc<Wolke> {
    let fehlt = plan
        .iter()
        .filter(|(_, menge)| *menge == usize::MAX)
        .any(|(id, _)| !kacheln.iter().any(|teil| teil.id == *id && teil.fein));
    if fehlt {
        for teil in &mut kacheln {
            teil.fein = false;
        }
        meldung = "Analyse gestoppt: Detaildaten unvollständig.".into();
    }
    zusammenstellen(kacheln, meldung)
}

#[test]
fn analyse_braucht_vollstaendige_bloecke() {
    let plan = [(1, usize::MAX), (2, usize::MAX), (3, 2048)];
    let teil = |id, fein| Kachel {
        id,
        fein,
        punkte: Arc::new(vec![[0.; 4]]),
        luftbild: None,
    };
    for daten in [vec![teil(1, true)], vec![teil(1, true), teil(2, false)]] {
        let wolke = abschliessen(&plan, daten, String::new());
        assert_eq!(wolke.fein, 0);
        assert!(!wolke.meldung.is_empty());
    }
    assert_eq!(
        abschliessen(&plan, vec![teil(1, true), teil(2, true)], String::new()).fein,
        2
    );
}

pub fn zusammenstellen(mut kacheln: Vec<Kachel>, meldung: String) -> Arc<Wolke> {
    kacheln.retain(|teil| !teil.punkte.is_empty());
    let mut fein = 0;
    let mut min = [f32::INFINITY; 2];
    let mut max = [f32::NEG_INFINITY; 2];
    for teil in kacheln.iter().filter(|teil| teil.fein) {
        fein += teil.punkte.len();
        for (achse, untergrenze) in ecke(teil.id).into_iter().enumerate() {
            min[achse] = min[achse].min(untergrenze);
            max[achse] = max[achse].max(untergrenze + 100.);
        }
    }
    if fein == 0 {
        min = [0.; 2];
        max = min;
    }
    let mitte = [(min[0] + max[0]) / 2., (min[1] + max[1]) / 2.];
    let breite = (max[0] - min[0]).hypot(max[1] - min[1]) + 4.;
    Arc::new(Wolke {
        kacheln,
        fein,
        mitte,
        breite,
        meldung,
    })
}
