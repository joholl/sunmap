#![cfg_attr(test, allow(dead_code))]

mod daten;
mod gpu;
mod messung;
mod qualitaet;
mod sonne;
mod touch;
mod web;
use egui::{pos2, Color32, Rect, RichText, Sense, Slider, Stroke, Vec2};
use glam::{Mat4, Vec3};
use sonne::{datum, stand, zeit, Filter, Phase, Probe, Tag};
use std::sync::Arc;

const GOLD: Color32 = Color32::from_rgb(255, 207, 108);
const MINT: Color32 = Color32::from_rgb(156, 224, 192);
const MODI: [&str; 3] = ["Karte", "Sonnenstand", "Sonnenrechner"];
#[derive(Clone, Copy, PartialEq, Eq)]
enum Farbe {
    Hoehe = 0,
    Farbig = 4,
    Sonne = 8,
}
impl Farbe {
    fn shader(self, modus: usize, energie: bool) -> u32 {
        self as u32 | (modus as u32 + u32::from(modus == 2 && energie))
    }
}

#[derive(Clone, PartialEq, Eq, Default)]
struct Wahl {
    modus: usize,
    tag: usize,
    minute: i64,
    rechner: Filter,
    filter: u32,
}

struct Kamera {
    perspektive: bool,
    ziel: Vec3,
    breite: f32,
    drehung: f32,
    neigung: f32,
}
impl Kamera {
    fn neu(ziel: Vec3) -> Self {
        Self {
            perspektive: true,
            ziel,
            breite: 260.,
            drehung: 1.35,
            neigung: 0.8,
        }
    }
    fn draufsicht(&mut self) {
        self.perspektive = false;
        self.drehung = 0.;
        self.neigung = std::f32::consts::FRAC_PI_2;
    }
    fn grenzen() -> [f32; 4] {
        web::grenzen()
    }
    fn achsen(&self) -> (Vec3, Vec3) {
        let (sin, cos) = self.drehung.sin_cos();
        (Vec3::new(cos, -sin, 0.), Vec3::new(sin, cos, 0.))
    }
    const SICHTFELD: f32 = std::f32::consts::FRAC_PI_4;
    const FERNE: f32 = 4.;
    const MIN_FERNE: f32 = 2000.;
    const MIN_BREITE: f32 = 6.;
    const BODENABSTAND: f32 = 3.;

    fn zum_auge(&self) -> Vec3 {
        Vec3::Z * self.neigung.sin() - self.achsen().1 * self.neigung.cos()
    }

    fn abstand(&self, feld: Rect) -> f32 {
        self.breite / (2. * feld.aspect_ratio() * (Self::SICHTFELD / 2.).tan())
    }

    fn sichtweite(&self, feld: Rect) -> f32 {
        (self.abstand(feld) * Self::FERNE).max(Self::MIN_FERNE)
    }

    fn kartenbereich(&self, feld: Rect, radius: f32) -> [i32; 4] {
        if !self.perspektive {
            return daten::rand(self.ziel.truncate().to_array(), radius);
        }
        let (rechts, oben) = self.achsen();
        let richtung = oben.truncate();
        let (sin, cos) = self.neigung.sin_cos();
        let auge = self.ziel.truncate() - richtung * (self.abstand(feld) * cos);
        let ferne = self.sichtweite(feld);
        let mitte = auge + richtung * (ferne * cos);
        let halb = ferne * (Self::SICHTFELD / 2.).tan();
        let rand = (rechts.truncate().abs() * feld.aspect_ratio() + richtung.abs() * sin) * halb;
        daten::bereich(auge.min(mitte - rand), auge.max(mitte + rand))
    }

    fn bodenabstand_sichern(&mut self, feld: Rect, wolke: &daten::Wolke) {
        if !self.perspektive {
            return;
        }
        let auge = self.ziel + self.zum_auge() * self.abstand(feld);
        let ziel = auge.truncate();
        let mut summe = 0.;
        let mut gewicht = 0.;
        for teil in &wolke.kacheln {
            let ecke = glam::Vec2::from(daten::ecke(teil.id));
            if ziel.distance_squared(ziel.clamp(ecke, ecke + 100.)) > 35. * 35. {
                continue;
            }
            for &[ost, nord, code] in teil.punkte.iter().take(4096) {
                let code = code as i32;
                if code & 31 != 2 {
                    continue;
                }
                let distanz = ziel.distance_squared(glam::vec2(ost, nord));
                if distanz < 35. * 35. {
                    let anteil = ((1. - distanz / (35. * 35.)) / (4. + distanz)).powi(2);
                    summe += anteil * (code >> 5) as f32;
                    gewicht += anteil;
                }
            }
        }
        if gewicht > 0. {
            let boden = summe / gewicht / 1000.;
            self.ziel.z += (boden + Self::BODENABSTAND - auge.z).max(0.);
        }
    }

    fn matrix(&self, feld: Rect) -> Mat4 {
        let (_, oben) = self.achsen();
        let blick = self.zum_auge();
        let halb = self.breite / 2.;
        let hoch = halb / feld.aspect_ratio();
        let (abstand, projektion) = if self.perspektive {
            let abstand = self.abstand(feld);
            let matrix = Mat4::perspective_rh(
                Self::SICHTFELD,
                feld.aspect_ratio(),
                (abstand * 0.005).max(0.1).min(abstand * 0.1),
                self.sichtweite(feld),
            );
            // Auf der Zielebene ist Clip-W bei beiden Projektionen eins.
            (abstand, matrix * abstand.recip())
        } else {
            let abstand = (hoch / self.neigung.sin() + 2500.).max(5000.);
            (
                abstand,
                Mat4::orthographic_rh(-halb, halb, -hoch, hoch, 1., 2. * abstand),
            )
        };
        projektion * Mat4::look_at_rh(self.ziel + blick * abstand, self.ziel, oben)
    }
    fn boden(&self, feld: Rect, ort: egui::Pos2) -> Vec3 {
        let (rechts, oben) = self.achsen();
        let mut relativ = ort - feld.center();
        let faktor = if self.perspektive {
            let steigung = 2. * (Self::SICHTFELD / 2.).tan() * self.neigung.cos()
                / (feld.height() * self.neigung.sin());
            if steigung > 0. {
                relativ.y = relativ.y.max((1. / Self::FERNE - 1.) / steigung);
            }
            (1. + relativ.y * steigung).recip()
        } else {
            1.
        };
        (rechts * relativ.x - oben * relativ.y / self.neigung.sin()) * (faktor / feld.width())
    }
    fn drehen(&mut self, bewegung: Vec2) {
        self.drehung += bewegung.x * 0.006;
        self.neigung = (self.neigung + bewegung.y * 0.006).clamp(0.12, std::f32::consts::FRAC_PI_2);
    }
    fn bewegen(&mut self, feld: Rect, von: egui::Pos2, nach: egui::Pos2, zoom: f32, winkel: f32) {
        let [west, sued, ost, nord] = Self::grenzen();
        let anker = self.boden(feld, von) * self.breite;
        let maximum = (ost - west).max((nord - sued) * feld.aspect_ratio()) * 2.;
        let gewuenscht = self.breite / zoom;
        self.breite = gewuenscht.clamp(Self::MIN_BREITE, maximum.max(6000.));
        self.drehung += winkel;
        let versatz = self.boden(feld, nach) * self.breite;
        self.ziel += anker - versatz;
        if self.perspektive && gewuenscht < Self::MIN_BREITE {
            let strahl = versatz - self.zum_auge() * self.abstand(feld);
            self.ziel += strahl * (Self::MIN_BREITE / gewuenscht).ln();
        }
        self.ziel.x = self.ziel.x.clamp(west, ost);
        self.ziel.y = self.ziel.y.clamp(sued, nord);
    }
    fn karte(&mut self, ui: &egui::Ui, antwort: &egui::Response) {
        let bewegung = antwort.drag_delta();
        if antwort.dragged_by(egui::PointerButton::Primary) {
            self.drehen(bewegung);
        }
        if let Some(ort) = antwort.interact_pointer_pos().or(antwort.hover_pos()) {
            if antwort.dragged_by(egui::PointerButton::Secondary)
                || antwort.dragged_by(egui::PointerButton::Middle)
            {
                self.bewegen(antwort.rect, ort - bewegung, ort, 1., 0.);
            }
            if antwort.hovered() {
                let delta = ui.input(|eingabe| eingabe.smooth_scroll_delta.y);
                if delta != 0. {
                    self.bewegen(antwort.rect, ort, ort, (delta * 0.004).exp(), 0.);
                }
            }
        }
    }
}

struct Sunmap {
    monumente: bool,
    denkmal: String,
    denkmal_status: String,
    touch: touch::Gesten,
    mobil: bool,
    menue: bool,
    messort: Option<(egui::Pos2, Rect, Mat4)>,
    messung: Option<messung::Messung>,
    lesen: Option<std::sync::mpsc::Receiver<[f32; 2]>>,
    werte: Option<[f32; 2]>,
    skala: Option<[f32; 2]>,
    skala_lesen: Option<std::sync::mpsc::Receiver<Option<[f32; 2]>>>,
    lader: web::Lader,
    wolke: Option<Arc<daten::Wolke>>,
    kacheln: Option<daten::Ausschnitt>,
    gebiet_wechseln: bool,
    limit: usize,
    qualitaet: qualitaet::Qualitaet,
    detailradius: f32,
    sichtradius: f32,
    groesse: f32,
    meldung: String,
    kamera: Kamera,
    wahl: Wahl,
    zuletzt: Option<Wahl>,
    tage: Vec<Tag>,
    proben: Vec<Probe>,
    vorschau: Option<(Filter, egui::TextureHandle)>,
    auswahl: Filter,
    karte: egui::TextureHandle,
    richtungen: Vec<[f32; 5]>,
    energie: bool,
    farbe: Farbe,
    fortschritt: usize,
    maximum: [f32; 2],
}

fn zeitspalten(index: usize, minuten: usize) -> std::ops::Range<usize> {
    index * 1440 / minuten..(index + 1) * 1440 / minuten
}

#[test]
fn jahreskarte_ohne_luecken() {
    for minuten in [1380, 1440, 1500] {
        assert!((0..minuten / 5)
            .flat_map(|index| zeitspalten(index, minuten))
            .eq(0..288));
    }
}

fn jahresbild(
    ctx: &egui::Context,
    tage: &[Tag],
    proben: &[Probe],
    filter: Option<Filter>,
) -> egui::TextureHandle {
    let mut bild = egui::ColorImage::new([288, 365], Color32::from_gray(45));
    let mut spalte = 0;
    for probe in proben {
        if probe.minute == 0 {
            spalte = 0;
        }
        let winkel = probe.hoehe;
        let farben = [
            (-15., [18., 29., 55.]),
            (-6., [134., 82., 131.]),
            (0., [255., 145., 85.]),
            (8., [255., 210., 105.]),
            (65., [255., 242., 185.]),
        ];
        let paar = farben
            .windows(2)
            .find(|paar| winkel <= paar[1].0)
            .unwrap_or(&farben[3..]);
        let anteil = ((winkel - paar[0].0) / (paar[1].0 - paar[0].0)).clamp(0., 1.);
        let kanal =
            |index: usize| (paar[0].1[index] * (1. - anteil) + paar[1].1[index] * anteil) as u8;
        let farbe = Color32::from_rgb(kanal(0), kanal(1), kanal(2));
        if let Some(wahl) = filter {
            bild[(probe.minute / 5, 364 - probe.tag)] = if wahl.enthaelt(probe) {
                farbe
            } else {
                farbe.gamma_multiply(0.24)
            };
        } else {
            for index in zeitspalten(spalte, tage[probe.tag].minuten() as usize) {
                bild[(index, 364 - probe.tag)] = farbe;
            }
        }
        spalte += 1;
    }
    ctx.load_texture("Jahreskarte", bild, egui::TextureOptions::LINEAR)
}

fn bereich(
    ui: &mut egui::Ui,
    name: &str,
    werte: &mut [usize; 2],
    (max, schritt): (usize, usize),
    umlauf: bool,
    format: impl Fn(usize) -> String + Copy,
    lesen: impl Fn(&str) -> Option<f64> + Copy,
) -> bool {
    ui.horizontal(|ui| {
        ui.label(name);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            for nummer in [1, 0] {
                let grenzen = if umlauf {
                    0..=max
                } else if nummer == 0 {
                    0..=werte[1]
                } else {
                    werte[0]..=max
                };
                ui.add(
                    egui::DragValue::new(&mut werte[nummer])
                        .range(grenzen)
                        .speed(schritt as f64)
                        .custom_formatter(move |wert, _| format(wert as usize))
                        .custom_parser(lesen),
                );
                werte[nummer] = (werte[nummer] as f64 / schritt as f64).round() as usize * schritt;
                if nummer == 1 {
                    ui.label("bis");
                }
            }
        });
    });
    let (feld, antwort) = ui.allocate_exact_size(
        Vec2::new(
            230.,
            if ui.spacing().interact_size.y >= 44. {
                44.
            } else {
                22.
            },
        ),
        Sense::click_and_drag(),
    );
    let spur = feld.shrink2(Vec2::new(8., 0.));
    let ort = |wert: usize| {
        pos2(
            spur.left() + spur.width() * wert as f32 / max as f32,
            spur.center().y,
        )
    };
    let id = antwort.id.with("griff");
    let mut griff = ui.data(|daten| daten.get_temp::<usize>(id).unwrap_or(0));
    let gedrueckt = antwort.is_pointer_button_down_on();
    if gedrueckt && ui.input(|eingabe| eingabe.pointer.any_pressed()) {
        antwort.request_focus();
        if let Some(position) = antwort.interact_pointer_pos() {
            griff = usize::from(position.x > (ort(werte[0]).x + ort(werte[1]).x) * 0.5);
            if werte[0] > werte[1] {
                griff = 1 - griff;
            }
            if werte[0] == werte[1] && werte[0] == max {
                griff = 0;
            }
        }
    }
    if gedrueckt {
        if let Some(position) = antwort.interact_pointer_pos() {
            let anteil = ((position.x - spur.left()) / spur.width()).clamp(0., 1.);
            werte[griff] = (anteil * (max / schritt) as f32).round() as usize * schritt;
        }
    }
    if antwort.has_focus() {
        ui.input(|eingabe| {
            if eingabe.key_pressed(egui::Key::Space) {
                griff = 1 - griff;
            }
            if eingabe.key_pressed(egui::Key::ArrowLeft) {
                werte[griff] = werte[griff].saturating_sub(schritt);
            }
            if eingabe.key_pressed(egui::Key::ArrowRight) {
                werte[griff] = (werte[griff] + schritt).min(max);
            }
        });
    }
    if !umlauf && werte[0] > werte[1] {
        werte[griff] = werte[1 - griff];
    }
    ui.data_mut(|daten| daten.insert_temp(id, griff));
    let linie = |von, bis, farbe| {
        ui.painter()
            .line_segment([ort(von), ort(bis)], Stroke::new(4., farbe));
    };
    linie(0, max, Color32::from_gray(66));
    if werte[0] <= werte[1] {
        linie(werte[0], werte[1], MINT)
    } else {
        linie(0, werte[1], MINT);
        linie(werte[0], max, MINT)
    }
    for (nummer, &wert) in werte.iter().enumerate() {
        ui.painter().circle(
            ort(wert),
            6.,
            if antwort.has_focus() && griff == nummer {
                GOLD
            } else {
                Color32::WHITE
            },
            Stroke::new(1., Color32::BLACK),
        );
    }
    antwort.on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
    gedrueckt
}

impl Sunmap {
    #[cfg(target_arch = "wasm32")]
    fn neu(cc: &eframe::CreationContext<'_>) -> Self {
        let gpu = cc.wgpu_render_state.as_ref().unwrap();
        let adapter = gpu.adapter.get_info();
        eprintln!("Sunmap: {}", adapter.name);
        let mut grafik = gpu::Grafik::neu(&gpu.device, gpu.target_format);
        grafik.repaint = Some(cc.egui_ctx.clone());
        gpu.renderer.write().callback_resources.insert(grafik);
        let ctx = &cc.egui_ctx;
        ctx.set_theme(egui::Theme::Dark);
        let mut stil = (*ctx.style()).clone();
        stil.spacing.item_spacing = Vec2::new(8., 8.);
        stil.spacing.interact_size.y = 26.;
        stil.spacing.slider_width = 165.;
        stil.visuals.panel_fill = Color32::from_rgb(19, 26, 29);
        stil.visuals.selection.bg_fill = Color32::from_rgb(37, 98, 86);
        ctx.set_style(stil);
        let tage = Tag::jahr();
        let proben = sonne::proben(&tage);
        let karte = jahresbild(ctx, &tage, &proben, None);
        Self {
            monumente: false,
            denkmal: String::new(),
            denkmal_status: String::new(),
            menue: false,
            touch: Default::default(),
            mobil: false,
            lader: web::starten(ctx.clone()),
            messort: None,
            messung: None,
            lesen: None,
            werte: None,
            skala: None,
            skala_lesen: None,
            wolke: None,
            kacheln: None,
            gebiet_wechseln: false,
            limit: 16,
            qualitaet: qualitaet::Qualitaet::neu(adapter.device_type),
            detailradius: 500.,
            sichtradius: 0.,
            groesse: 1.,
            meldung: String::new(),
            kamera: Kamera::neu(web::ziel()),
            wahl: Wahl {
                tag: 171,
                minute: 960,
                filter: u32::MAX,
                ..Default::default()
            },
            zuletzt: None,
            tage,
            proben,
            vorschau: None,
            auswahl: Filter::default(),
            karte,
            richtungen: vec![],
            fortschritt: 0,
            maximum: [0.; 2],
            energie: false,
            farbe: Farbe::Farbig,
        }
    }
    fn kalender(&mut self, ui: &mut egui::Ui) {
        let (feld, antwort) = ui.allocate_exact_size(Vec2::splat(230.), Sense::click_and_drag());
        if let Some(ort) = antwort.interact_pointer_pos() {
            let anteil = (ort - feld.min) / feld.width();
            self.wahl.tag = ((1. - anteil.y).clamp(0., 1.) * 364.).round() as usize;
            self.wahl.minute =
                (anteil.x.clamp(0., 1.) * (self.tage[self.wahl.tag].minuten() - 5) as f32 / 5.)
                    .round() as i64
                    * 5;
        }
        let pinsel = ui.painter();
        pinsel.image(
            self.karte.id(),
            feld,
            Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
            Color32::WHITE,
        );
        let ort = |rechts: f32, hoch: f32| {
            pos2(
                feld.left() + rechts * feld.width(),
                feld.bottom() - hoch * feld.height(),
            )
        };
        for reihe in 0..13 {
            let hoch = (reihe as f32 + 0.5) / 13.;
            let tag = &self.tage[(hoch * 364.) as usize];
            for spalte in 0..13 {
                let rechts = (spalte as f32 + 0.5) / 13.;
                let [az, grad] = stand(tag.start + ((tag.ende - tag.start) as f32 * rechts) as i64);
                if grad <= 0. {
                    continue;
                }
                let winkel = (az - sonne::standort().nord).to_radians() as f32
                    - std::f32::consts::FRAC_PI_2
                    - self.kamera.drehung;
                let pfeil = Vec2::angled(winkel) * 9. * (grad.to_radians().cos() as f32);
                pinsel.arrow(
                    ort(rechts, hoch) - pfeil / 2.,
                    pfeil,
                    Stroke::new(1., Color32::from_black_alpha(154)),
                );
            }
        }
        let hoch = self.wahl.tag as f32 / 364.;
        let tag = &self.tage[self.wahl.tag];
        let rechts = self.wahl.minute as f32 / (tag.minuten() - 5) as f32;
        pinsel.line_segment(
            [ort(0., hoch), ort(1., hoch)],
            Stroke::new(1.5, Color32::WHITE),
        );
        pinsel.line_segment(
            [ort(rechts, 0.), ort(rechts, 1.)],
            Stroke::new(1., Color32::WHITE),
        );
        pinsel.circle(
            ort(rechts, hoch),
            5.,
            Color32::BLACK,
            Stroke::new(2., Color32::WHITE),
        );
    }
    fn rechner(&mut self, ui: &mut egui::Ui) {
        let filter = &mut self.auswahl;
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.energie, false, "Sonnenstunden");
            ui.selectable_value(&mut self.energie, true, "Sonnenenergie");
        });
        if self.energie {
            ui.small("Direktstrahlung · horizontal · klarer Himmel");
        }
        if self
            .vorschau
            .as_ref()
            .is_none_or(|(vorher, _)| vorher != filter)
        {
            self.vorschau = Some((
                *filter,
                jahresbild(ui.ctx(), &self.tage, &self.proben, Some(*filter)),
            ));
        }
        let (feld, _) = ui.allocate_exact_size(Vec2::new(230., 145.), Sense::hover());
        let pinsel = ui.painter();
        pinsel.image(
            self.vorschau.as_ref().unwrap().1.id(),
            feld,
            Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
            Color32::WHITE,
        );
        for (anteil, text) in [(0.25, "06"), (0.5, "12"), (0.75, "18")] {
            let rechts = feld.left() + anteil * feld.width();
            pinsel.line_segment(
                [pos2(rechts, feld.top()), pos2(rechts, feld.bottom())],
                Stroke::new(1., Color32::from_black_alpha(60)),
            );
            pinsel.text(
                pos2(rechts, feld.bottom() - 2.),
                egui::Align2::CENTER_BOTTOM,
                text,
                egui::FontId::monospace(11.),
                Color32::WHITE,
            );
        }
        for (monat, text) in [(0.04, "Jan"), (0.54, "Jul"), (0.96, "Dez")] {
            pinsel.text(
                pos2(feld.left() + 4., feld.bottom() - monat * feld.height()),
                egui::Align2::LEFT_CENTER,
                text,
                egui::FontId::monospace(10.),
                Color32::WHITE,
            );
        }
        let mut ziehen = bereich(
            ui,
            "Jahr",
            &mut filter.tage,
            (364, 1),
            true,
            |tag| datum(self.tage[tag].start)[..6].to_string(),
            |text| {
                let (tag, monat) = text.trim().trim_end_matches('.').split_once('.')?;
                let datum =
                    chrono::NaiveDate::from_ymd_opt(2026, monat.parse().ok()?, tag.parse().ok()?)?;
                Some(chrono::Datelike::ordinal0(&datum) as f64)
            },
        );
        ziehen |= bereich(
            ui,
            "Ortszeit",
            &mut filter.minuten,
            (1440, 5),
            true,
            |minute| format!("{:02}:{:02}", minute / 60, minute % 60),
            |text| {
                let (stunden, minuten) = text.trim().split_once(':')?;
                let (stunden, minuten) =
                    (stunden.parse::<u16>().ok()?, minuten.parse::<u16>().ok()?);
                (minuten < 60 && (stunden < 24 || (stunden == 24 && minuten == 0)))
                    .then(|| (stunden * 60 + minuten) as f64)
            },
        );
        ziehen |= bereich(
            ui,
            "Sonnenhöhe",
            &mut filter.grad,
            (90, 1),
            false,
            |grad| format!("{grad}°"),
            |text| text.trim().trim_end_matches('°').parse().ok(),
        );
        ui.horizontal(|ui| {
            ui.selectable_value(&mut filter.phase, Phase::Beide, "Beide");
            ui.selectable_value(&mut filter.phase, Phase::Steigend, "Steigend");
            ui.selectable_value(&mut filter.phase, Phase::Fallend, "Fallend");
        });
        if ui.button("Filter zurücksetzen").clicked() {
            *filter = Filter::default();
        }
        if !ziehen {
            self.wahl.rechner = *filter;
        }
    }
    fn bedienung(&mut self, ui: &mut egui::Ui) {
        let logo = RichText::new("Sunmap").size(25.).color(MINT);
        if ui
            .add(egui::Label::new(logo).sense(Sense::click()))
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text("Sunmap neu laden")
            .clicked()
        {
            web::neu_laden();
        }
        ui.label(web::titel());
        ui.separator();
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.farbe, Farbe::Farbig, "Farbig");
            ui.selectable_value(&mut self.farbe, Farbe::Hoehe, "Höhe");
            ui.selectable_value(&mut self.farbe, Farbe::Sonne, "Sonne");
        });
        let modi = |ui: &mut egui::Ui| {
            for (nummer, name) in MODI.iter().enumerate() {
                ui.selectable_value(&mut self.wahl.modus, nummer, *name);
            }
        };
        if self.mobil {
            ui.horizontal_wrapped(modi);
        } else {
            ui.vertical(modi);
        }
        ui.checkbox(&mut self.monumente, "Monumente")
            .on_hover_text("Baudenkmäler des Bayerischen Landesamts für Denkmalpflege");
        if self.monumente && !self.denkmal_status.is_empty() {
            ui.small(&self.denkmal_status);
        }
        if !self.meldung.is_empty() {
            ui.colored_label(GOLD, &self.meldung);
            if ui.button("Erneut laden").clicked() {
                self.kacheln = None;
                self.meldung.clear();
            }
        }
        ui.separator();
        if self.mobil {
            self.einstellungen(ui);
        } else {
            egui::ScrollArea::vertical()
                .id_salt(self.wahl.modus)
                .show(ui, |ui| self.einstellungen(ui));
        }
    }

    fn mobilmenue(&mut self, ctx: &egui::Context) -> Rect {
        let bild = ctx.screen_rect();
        let hoehe = if self.menue {
            (bild.height() * 0.58).min(470.)
        } else {
            56.
        };
        let pos = bild.left_bottom() - egui::vec2(0., hoehe);
        egui::Area::new("mobile_steuerung".into())
            .fixed_pos(pos)
            .movable(false)
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(ui.visuals().panel_fill)
                    .inner_margin(6)
                    .show(ui, |ui| {
                        let groesse = egui::vec2(bild.width() - 12., hoehe - 12.);
                        ui.set_min_size(groesse);
                        ui.set_max_size(groesse);
                        ui.spacing_mut().interact_size = egui::vec2(44., 44.);
                        ui.spacing_mut().button_padding = egui::vec2(8., 12.);
                        ui.spacing_mut().item_spacing = egui::vec2(5., 4.);
                        let offen = self.menue;
                        let status = if self.meldung.is_empty() {
                            MODI[self.wahl.modus]
                        } else {
                            "Hinweis"
                        };
                        let titel = if offen {
                            "Steuerung schließen".to_owned()
                        } else {
                            format!("{status}  ·  Steuerung")
                        };
                        let griff = ui.add_sized(
                            [groesse.x, 44.],
                            egui::Button::new(RichText::new(titel).color(MINT))
                                .sense(Sense::click_and_drag()),
                        );
                        let gewischt = griff.dragged()
                            && ui.input(|eingabe| {
                                let delta = eingabe
                                    .pointer
                                    .interact_pos()
                                    .zip(eingabe.pointer.press_origin())
                                    .map_or(0., |(jetzt, start)| jetzt.y - start.y);
                                if offen {
                                    delta > 24.
                                } else {
                                    delta < -24.
                                }
                            });
                        if griff.clicked() || gewischt {
                            self.menue = !offen;
                            ctx.request_repaint();
                        }
                        if offen {
                            egui::ScrollArea::vertical()
                                .id_salt("mobil")
                                .max_height((groesse.y - 48.).max(1.))
                                .show(ui, |ui| self.bedienung(ui));
                        }
                    });
            });
        Rect::from_min_max(bild.min, pos2(bild.right(), pos.y))
    }

    fn denkmal_anzeigen(ui: &mut egui::Ui, text: &str) {
        ui.set_max_width(234.);
        egui::ScrollArea::vertical()
            .id_salt("denkmal")
            .max_height(150.)
            .show(ui, |ui| {
                let mut zeilen = text.lines();
                ui.colored_label(GOLD, zeilen.next().unwrap_or_default());
                for zeile in zeilen {
                    ui.label(zeile);
                }
            });
    }

    fn einstellungen(&mut self, ui: &mut egui::Ui) {
        if !self.mobil {
            ui.allocate_ui(Vec2::new(234., 150.), |ui| {
                ui.set_min_height(150.);
                ui.spacing_mut().item_spacing.y = 3.;
                if self.monumente && !self.denkmal.is_empty() {
                    Self::denkmal_anzeigen(ui, &self.denkmal);
                } else if let Some(messung) = &self.messung {
                    messung.anzeigen(ui, self.werte);
                    if self.wahl.modus == 2 && self.fortschritt < self.richtungen.len() {
                        ui.small(format!(
                            "Berechnung · {} %",
                            100 * self.fortschritt / self.richtungen.len()
                        ));
                    }
                } else {
                    ui.colored_label(MINT, "Flächenmessung · 2 × 2 m");
                    ui.small("Keine Detailfläche ausgewählt");
                }
            });
            ui.separator();
        }
        if self.wahl.modus == 2 {
            self.rechner(ui);
        }
        if self.wahl.modus == 1 {
            let vorher = self.wahl.tag;
            ui.label(RichText::new(datum(self.tage[self.wahl.tag].start)).color(GOLD));
            self.kalender(ui);
            let verschoben = ui
                .add(
                    Slider::new(&mut self.wahl.tag, 0..=364)
                        .show_value(false)
                        .text("Datum"),
                )
                .changed();
            if vorher != self.wahl.tag && verschoben {
                let minute = self.tage[vorher].ortsminute(self.wahl.minute);
                self.wahl.minute = self.tage[self.wahl.tag].seit_mitternacht(minute);
            }
            let tag = &self.tage[self.wahl.tag];
            self.wahl.minute = self.wahl.minute.min(tag.minuten() - 5);
            ui.add(
                Slider::new(&mut self.wahl.minute, 0..=tag.minuten() - 5)
                    .step_by(5.)
                    .show_value(false)
                    .text("Zeit"),
            );
            let ms = tag.start + self.wahl.minute * 60000;
            let [az, grad] = stand(ms);
            ui.label(RichText::new(zeit(ms)).color(GOLD));
            ui.label(format!("Höhe {grad:.1}°    Azimut {az:.0}°"));
            ui.small(format!("Auf {}   Unter {}", zeit(tag.auf), zeit(tag.unter)));
        }
        ui.separator();
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.kamera.perspektive, true, "Perspektive");
            ui.selectable_value(&mut self.kamera.perspektive, false, "Orthografisch");
        });
        ui.horizontal(|ui| {
            if ui.button("Ort").clicked() {
                self.kamera = Kamera::neu(web::ziel())
            }
            if ui.button("Nord").clicked() {
                self.kamera.draufsicht();
            }
            if ui.button("Gesamt").clicked() {
                let [west, sued, ost, nord] = Kamera::grenzen();
                let format = ui.ctx().screen_rect();
                let breite = if self.mobil {
                    format.width()
                } else {
                    format.width() - 256.
                };
                self.kamera.draufsicht();
                self.kamera.ziel = Vec3::new((west + ost) / 2., (sued + nord) / 2., 0.);
                self.kamera.breite =
                    (ost - west).max((nord - sued) * breite / format.height()) * 1.1;
            }
        });
        if self.wahl.modus == 2 {
            self.gebiet_wechseln |= ui
                .button("Ausschnitt übernehmen")
                .on_hover_text("Analysegebiet auf die aktuelle Kameraposition setzen")
                .clicked();
        }
        let vorher = (self.limit, self.detailradius);
        ui.collapsing("Darstellung", |ui| {
            use qualitaet::Modus;
            ui.label("Qualität");
            ui.horizontal_wrapped(|ui| {
                ui.selectable_value(&mut self.qualitaet.modus, Modus::Auto, "Auto");
                ui.selectable_value(&mut self.qualitaet.modus, Modus::Manuell, "Manuell");
                ui.selectable_value(&mut self.qualitaet.modus, Modus::Original, "Original")
                    .on_hover_text("100 % Originalpunkte. Große Gebiete benötigen viel Speicher.");
            });
            match self.qualitaet.modus {
                Modus::Auto => {
                    let fps = self
                        .qualitaet
                        .fps
                        .map_or(String::new(), |fps| format!(" · zuletzt {fps:.0} FPS"));
                    ui.small(format!("{:.2}×{fps}", self.qualitaet.faktor));
                }
                Modus::Original => {
                    ui.small("100 % Originalpunkte");
                }
                Modus::Manuell => {
                    ui.add(
                        Slider::new(&mut self.qualitaet.manuell, 2.0..=8.)
                            .step_by(0.25)
                            .suffix("×"),
                    );
                }
            }
            if self.wahl.modus != 0 {
                ui.label("Detailkacheln Sonnenanalyse");
                ui.add(Slider::new(&mut self.limit, 1..=100));
                ui.label("Detailradius Sonnenanalyse");
                ui.add(
                    Slider::new(&mut self.detailradius, 50.0..=3000.0)
                        .logarithmic(true)
                        .step_by(10.)
                        .suffix(" m"),
                );
            }
            ui.small(format!("Sichtradius: {:.0} m", self.sichtradius));
            ui.label("Punktgröße");
            ui.add(Slider::new(&mut self.groesse, 0.2..=2.5).suffix("×"));
            let mut sonstige = u32::MAX;
            for (code, name) in [
                (2, "Boden"),
                (6, "Gebäude"),
                (14, "Stromleitungen"),
                (15, "Strommasten"),
                (20, "Vegetation"),
                (22, "Klasse 22"),
            ] {
                sonstige &= !(1 << code);
                let mut aktiv = self.wahl.filter & (1 << code) != 0;
                if ui.checkbox(&mut aktiv, name).changed() {
                    self.wahl.filter ^= 1 << code
                }
            }
            let mut aktiv = self.wahl.filter & sonstige != 0;
            if ui.checkbox(&mut aktiv, "Sonstige Klassen").changed() {
                self.wahl.filter ^= sonstige;
            }
            if self.wahl.filter != u32::MAX && ui.button("Alle Klassen anzeigen").clicked() {
                self.wahl.filter = u32::MAX;
            }
        });
        self.gebiet_wechseln |= vorher != (self.limit, self.detailradius);
        if let Some(wolke) = &self.wolke {
            if self.wahl.modus == 0 {
                ui.small(format!(
                    "{} Punkte geladen",
                    wolke
                        .kacheln
                        .iter()
                        .map(|teil| teil.punkte.len())
                        .sum::<usize>()
                ));
            } else {
                ui.small(format!("{} Detailpunkte", wolke.fein));
            }
            if self.wahl.modus != 0 && wolke.fein > 0 {
                ui.small("Gedämpfte Bereiche: außerhalb der Analyse");
            }
        }
    }
}

#[cfg(target_arch = "wasm32")]
impl eframe::App for Sunmap {
    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        let gpu = frame.wgpu_render_state().unwrap();
        if let Some(lesen) = &self.lesen {
            let _ = gpu.device.poll(wgpu::Maintain::Poll);
            match lesen.try_recv() {
                Ok(werte) => {
                    self.werte = Some(werte);
                    self.lesen = None;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => ctx.request_repaint(),
                Err(_) => self.lesen = None,
            }
        }
        let neue_wolke = self.lader.ausgabe.take();
        let gebiet_neu = neue_wolke.is_some();
        let vorher = self.monumente;
        if let Some(wolke) = neue_wolke {
            self.meldung = wolke.meldung.clone();
            let gleiche_details = self
                .wolke
                .as_ref()
                .is_some_and(|alt| alt.analyse_ids().eq(wolke.analyse_ids()));
            self.wolke = Some(wolke);
            self.messort = None;
            self.messung = None;
            self.lesen = None;
            self.werte = None;
            if !gleiche_details {
                self.zuletzt = None
            }
        }
        let format = ctx.screen_rect();
        self.mobil = format.width() < 560.
            || (format.height() < 560. && ctx.input(|eingabe| eingabe.has_touch_screen()));
        if web::touchgeraet() {
            self.mobil = true;
        }
        let frei = if self.mobil {
            self.mobilmenue(ctx)
        } else {
            self.menue = false;
            egui::SidePanel::left("steuerung")
                .exact_width(256.)
                .resizable(false)
                .show(ctx, |ui| self.bedienung(ui));
            format
        };
        if vorher != self.monumente || (self.monumente && gebiet_neu) {
            let mut ids = Vec::new();
            if self.monumente {
                if let Some(wolke) = &self.wolke {
                    ids.extend(wolke.kacheln.iter().map(|teil| teil.id as u32));
                }
            } else {
                web::denkmal_info(None);
                self.denkmal.clear();
            }
            web::denkmal_gebiet(&ids);
        }
        if self.monumente || vorher {
            let masken = web::denkmal_masken();
            if masken.length() > 0 {
                let mut renderer = gpu.renderer.write();
                let grafik = renderer
                    .callback_resources
                    .get_mut::<gpu::Grafik>()
                    .unwrap();
                for index in (0..masken.length()).step_by(2) {
                    let id = masken.get(index).as_f64().unwrap() as usize;
                    let daten = js_sys::Uint8Array::new(&masken.get(index + 1)).to_vec();
                    grafik.monumente(&gpu.device, &gpu.queue, id, &daten);
                }
            }
            let status = web::denkmal_status();
            if self.denkmal_status != status {
                self.denkmal_status = status;
                ctx.request_repaint();
            }
        }
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(Color32::from_rgb(9, 15, 18)))
            .show(ctx, |ui| {
                let (feld, antwort) = ui.allocate_exact_size(
                    ui.available_size().max(Vec2::splat(1.)),
                    Sense::click_and_drag(),
                );
                let eingabe = feld.intersect(frei);
                let beruehrung = self.touch.steuern(ctx, feld, eingabe, &mut self.kamera);
                if !beruehrung && !self.menue {
                    self.kamera.karte(ui, &antwort);
                }
                if let Some(wolke) = &self.wolke {
                    self.kamera.bodenabstand_sichern(feld, wolke);
                }
                let aktualisieren = web::aktualisieren(self.kamera.ziel);
                let radius =
                    self.kamera.boden(feld, feld.right_top()).length() * self.kamera.breite;
                self.sichtradius = radius;
                let ziel = [self.kamera.ziel.x, self.kamera.ziel.y];
                let matrix = self.kamera.matrix(feld);
                let budget = self.qualitaet.budget(
                    matrix,
                    ctx.input(|eingabe| eingabe.time),
                    self.mobil,
                    feld.width() / self.kamera.breite,
                    ctx.pixels_per_point(),
                );
                if let Some(pause) = budget.repaint {
                    ctx.request_repaint_after(pause);
                }
                let bereich = self.kamera.kartenbereich(feld, radius);
                let mut ids = daten::Ausschnitt::karte(bereich, matrix, budget.laden);
                if budget.bewegt {
                    if let Some(alt) = &self.kacheln {
                        ids.punkte_behalten(alt);
                    }
                }
                if self.mobil && self.qualitaet.modus == qualitaet::Modus::Auto {
                    ids.mobil_begrenzen();
                }
                if self.wahl.modus != 0 {
                    if self.wahl.modus == 2 && !self.gebiet_wechseln {
                        if let Some(alt) = &self.kacheln {
                            ids.analyse_behalten(alt);
                        }
                    }
                    ids = ids.mit_analyse(ziel, radius, self.limit, self.detailradius);
                }
                self.gebiet_wechseln = false;
                if aktualisieren || self.kacheln.as_ref() != Some(&ids) {
                    self.lader.anfordern(ids.clone());
                    self.kacheln = Some(ids)
                }
                let Some(wolke) = self.wolke.clone() else {
                    ui.painter().text(
                        feld.center(),
                        egui::Align2::CENTER_CENTER,
                        "Lade Messpunkte …",
                        egui::FontId::proportional(18.),
                        MINT,
                    );
                    return;
                };
                let wartet = self.wahl.modus != 0
                    && self
                        .kacheln
                        .as_ref()
                        .is_some_and(|plan| !wolke.analyse_ids().eq(plan.ids.iter().copied()));
                let ohne_details = wolke.fein == 0 || wartet;
                let neu = !wartet && self.zuletzt.as_ref() != Some(&self.wahl);
                if neu {
                    self.zuletzt = Some(self.wahl.clone());
                    self.fortschritt = 0;
                    let tag = &self.tage[self.wahl.tag];
                    self.richtungen = match self.wahl.modus {
                        1 => {
                            let [az, grad] = stand(tag.start + self.wahl.minute * 60000);
                            if grad > 0. {
                                vec![sonne::richtung(az, grad, 1., 0.)]
                            } else {
                                vec![]
                            }
                        }
                        2 => sonne::bilanz(&self.proben, self.wahl.rechner),
                        _ => vec![],
                    };
                    if ohne_details {
                        self.richtungen.clear()
                    }
                    self.maximum = std::array::from_fn(|index| {
                        self.richtungen.iter().map(|wert| wert[3 + index]).sum()
                    });
                }
                let energie = self.wahl.modus == 2 && self.energie;
                let maximum = self.maximum[energie as usize];
                let paket = (6_000_000 / wolke.fein.max(1)).clamp(1, 12);
                let ende = if wartet {
                    self.fortschritt
                } else {
                    (self.fortschritt + paket).min(self.richtungen.len())
                };
                let sonnen = self.richtungen[self.fortschritt..ende].to_vec();
                let ergebnis_ausstehend = neu || !sonnen.is_empty();
                self.fortschritt = ende;
                let bild = gpu::Bild {
                    kamera: matrix.to_cols_array_2d(),
                    pixel: [
                        1. / feld.width(),
                        1. / feld.height(),
                        feld.width() / self.kamera.breite,
                        maximum,
                    ],
                    gebiet: gpu::schattengebiet(&wolke),
                    licht: [0.; 4],
                    lod: [budget.zeichnen, f32::from(ohne_details), self.groesse, 0.],
                    optionen: [
                        u32::from(self.monumente),
                        self.farbe.shader(self.wahl.modus, self.energie),
                        0,
                        self.wahl.filter,
                    ],
                };
                ui.painter().add(egui_wgpu::Callback::new_paint_callback(
                    feld,
                    gpu::Auftrag {
                        bild,
                        wolke: wolke.clone(),
                        neu,
                        sonnen,
                    },
                ));
                let maus = self.touch.messpunkt.or_else(|| {
                    if beruehrung || self.mobil {
                        None
                    } else {
                        antwort.hover_pos()
                    }
                });
                let ort = maus.map(|maus| (maus, feld, matrix));
                let ort = ort.filter(|_| !web::laedt());
                let ort = ort.filter(|_| !wartet);
                if neu || vorher != self.monumente || ort != self.messort {
                    self.messort = ort;
                    self.lesen = None;
                    self.werte = None;
                    self.messung = ort.and_then(|(maus, _, _)| {
                        messung::Messung::suchen(
                            &wolke,
                            matrix,
                            feld,
                            maus,
                            self.wahl.filter,
                            self.monumente,
                        )
                    });
                    ctx.request_repaint();
                }
                if antwort.hovered() {
                    ctx.set_cursor_icon(egui::CursorIcon::Crosshair);
                }
                if self.monumente && (self.mobil || antwort.hovered() || gebiet_neu) {
                    let info = web::denkmal_info(self.messung.as_ref());
                    if info != self.denkmal {
                        self.denkmal = info;
                        ctx.request_repaint();
                    }
                }
                if let Some(messung) = &self.messung {
                    messung.markieren(ui.painter(), matrix, feld);
                    if let Some(punkt) = self.touch.messpunkt.filter(|_| self.mobil && !self.menue)
                    {
                        let rechts = punkt.x < feld.left() + 275. && feld.width() > 560.;
                        let links = if rechts {
                            feld.right() - 274.
                        } else {
                            feld.left() + 8.
                        };
                        let oben =
                            if !rechts && punkt.y < feld.top() + 205. && eingabe.height() > 465. {
                                eingabe.bottom() - 278.
                            } else {
                                feld.top() + 60.
                            };
                        let position = pos2(links, oben);
                        egui::Area::new("messkarte".into())
                            .fixed_pos(position)
                            .movable(false)
                            .order(egui::Order::Foreground)
                            .show(ctx, |ui| {
                                egui::Frame::new()
                                    .fill(Color32::from_black_alpha(222))
                                    .inner_margin(8)
                                    .corner_radius(6.)
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            ui.vertical(|ui| {
                                                if self.denkmal.is_empty() {
                                                    messung.anzeigen(ui, self.werte);
                                                } else {
                                                    Self::denkmal_anzeigen(ui, &self.denkmal);
                                                }
                                            });
                                            if ui
                                                .add_sized([44., 44.], egui::Button::new("×"))
                                                .on_hover_text("Messung schließen")
                                                .clicked()
                                            {
                                                self.touch.messpunkt = None;
                                            }
                                        });
                                    });
                            });
                    }
                    if self.wahl.modus == 2
                        && !ohne_details
                        && messung
                            .punkte
                            .iter()
                            .all(|&(block, _)| wolke.kacheln[block].fein)
                        && ende == self.richtungen.len()
                        && self.werte.is_none()
                        && self.lesen.is_none()
                    {
                        if ergebnis_ausstehend {
                            ctx.request_repaint();
                        } else {
                            self.lesen = gpu
                                .renderer
                                .read()
                                .callback_resources
                                .get::<gpu::Grafik>()
                                .unwrap()
                                .mittelwert(
                                    &gpu.device,
                                    &gpu.queue,
                                    &wolke,
                                    &messung.punkte,
                                    ctx.clone(),
                                );
                            if self.lesen.is_some() {
                                ctx.request_repaint();
                            }
                        }
                    }
                }
                if !wartet && ende < self.richtungen.len() {
                    ctx.request_repaint();
                }
                let feld = eingabe;
                let mut legendenabstand = 0.;
                if !wolke.kacheln.is_empty() {
                    let farbig = self.farbe == Farbe::Farbig;
                    let mit_bild =
                        farbig && wolke.kacheln.iter().any(|teil| teil.luftbild.is_some());
                    let fehlt = farbig && wolke.kacheln.iter().any(|teil| teil.luftbild.is_none());
                    let daten = if mit_bild {
                        "Laserscan + DOP20"
                    } else {
                        "Laserscan"
                    };
                    let mut text =
                        format!("© Bayerische Vermessungsverwaltung · {daten} · CC BY 4.0");
                    if self.monumente {
                        text.push_str(" · Monumente © BLfD");
                    }
                    if fehlt {
                        text.push_str("\nLuftbild fehlt · Ersatz: Höhe");
                    }
                    let farbe = Color32::from_gray(238);
                    let label = ui.painter().layout(
                        text,
                        egui::FontId::proportional(10.),
                        farbe,
                        (feld.width() - 12.).max(1.),
                    );
                    let groesse = label.size() + egui::vec2(8., 4.);
                    legendenabstand = groesse.y;
                    let rand = feld.right_bottom() - groesse - egui::vec2(2., 2.);
                    ui.painter().rect_filled(
                        Rect::from_min_size(rand, groesse),
                        2.,
                        Color32::from_black_alpha(143),
                    );
                    ui.painter().galley(rand + egui::vec2(4., 2.), label, farbe);
                }
                if self.farbe == Farbe::Hoehe || self.wahl.filter != u32::MAX {
                    if let Some(lesen) = &self.skala_lesen {
                        let _ = gpu.device.poll(wgpu::Maintain::Poll);
                        match lesen.try_recv() {
                            Ok(werte) => {
                                self.skala = werte;
                                self.skala_lesen = None;
                            }
                            Err(std::sync::mpsc::TryRecvError::Empty) => {}
                            Err(_) => self.skala_lesen = None,
                        }
                    }
                    if self.skala_lesen.is_none() {
                        self.skala_lesen = gpu
                            .renderer
                            .write()
                            .callback_resources
                            .get_mut::<gpu::Grafik>()
                            .unwrap()
                            .skala(&gpu.device, &gpu.queue);
                    }
                    if self.skala_lesen.is_some() {
                        ctx.request_repaint();
                    }
                }
                let leer = wolke.kacheln.is_empty();
                let gefiltert = self.wahl.filter != u32::MAX
                    && self.skala.is_none()
                    && self.skala_lesen.is_none();
                if leer || gefiltert {
                    let text = if leer {
                        "Keine Punkte im Ausschnitt"
                    } else {
                        "Keine sichtbaren Punkte · Filter aktiv"
                    };
                    let hinweis =
                        Rect::from_center_size(feld.center(), egui::vec2(feld.width(), 58.));
                    ui.scope_builder(
                        egui::UiBuilder::new()
                            .max_rect(hinweis)
                            .layout(egui::Layout::top_down(egui::Align::Center)),
                        |ui| {
                            ui.label(text);
                            if gefiltert && ui.button("Alle Klassen anzeigen").clicked() {
                                self.wahl.filter = u32::MAX;
                            }
                            if leer && ui.button("Zum Startpunkt").clicked() {
                                self.kamera = Kamera::neu(web::ziel());
                            }
                        },
                    );
                }
                if self.wahl.modus == 0 && self.farbe != Farbe::Hoehe {
                    return;
                }
                let hoehen = || match self.skala {
                    Some([unten, oben]) => format!(
                        "{:.1} bis {:.1} m NHN",
                        sonne::standort().hoehe + unten,
                        sonne::standort().hoehe + oben
                    ),
                    None => "Keine sichtbaren Punkte".into(),
                };
                let analyse = self.wahl.modus != 0;
                let text = match self.wahl.modus {
                    0 => hoehen(),
                    _ if wartet && !self.meldung.is_empty() => "Analyse unvollständig".into(),
                    _ if wartet => "Lade Analysedaten …".into(),
                    _ if ohne_details && radius > self.detailradius => {
                        "Für Analyse näher zoomen".into()
                    }
                    _ if ohne_details => "Keine Detailkacheln".into(),
                    1 if self.richtungen.is_empty() => "Sonne unter dem Horizont".into(),
                    1 => "Schatten / Sonne".into(),
                    _ if self.richtungen.is_empty() => "Keine Sonne im Filter".into(),
                    _ => format!(
                        "0 bis {:.2} {}   ·   {} %",
                        maximum,
                        if energie { "kWh/m²" } else { "h" },
                        100 * ende / self.richtungen.len()
                    ),
                };
                let farbskala = if analyse {
                    !ohne_details && !self.richtungen.is_empty()
                } else {
                    self.skala.is_some()
                };
                let legende = |modus: usize, text: String, unten: f32, skala: bool| {
                    let boxen = Rect::from_min_size(
                        feld.left_bottom() + egui::vec2(14., -unten - legendenabstand),
                        egui::vec2((feld.width() - 28.).clamp(1., 250.), 48.),
                    );
                    ui.painter()
                        .rect_filled(boxen, 4., Color32::from_black_alpha(210));
                    ui.painter().text(
                        boxen.center() - egui::vec2(0., if skala { 6. } else { 0. }),
                        egui::Align2::CENTER_CENTER,
                        text,
                        egui::FontId::monospace(if boxen.width() < 230. { 10. } else { 13. }),
                        Color32::WHITE,
                    );
                    if !skala {
                        return;
                    }
                    let farben: &[[u8; 3]] = match modus {
                        0 => &[
                            [56, 64, 140],
                            [48, 117, 194],
                            [33, 189, 184],
                            [181, 222, 117],
                            [255, 224, 97],
                            [255, 135, 84],
                            [252, 79, 125],
                        ],
                        1 => &[[59, 87, 122], [255, 227, 173]],
                        _ => &[
                            [41, 71, 173],
                            [41, 186, 209],
                            [255, 227, 97],
                            [255, 130, 61],
                            [217, 38, 66],
                        ],
                    };
                    let schritt = (boxen.width() - 16.).max(0.) / farben.len() as f32;
                    for (nummer, &[rot, gruen, blau]) in farben.iter().enumerate() {
                        ui.painter().rect_filled(
                            Rect::from_min_size(
                                boxen.left_bottom()
                                    + egui::vec2(8. + nummer as f32 * schritt, -13.),
                                egui::vec2(schritt, 5.),
                            ),
                            0.,
                            Color32::from_rgb(rot, gruen, blau),
                        );
                    }
                };
                legende(self.wahl.modus, text, 62., farbskala);
                if analyse && self.farbe == Farbe::Hoehe {
                    legende(0, hoehen(), 116., self.skala.is_some());
                }
            });
    }
}
#[test]
fn fernblick_bei_maximalem_zoom() {
    web::erweitern(&[0, 0, 0, 1, 0, 2, 0, -1, 2, 0]);
    let [west, sued] = daten::ecke(0);
    let mut kamera = Kamera::neu(Vec3::new(west + 550., sued + 50., 3.));
    kamera.breite = 6.;
    kamera.neigung = 0.12;
    kamera.drehung = 0.;
    let feld = Rect::from_min_size(pos2(0., 0.), Vec2::new(1210., 550.));
    let plan = |kamera: &Kamera| {
        let matrix = kamera.matrix(feld);
        daten::Ausschnitt::karte(kamera.kartenbereich(feld, 60.), matrix, 400_000_000.).plan()
    };
    let vorne = plan(&kamera);
    let fern = 5 | (19 << 16);
    let bedarf = |id| vorne.iter().find(|teil| teil.0 == id).unwrap().1;
    assert!(bedarf(fern) < bedarf(5));
    assert!(!vorne
        .iter()
        .any(|teil| teil.0 == 5 | (23 << 16) || teil.0 == 25));
    let punkt = kamera.ziel + Vec3::Y * 1900.;
    let clip = kamera.matrix(feld).project_point3(punkt);
    assert!(clip.y.abs() < 1. && (0.0..=1.).contains(&clip.z));
    kamera.drehung = std::f32::consts::PI;
    assert!(!plan(&kamera).iter().any(|teil| teil.0 == fern));
    kamera.draufsicht();
    assert!(!plan(&kamera).iter().any(|teil| teil.0 == fern));
}

#[test]
fn boden_unter_dem_auge() {
    let feld = Rect::from_min_size(pos2(0., 0.), Vec2::splat(600.));
    let mut kamera = Kamera::neu(Vec3::ZERO);
    kamera.drehung = 0.;
    kamera.neigung = 0.12;
    kamera.breite = 40.;
    let versatz = kamera.zum_auge() * kamera.abstand(feld);
    let wolke = daten::zusammenstellen(
        vec![daten::Kachel {
            id: 17 | (14 << 16),
            fein: false,
            luftbild: None,
            punkte: Arc::new(vec![
                [0., 0., 2.],
                [0., versatz.y, 10_000. * 32. + 2.],
                [0., versatz.y, 20_000. * 32. + 6.],
            ]),
        }],
        String::new(),
    );
    kamera.bodenabstand_sichern(feld, &wolke);
    assert!((kamera.ziel.z + versatz.z - 13.).abs() < 0.001);
    assert_eq!(kamera.ziel.truncate(), glam::Vec2::ZERO);
}

#[test]
fn flacher_nahblick() {
    let feld = Rect::from_min_size(pos2(0., 0.), Vec2::new(1210., 550.));
    let mut kamera = Kamera::neu(Vec3::new(0., 0., 3.));
    kamera.neigung = 0.12;
    kamera.breite = 6.;
    let vorne = kamera.achsen().1;
    let fern = kamera.matrix(feld).project_point3(vorne * 35.);
    assert!((0.0..=1.).contains(&fern.z) && fern.y.abs() < 1.);
    let wolke = daten::zusammenstellen(
        vec![daten::Kachel {
            id: 17 | (14 << 16),
            fein: false,
            luftbild: None,
            punkte: Arc::new(vec![[0., 0., 6.], [1., 0., -27000. * 32. + 2.]]),
        }],
        String::new(),
    );
    kamera.bodenabstand_sichern(feld, &wolke);
    assert_eq!(kamera.ziel.z, 3.);
    kamera.ziel.z = -27.;
    kamera.bodenabstand_sichern(feld, &wolke);
    let auge = |kamera: &Kamera| kamera.ziel + kamera.zum_auge() * kamera.abstand(feld);
    let start = auge(&kamera);
    assert!((start.z + 24.).abs() < 0.001);
    web::erweitern(&[1, 1]);
    kamera.bewegen(feld, feld.center(), feld.center(), 2., 0.);
    kamera.bodenabstand_sichern(feld, &wolke);
    let weiter = auge(&kamera);
    assert!((weiter - start).dot(vorne) > 2.);
    assert!((weiter.z + 24.).abs() < 0.001);
    let boden = kamera
        .matrix(feld)
        .project_point3(weiter + vorne * 9. - Vec3::Z * 3.);
    assert!((0.0..=1.).contains(&boden.z) && boden.y.abs() < 1.);
    kamera.bewegen(feld, feld.center(), feld.center(), 0.5, 0.);
    kamera.bodenabstand_sichern(feld, &wolke);
    assert!(auge(&kamera).z > weiter.z);
    assert!((auge(&kamera) - weiter).dot(vorne) < 0.);
}

#[test]
fn projektionen() {
    let feld = Rect::from_min_size(pos2(256., 0.), Vec2::new(960., 640.));
    let maus = feld.center() + Vec2::new(170., -80.);
    let mut kamera = Kamera::neu(Vec3::new(0., 0., 3.));
    let (rechts, oben) = kamera.achsen();
    for perspektive in [true, false] {
        kamera.perspektive = perspektive;
        let matrix = kamera.matrix(feld);
        let ziel = matrix.project_point3(kamera.ziel);
        assert!(ziel.truncate().length() < 0.001);
        let rand = kamera.ziel + rechts * kamera.breite * 0.5;
        assert!((matrix.project_point3(rand).x - 1.).abs() < 0.001);
        let fern = matrix.project_point3(rand + oben * 10.);
        assert_eq!(fern.x < 0.99, perspektive);
        let punkt = kamera.ziel + kamera.boden(feld, maus) * kamera.breite;
        let clip = matrix.project_point3(punkt);
        assert!((clip.x - 340. / 960.).abs() < 0.001 && (clip.y - 0.25).abs() < 0.001);
        let wolke = daten::Wolke {
            kacheln: vec![daten::Kachel {
                id: 17 | (14 << 16),
                fein: true,
                luftbild: None,
                punkte: Arc::new(vec![[punkt.x, punkt.y, 96002.]]),
            }],
            fein: 1,
            mitte: [0.; 2],
            breite: 100.,
            meldung: String::new(),
        };
        let treffer =
            messung::Messung::suchen(&wolke, matrix, feld, maus, u32::MAX, false).unwrap();
        assert_eq!(treffer.punkte, vec![(0, 0)]);
        assert!(treffer.gebaeude.is_none());
        let mut umfeld = wolke;
        umfeld.kacheln[0].fein = false;
        umfeld.kacheln[0].punkte = Arc::new(vec![[punkt.x, punkt.y, 96006.]]);
        let treffer =
            messung::Messung::suchen(&umfeld, matrix, feld, maus, u32::MAX, true).unwrap();
        assert_eq!(treffer.gebaeude.unwrap().0, umfeld.kacheln[0].id);
        assert_eq!(treffer.punkte.len(), 1);
    }
}
