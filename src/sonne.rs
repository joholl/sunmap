use chrono::{Duration, TimeZone};
use chrono_tz::Europe::Berlin;
use sun::{pos, time_at_phase, SunPhase};
#[derive(Clone, Copy)]
pub struct Standort {
    pub lat: f64,
    pub lon: f64,
    pub nord: f64,
    pub hoehe: f32,
}
pub static STANDORT: std::sync::OnceLock<Standort> = std::sync::OnceLock::new();
pub fn standort() -> Standort {
    STANDORT.get().copied().unwrap_or(Standort {
        lat: 48.4487613246,
        lon: 10.6328212816,
        nord: 1.22209,
        hoehe: 508.53,
    })
}
pub fn zeit(ms: i64) -> String {
    Berlin
        .timestamp_millis_opt(ms)
        .unwrap()
        .format("%H:%M %Z")
        .to_string()
        .replace("CEST", "MESZ")
        .replace("CET", "MEZ")
}
pub fn datum(ms: i64) -> String {
    Berlin
        .timestamp_millis_opt(ms)
        .unwrap()
        .format("%d.%m.%Y")
        .to_string()
}
pub fn stand(ms: i64) -> [f64; 2] {
    let ort = pos(ms, standort().lat, standort().lon);
    [ort.azimuth.to_degrees(), ort.altitude.to_degrees()]
}
pub struct Tag {
    pub start: i64,
    pub ende: i64,
    pub auf: i64,
    pub unter: i64,
    pub mittag: i64,
}
impl Tag {
    pub fn ortsminute(&self, vergangen: i64) -> i64 {
        match (self.minuten(), vergangen) {
            (1380, 120..) => vergangen + 60,
            (1500, 180..) => vergangen - 60,
            _ => vergangen,
        }
    }
    pub fn seit_mitternacht(&self, ortsminute: i64) -> i64 {
        if ortsminute >= 180 {
            ortsminute + self.minuten() - 1440
        } else {
            ortsminute
        }
    }
    pub fn jahr() -> Vec<Self> {
        let anfang = Berlin
            .with_ymd_and_hms(2026, 1, 1, 0, 0, 0)
            .unwrap()
            .naive_local();
        let null = |nummer| {
            Berlin
                .from_local_datetime(&(anfang + Duration::days(nummer)))
                .unwrap()
                .timestamp_millis()
        };
        (0..365)
            .map(|nummer| {
                let start = null(nummer);
                let phase = |art| {
                    time_at_phase(start + 43_200_000, art, standort().lat, standort().lon, 0.)
                };
                let auf = phase(SunPhase::Sunrise);
                let unter = phase(SunPhase::Sunset);
                Self {
                    start,
                    ende: null(nummer + 1),
                    auf,
                    unter,
                    mittag: (auf + unter) / 2,
                }
            })
            .collect()
    }
    pub fn minuten(&self) -> i64 {
        (self.ende - self.start) / 60000
    }
}
pub fn richtung(az: f64, grad: f64, dauer: f64, energie: f64) -> [f32; 5] {
    let (ost, nord) = (az - standort().nord).to_radians().sin_cos();
    [
        ost as f32,
        nord as f32,
        grad.to_radians().tan() as f32,
        dauer as f32,
        energie as f32,
    ]
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Beide,
    Steigend,
    Fallend,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Filter {
    pub tage: [usize; 2],
    pub minuten: [usize; 2],
    pub grad: [usize; 2],
    pub phase: Phase,
}
impl Default for Filter {
    fn default() -> Self {
        Self {
            tage: [0, 364],
            minuten: [0, 1440],
            grad: [0, 90],
            phase: Phase::Beide,
        }
    }
}
pub struct Probe {
    pub tag: usize,
    pub minute: usize,
    pub hoehe: f64,
    az: f64,
    phase: Phase,
    energie: f64,
}
pub fn proben(tage: &[Tag]) -> Vec<Probe> {
    let mut ergebnis = Vec::with_capacity(365 * 288);
    for (nummer, tag) in tage.iter().enumerate() {
        for minute in (0..tag.minuten()).step_by(5) {
            let ms = tag.start + minute * 60000 + 150000;
            let [az, hoehe] = stand(ms);
            let sinus = hoehe.to_radians().sin().max(0.);
            let luftmasse = 1. / (sinus + 0.50572 * (6.07995 + hoehe.max(0.)).powf(-1.6364));
            let energie = 1.353 * 0.7_f64.powf(luftmasse.powf(0.678)) * sinus / 12.;
            ergebnis.push(Probe {
                tag: nummer,
                minute: tag.ortsminute(minute) as usize,
                hoehe,
                az,
                phase: if ms < tag.mittag {
                    Phase::Steigend
                } else {
                    Phase::Fallend
                },
                energie,
            });
        }
    }
    ergebnis
}
fn im_bereich(wert: usize, [von, bis]: [usize; 2]) -> bool {
    if von <= bis {
        wert >= von && wert <= bis
    } else {
        wert >= von || wert <= bis
    }
}
impl Filter {
    pub fn enthaelt(&self, probe: &Probe) -> bool {
        im_bereich(probe.tag, self.tage)
            && im_bereich(probe.minute + 2, self.minuten)
            && probe.hoehe > 0.
            && probe.hoehe >= self.grad[0] as f64
            && probe.hoehe <= self.grad[1] as f64
            && (self.phase == Phase::Beide || self.phase == probe.phase)
    }
}
pub fn bilanz(proben: &[Probe], filter: Filter) -> Vec<[f32; 5]> {
    const HOEHEN: usize = 46;
    let mut felder = vec![[0.; 4]; 181 * HOEHEN];
    for probe in proben.iter().filter(|probe| filter.enthaelt(probe)) {
        let gewicht = 1. / 12.;
        let feld = (probe.az / 2.) as usize * HOEHEN + (probe.hoehe / 2.) as usize;
        let wert = &mut felder[feld];
        wert[0] += probe.az * gewicht;
        wert[1] += probe.hoehe * gewicht;
        wert[2] += gewicht;
        wert[3] += probe.energie;
    }
    felder
        .iter()
        .filter(|wert| wert[2] > 0.)
        .map(|&[az, hoehe, dauer, energie]| richtung(az / dauer, hoehe / dauer, dauer, energie))
        .collect()
}
#[test]
fn reutern_zeit() {
    let tage = Tag::jahr();
    assert_eq!(tage[87].minuten(), 1380);
    assert_eq!(tage[297].minuten(), 1500);
    assert_eq!(zeit(tage[87].start + 120 * 60000), "03:00 MESZ");
    assert_eq!(zeit(tage[297].start + 180 * 60000), "02:00 MEZ");
    for tag in &tage {
        assert_eq!(tag.ortsminute(tag.seit_mitternacht(960)), 960);
    }
    let juni = &tage[171];
    assert!((stand(juni.mittag)[0] - 180.).abs() < 2.);
    assert!((stand(juni.mittag)[1] - 65.).abs() < 0.5);
}
#[test]
fn filter_und_energie() {
    let jahr = proben(&Tag::jahr());
    assert_eq!(jahr.len(), 365 * 288);
    let summe = |filter| {
        bilanz(&jahr, filter)
            .iter()
            .map(|wert| wert[3] as f64)
            .sum::<f64>()
    };
    let alle = Filter::default();
    let gesamt = summe(alle);
    assert!((4300.0..4500.0).contains(&gesamt));
    let winter = Filter {
        tage: [304, 58],
        ..alle
    };
    assert!(
        (summe(winter)
            + summe(Filter {
                tage: [59, 303],
                ..alle
            })
            - gesamt)
            .abs()
            < 0.01
    );
    let frueh = Filter {
        tage: [171, 171],
        grad: [0, 20],
        phase: Phase::Steigend,
        ..alle
    };
    let spaet = Filter {
        phase: Phase::Fallend,
        ..frueh
    };
    assert!((2.0..2.5).contains(&summe(frueh)));
    assert_eq!(
        summe(Filter {
            minuten: [0, 720],
            ..spaet
        }),
        0.
    );
    assert!(
        (summe(frueh) + summe(spaet)
            - summe(Filter {
                phase: Phase::Beide,
                ..frueh
            }))
        .abs()
            < 0.001
    );
    let energie = |minuten| {
        bilanz(
            &jahr,
            Filter {
                tage: [171, 171],
                minuten,
                ..alle
            },
        )
        .iter()
        .map(|wert| wert[4])
        .sum::<f32>()
    };
    assert!(energie([780, 840]) > energie([360, 420]) && energie([360, 420]) > 0.);
    assert_eq!(energie([720, 720]), 0.);
    assert_eq!(energie([0, 120]), 0.);
    assert!((energie([1080, 480]) + energie([480, 1080]) - energie([0, 1440])).abs() < 0.0001);
    for tag in [87, 297] {
        let zeit = |minuten| {
            summe(Filter {
                tage: [tag, tag],
                minuten,
                ..alle
            })
        };
        assert!((zeit([0, 720]) + zeit([720, 1440]) - zeit([0, 1440])).abs() < 0.0001);
    }
}
