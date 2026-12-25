use std::sync::Arc;

pub type Punkt = [f32; 3];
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

use crate::web::raster;

pub fn ecke(id: usize) -> [f32; 2] {
    let [ost, nord] = raster(id);
    [
        (WEST + ost * 100000) as f32 / 1000.,
        (SUED + nord * 100000) as f32 / 1000.,
    ]
}

pub fn auswahl(ziel: [f32; 2], radius: f32, limit: usize) -> Vec<usize> {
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
    let rand = |ebene: glam::Vec4| ebene.truncate().abs().element_sum() * 50.;
    let tiefe = matrix.row(3);
    if clip.w + rand(tiefe) <= 0.
        || (0..2).any(|achse| {
            let seite = matrix.row(achse);
            clip.w + clip[achse] < -rand(tiefe + seite)
                || clip.w - clip[achse] < -rand(tiefe - seite)
        })
        || clip.z < -rand(matrix.row(2))
        || clip.w - clip.z < -rand(tiefe - matrix.row(2))
    {
        return None;
    }
    if budget == 0. {
        return Some(ORIGINAL);
    }
    let vorne = (clip.w - rand(tiefe)).max(0.005);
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
pub fn rand(ziel: [f32; 2], radius: f32) -> [i32; 4] {
    let mitte = glam::Vec2::from(ziel);
    bereich(mitte - radius, mitte + radius)
}
pub fn bereich(min: glam::Vec2, max: glam::Vec2) -> [i32; 4] {
    let ursprung = glam::Vec2::from(ecke(0));
    let min = min - ursprung - 100.;
    let max = max - ursprung + 100.;
    [min.x, min.y, max.x, max.y].map(|wert| (wert / 200.).floor() as i32)
}
impl Ausschnitt {
    pub fn karte(rand: [i32; 4], matrix: glam::Mat4, budget: f32) -> Self {
        let karte = crate::web::bloecke(rand)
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
    pub fn mobil_begrenzen(&mut self) {
        const BUDGET: u64 = 2_097_152;
        let mut grenze = 256;
        while grenze < ORIGINAL {
            let bedarf: u64 = self
                .karte
                .iter()
                .map(|&(_, anzahl)| anzahl.min(grenze * 2) as u64)
                .sum();
            if bedarf > BUDGET {
                break;
            }
            grenze *= 2;
        }
        for (_, anzahl) in &mut self.karte {
            *anzahl = (*anzahl).min(grenze);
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
fn mobilbudget_mit_analyse() {
    let mut ausschnitt = Ausschnitt {
        ids: vec![1],
        karte: (0..200)
            .map(|id| (id, if id == 0 { 512 } else { ORIGINAL }))
            .collect(),
    };
    ausschnitt.mobil_begrenzen();
    assert_eq!(ausschnitt.karte[0], (0, 512));
    assert_eq!(ausschnitt.karte[2], (2, 8192));
    assert!(ausschnitt.karte.iter().map(|teil| teil.1).sum::<usize>() <= 2_097_152);
    assert_eq!(ausschnitt.plan()[0], (1, usize::MAX));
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
    crate::web::erweitern(&[0, 0, 89, 0]);
    assert!(crate::web::bloecke(rand(ziel, 90000.)).contains(&899));
    assert!(!crate::web::bloecke(rand(ziel, 100.)).contains(&899));
}

#[test]
fn karte_ohne_radius_sprung() {
    crate::web::erweitern(&[1, 1]);
    let matrix = glam::Mat4::orthographic_rh(-200., 200., -200., 200., 1., 5000.);
    let nah = Ausschnitt::karte(rand([0.; 2], 499.), matrix, 10000.).plan();
    let fern = Ausschnitt::karte(rand([0.; 2], 501.), matrix, 10000.).plan();
    assert_eq!(nah, fern);
    assert!(!nah.is_empty());
    assert!(nah.iter().all(|&(_, anzahl)| anzahl == 16384));
}

#[test]
fn detailgrenze() {
    crate::web::erweitern(&[1, 0, 1, 1, 2, 0, 2, 1]);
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
        punkte: Arc::new(vec![[0.; 3]]),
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
