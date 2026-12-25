use crate::daten::{ecke, Wolke};
use crate::sonne::standort;
use egui::{pos2, Color32, Pos2, Rect, Stroke};
use glam::{Mat4, Vec3};

#[derive(Clone, Copy)]
struct Treffer {
    ort: Vec3,
    klasse: u32,
    block: usize,
    index: usize,
}

pub struct Messung {
    pub punkte: Vec<(usize, usize)>,
    pub gebaeude: Option<(usize, Vec3)>,
    mitte: Vec3,
    quer: Vec3,
    hoch: Vec3,
    neigung: Option<f32>,
    azimut: Option<f32>,
}

fn ebene(punkte: &[Treffer], anker: Vec3) -> Option<Vec3> {
    if punkte.len() < 5 {
        return None;
    }
    let mut matrix = glam::Mat3::ZERO;
    let mut rechts = Vec3::ZERO;
    for punkt in punkte {
        let delta = punkt.ort - anker;
        let basis = Vec3::new(delta.x, delta.y, 1.);
        matrix += glam::Mat3::from_cols(basis * delta.x, basis * delta.y, basis);
        rechts += basis * delta.z;
    }
    if matrix.determinant() < 0.2 {
        return None;
    }
    Some(matrix.inverse() * rechts)
}

impl Messung {
    pub fn suchen(
        wolke: &Wolke,
        kamera: Mat4,
        feld: Rect,
        maus: Pos2,
        filter: u32,
        umfeld: bool,
    ) -> Option<Self> {
        let relativ = maus - feld.center();
        let invers = kamera.as_dmat4().inverse();
        let strahl = |tiefe| {
            invers.project_point3(glam::DVec3::new(
                (2. * relativ.x / feld.width()) as f64,
                (-2. * relativ.y / feld.height()) as f64,
                tiefe,
            ))
        };
        let start = strahl(0.);
        let blick = (strahl(1.) - start).normalize().as_vec3();
        let start = start.as_vec3();
        let pixelradius = 10. / (feld.width() * kamera.row(0).truncate().length());
        let kandidaten: Vec<Treffer> = wolke
            .kacheln
            .iter()
            .enumerate()
            .filter(|(_, teil)| umfeld || wolke.fein == 0 || teil.fein)
            .flat_map(|(block, teil)| {
                let [ost, nord] = ecke(teil.id).map(|wert| wert + 50.);
                let nah = ((ost - start.x) * blick.y - (nord - start.y) * blick.x).abs()
                    <= 50. * (blick.x.abs() + blick.y.abs()) + 4.;
                teil.punkte[..if nah { teil.punkte.len() } else { 0 }]
                    .iter()
                    .enumerate()
                    .filter_map(move |(index, wert)| {
                        let code = wert[2] as i32;
                        let klasse = (code & 31) as u32;
                        if filter & (1 << klasse) == 0 {
                            return None;
                        }
                        let ort = Vec3::new(wert[0], wert[1], (code >> 5) as f32 / 1000.);
                        if (ort - start).cross(blick).length_squared() > 16. {
                            return None;
                        }
                        Some(Treffer {
                            ort,
                            klasse,
                            block,
                            index,
                        })
                    })
            })
            .collect();
        let anker = kandidaten
            .iter()
            .filter(|punkt| {
                let clip = kamera * punkt.ort.extend(1.);
                let radius = (pixelradius * clip.w).clamp(0.22, 1.);
                clip.z >= 0.
                    && clip.z <= clip.w
                    && (punkt.ort - start).cross(blick).length_squared() <= radius * radius
            })
            .min_by(|links, rechts| {
                let wert = |punkt: &Treffer| {
                    let delta = punkt.ort - start;
                    delta.dot(blick) + delta.cross(blick).length() * 1.5
                };
                wert(links).total_cmp(&wert(rechts))
            })?;
        let mut lokal: Vec<_> = kandidaten
            .iter()
            .copied()
            .filter(|punkt| {
                punkt.klasse == anker.klasse && punkt.ort.distance_squared(anker.ort) < 3.
            })
            .collect();
        let mut flaeche = ebene(&lokal, anker.ort);
        if let Some(fit) = flaeche {
            lokal.retain(|punkt| {
                let delta = punkt.ort - anker.ort;
                (delta.z - fit.dot(Vec3::new(delta.x, delta.y, 1.))).abs() < 0.18
            });
            flaeche = ebene(&lokal, anker.ort).filter(|wert| wert.z.abs() < 0.25);
        }
        let fit = flaeche.unwrap_or(Vec3::ZERO);
        let normal = Vec3::new(-fit.x, -fit.y, 1.).normalize();
        let quer = Vec3::new(1., 0., fit.x).normalize();
        let hoch = normal.cross(quer);
        let mut mitte = anker.ort + Vec3::Z * fit.z;
        let einfall = normal.dot(blick);
        if flaeche.is_some() && einfall.abs() > 0.12 {
            let schnitt = start + blick * (normal.dot(mitte - start) / einfall);
            if schnitt.distance(mitte) < 0.65 {
                mitte = schnitt;
            }
        }
        let punkte = kandidaten
            .iter()
            .filter(|punkt| {
                let delta = punkt.ort - mitte;
                punkt.klasse == anker.klasse
                    && delta.dot(quer).abs() <= 1.
                    && delta.dot(hoch).abs() <= 1.
                    && delta.dot(normal).abs() < 0.20
            })
            .map(|punkt| (punkt.block, punkt.index))
            .collect();
        let neigung = flaeche.map(|_| normal.z.acos().to_degrees());
        let azimut = neigung.filter(|grad| *grad >= 2.).map(|_| {
            (normal.x.atan2(normal.y).to_degrees() + standort().nord as f32).rem_euclid(360.)
        });
        Some(Self {
            punkte,
            gebaeude: (anker.klasse == 6).then(|| (wolke.kacheln[anker.block].id, anker.ort)),
            mitte,
            quer,
            hoch,
            neigung,
            azimut,
        })
    }
    pub fn markieren(&self, pinsel: &egui::Painter, kamera: Mat4, feld: Rect) {
        let ecken = [(-1., -1.), (1., -1.), (1., 1.), (-1., 1.)].map(|(rechts, oben)| {
            let ort = kamera.project_point3(self.mitte + self.quer * rechts + self.hoch * oben);
            pos2(
                feld.center().x + ort.x * feld.width() / 2.,
                feld.center().y - ort.y * feld.height() / 2.,
            )
        });
        pinsel.add(egui::Shape::convex_polygon(
            ecken.to_vec(),
            Color32::from_rgba_unmultiplied(73, 222, 212, 60),
            Stroke::new(1.5, Color32::WHITE),
        ));
    }
    pub fn anzeigen(&self, ui: &mut egui::Ui, werte: Option<[f32; 2]>) {
        ui.spacing_mut().interact_size.y = 17.;
        ui.spacing_mut().item_spacing.y = 4.;
        ui.colored_label(
            crate::MINT,
            format!(
                "2 × 2 m · {} {}",
                self.punkte.len(),
                if self.punkte.len() == 1 {
                    "Punkt"
                } else {
                    "Punkte"
                }
            ),
        );
        let winkel = self
            .neigung
            .map(|grad| format!("{grad:.1}°"))
            .unwrap_or_else(|| "–".into());
        let seite = self
            .azimut
            .map(|grad| {
                let kompass = [
                    "N", "NNO", "NO", "ONO", "O", "OSO", "SO", "SSO", "S", "SSW", "SW", "WSW", "W",
                    "WNW", "NW", "NNW",
                ];
                format!(
                    "{} · {}°",
                    kompass[(grad / 22.5).round() as usize % 16],
                    grad.round() as u32 % 360
                )
            })
            .unwrap_or_else(|| "–".into());
        egui::Grid::new("messung")
            .spacing([12., 3.])
            .show(ui, |ui| {
                for (titel, wert) in [
                    (
                        "Höhe",
                        format!("{:.2} m NHN", standort().hoehe + self.mitte.z),
                    ),
                    ("Neigung", winkel),
                    ("Ausrichtung", seite),
                    (
                        "Sonnenstunden",
                        werte.map_or("–".into(), |wert| format!("{:.2} h", wert[0])),
                    ),
                    (
                        "Sonnenenergie",
                        werte.map_or("–".into(), |wert| format!("{:.2} kWh/m²", wert[1])),
                    ),
                ] {
                    ui.label(titel);
                    ui.strong(wert);
                    ui.end_row();
                }
            });
    }
}

#[test]
fn schraeg() {
    let punkte = (-4..=4)
        .flat_map(|ost| {
            (-4..=4).map(move |nord| Treffer {
                ort: Vec3::new(ost as f32 / 4., nord as f32 / 4., ost as f32 / 8.),
                klasse: 6,
                block: 0,
                index: 0,
            })
        })
        .collect::<Vec<_>>();
    assert!(ebene(&punkte, Vec3::ZERO)
        .unwrap()
        .abs_diff_eq(Vec3::new(0.5, 0., 0.), 0.001));
    assert!(ebene(&punkte[..3], Vec3::ZERO).is_none());
}
