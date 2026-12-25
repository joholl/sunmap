use crate::Kamera;
use egui::{Pos2, Rect, TouchId, TouchPhase, Vec2};

#[derive(Default)]
pub struct Gesten {
    finger: Vec<(TouchId, Pos2)>,
    start: Option<(Pos2, f64)>,
    letzter_tipp: Option<(Pos2, f64)>,
    pub messpunkt: Option<Pos2>,
    tempo: Vec2,
    schieben: bool,
    bewegt: f64,
    gesperrt: bool,
    feld: Option<Rect>,
}

impl Gesten {
    pub fn steuern(
        &mut self,
        ctx: &egui::Context,
        feld: Rect,
        frei: Rect,
        kamera: &mut Kamera,
    ) -> bool {
        if self.feld.replace(feld) != Some(feld) {
            self.messpunkt = None;
            self.letzter_tipp = None;
            self.start = None;
            self.tempo = Vec2::ZERO;
            self.gesperrt = true;
        }
        let jetzt = ctx.input(|eingabe| eingabe.time);
        let vorher = self.finger.clone();
        let mut wechsel = false;
        let mut touch = !vorher.is_empty();
        let events = ctx.input(|eingabe| {
            eingabe
                .events
                .iter()
                .filter_map(|event| match *event {
                    egui::Event::Touch { id, phase, pos, .. } => Some((id, phase, pos)),
                    _ => None,
                })
                .collect::<Vec<_>>()
        });
        for (id, phase, pos) in events {
            touch = true;
            match phase {
                TouchPhase::Start => {
                    wechsel = true;
                    self.tempo = Vec2::ZERO;
                    if self.finger.is_empty() {
                        self.gesperrt = false;
                    }
                    self.gesperrt |= !frei.contains(pos)
                        || ctx
                            .layer_id_at(pos)
                            .is_some_and(|lage| lage.order == egui::Order::Foreground);
                    self.finger.push((id, pos));
                    self.start = (!self.gesperrt && self.finger.len() == 1).then_some((pos, jetzt));
                    if self.finger.len() > 1 {
                        self.letzter_tipp = None;
                    }
                }
                TouchPhase::Move => {
                    if let Some(finger) = self.finger.iter_mut().find(|finger| finger.0 == id) {
                        finger.1 = pos;
                    }
                }
                TouchPhase::Cancel | TouchPhase::End => {
                    wechsel = true;
                    self.finger.retain(|finger| finger.0 != id);
                    if phase == TouchPhase::Cancel {
                        self.tempo = Vec2::ZERO;
                        self.letzter_tipp = None;
                        self.start = None;
                    } else if let Some((anfang, zeit)) = self.start.take() {
                        if anfang.distance(pos) < 8. && jetzt - zeit < 0.55 {
                            if self.letzter_tipp.take().is_some_and(|(alt, zeit)| {
                                jetzt - zeit < 0.35 && alt.distance(pos) < 32.
                            }) {
                                kamera.bewegen(feld, pos, pos, 2., 0.);
                                self.messpunkt = None;
                            } else {
                                self.messpunkt = Some(pos);
                                self.letzter_tipp = Some((pos, jetzt));
                            }
                        }
                    }
                }
            }
        }
        if wechsel {
            if !self.finger.is_empty() {
                self.tempo = Vec2::ZERO;
                self.bewegt = jetzt;
            } else if jetzt - self.bewegt > 0.09 {
                self.tempo = Vec2::ZERO;
            }
            if self.tempo != Vec2::ZERO {
                ctx.request_repaint();
            }
            return true;
        }
        if !touch {
            if ctx.input(|eingabe| {
                eingabe.pointer.any_pressed() || eingabe.raw_scroll_delta != Vec2::ZERO
            }) {
                self.tempo = Vec2::ZERO;
                self.messpunkt = None;
            }
            if self.tempo.length() > 15. {
                let dt = ctx.input(|eingabe| eingabe.stable_dt.min(0.04));
                let delta = self.tempo * dt;
                if self.schieben {
                    kamera.bewegen(feld, feld.center(), feld.center() + delta, 1., 0.);
                } else {
                    kamera.drehen(delta);
                }
                self.tempo *= (-10. * dt).exp();
                ctx.request_repaint();
            }
            return false;
        }
        if self.gesperrt || vorher == self.finger {
            return true;
        }
        let delta = match (&vorher[..], &self.finger[..]) {
            ([(_, alt)], [(_, neu)]) => {
                if self.start.is_some_and(|(ort, _)| ort.distance(*neu) < 8.) {
                    return true;
                }
                let delta = *neu - self.start.take().map_or(*alt, |wert| wert.0);
                kamera.drehen(delta);
                self.schieben = false;
                delta
            }
            ([(_, links), (_, rechts)], [(_, erst), (_, zweit)]) => {
                let alt = *rechts - *links;
                let neu = *zweit - *erst;
                if alt.length().min(neu.length()) < 12. {
                    return true;
                }
                let von = links.lerp(*rechts, 0.5);
                let nach = erst.lerp(*zweit, 0.5);
                let winkel = egui::emath::normalized_angle(neu.angle() - alt.angle());
                kamera.bewegen(feld, von, nach, neu.length() / alt.length(), -winkel);
                self.schieben = true;
                nach - von
            }
            _ => return true,
        };
        self.messpunkt = None;
        self.letzter_tipp = None;
        let dt = (jetzt - self.bewegt).clamp(0.008, 0.1) as f32;
        self.tempo = delta / dt.max(delta.length() / 900.);
        self.bewegt = jetzt;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::pos2;
    use egui::TouchPhase::{Cancel, End, Move, Start};

    #[test]
    fn beruehrungen() {
        let ctx = egui::Context::default();
        let feld = Rect::from_min_size(Pos2::ZERO, Vec2::new(390., 844.));
        let frei = Rect::from_min_max(Pos2::ZERO, pos2(390., 650.));
        crate::web::erweitern(&[0, 0, 1, 1, 2, 2]);
        let mut kamera = Kamera::neu(glam::Vec3::new(0., 0., 3.));
        let mut gesten = Gesten::default();
        let mut zeit = 0.;
        let mut schritt = |finger: &[(u64, TouchPhase, Pos2)]| {
            zeit += 0.02;
            let events = finger
                .iter()
                .map(|&(id, phase, pos)| egui::Event::Touch {
                    device_id: egui::TouchDeviceId(0),
                    id: TouchId(id),
                    phase,
                    pos,
                    force: None,
                })
                .collect();
            ctx.begin_pass(egui::RawInput {
                time: Some(zeit),
                events,
                ..Default::default()
            });
            gesten.steuern(&ctx, feld, frei, &mut kamera);
            let _ = ctx.end_pass();
            (
                kamera.ziel,
                kamera.breite,
                kamera.drehung,
                kamera.neigung,
                gesten.messpunkt,
            )
        };
        let links = pos2(145., 422.);
        let rechts = pos2(245., 422.);
        let anfang = schritt(&[(1, Start, links)]);
        assert_eq!(anfang, schritt(&[(2, Start, rechts)]));
        let zoom = schritt(&[(1, Move, pos2(95., 422.)), (2, Move, pos2(295., 422.))]);
        assert_eq!(zoom.0, anfang.0);
        assert_eq!(zoom.1, anfang.1 / 2.);
        let pan = schritt(&[(1, Move, pos2(115., 422.)), (2, Move, pos2(315., 422.))]);
        assert_ne!(pan.0, zoom.0);
        assert_eq!(pan.2, zoom.2);
        let twist = schritt(&[(1, Move, pos2(215., 322.)), (2, Move, pos2(215., 522.))]);
        assert_ne!(twist.2, pan.2);
        assert_eq!(twist, schritt(&[(2, End, pos2(215., 522.))]));
        let drehen = schritt(&[(1, Move, pos2(225., 332.))]);
        assert_ne!(drehen.2, twist.2);
        assert_ne!(drehen.3, twist.3);
        assert_eq!(drehen, schritt(&[(1, Cancel, links)]));
        schritt(&[(1, Start, pos2(100., 750.))]);
        assert_eq!(drehen, schritt(&[(1, Move, links)]));
        schritt(&[(1, End, links)]);
        schritt(&[(1, Start, links)]);
        let tipp = schritt(&[(1, End, links)]);
        assert_eq!(tipp.4, Some(links));
        assert_eq!(schritt(&[]), tipp);
        schritt(&[(1, Start, links)]);
        let doppelt = schritt(&[(1, End, links)]);
        assert_eq!(doppelt.1, tipp.1 / 2.);
        assert_eq!(doppelt.4, None);
    }
}
