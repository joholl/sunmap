use glam::Mat4;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Modus {
    Auto,
    Manuell,
    Original,
}

pub struct Qualitaet {
    pub modus: Modus,
    pub manuell: f32,
    pub faktor: f32,
    pub fps: Option<f32>,
    start: f32,
    mobil: bool,
    bewegung: f32,
    kamera: Option<Mat4>,
    zuletzt: f64,
    frame: f64,
    stichprobe: f32,
}

pub struct Budget {
    pub zeichnen: f32,
    pub laden: f32,
    pub bewegt: bool,
    pub repaint: Option<std::time::Duration>,
}

impl Qualitaet {
    pub fn neu(typ: wgpu::DeviceType) -> Self {
        let start = match typ {
            wgpu::DeviceType::DiscreteGpu => 4.,
            wgpu::DeviceType::Cpu => 1.,
            _ => 2.,
        };
        Self {
            modus: Modus::Auto,
            manuell: 4.,
            faktor: start,
            fps: None,
            start,
            mobil: false,
            bewegung: start,
            kamera: None,
            zuletzt: f64::NEG_INFINITY,
            frame: 0.,
            stichprobe: 0.,
        }
    }

    fn messen(&mut self, sekunden: f32) {
        if !(0.001..=0.2).contains(&sekunden) {
            return;
        }
        let dauer = self.fps.map_or(sekunden, |fps| 0.8 / fps + 0.2 * sekunden);
        self.fps = Some(dauer.recip());
        self.stichprobe += sekunden;
        if self.stichprobe < 0.15 {
            return;
        }
        self.stichprobe = 0.;
        let last = dauer * if self.mobil { 45. } else { 60. };
        if last > 1.15 {
            let minimum = if self.mobil { 0.25 } else { 0.5 };
            self.bewegung = (self.bewegung * (0.95 / last).max(0.5)).max(minimum);
        } else if last < 1.04 {
            self.bewegung = (self.bewegung * 1.08).min(if self.mobil { 4. } else { 8. });
        }
    }

    pub fn budget(
        &mut self,
        matrix: Mat4,
        jetzt: f64,
        mobil: bool,
        pixel: f32,
        dichte: f32,
    ) -> Budget {
        if self.modus != Modus::Auto {
            self.kamera = None;
            self.fps = None;
            let wert = crate::daten::punktbudget(
                pixel * dichte,
                self.manuell,
                self.modus == Modus::Original,
            );
            return Budget {
                zeichnen: wert,
                laden: wert,
                bewegt: false,
                repaint: None,
            };
        }
        let start = if mobil { 1. } else { self.start };
        if self.kamera.is_none() || mobil != self.mobil {
            self.mobil = mobil;
            self.bewegung = start;
            self.kamera = Some(matrix);
            self.zuletzt = f64::NEG_INFINITY;
            self.fps = None;
            self.stichprobe = 0.;
        }
        let delta = jetzt - self.frame;
        self.frame = jetzt;
        let seit_bewegung = jetzt - self.zuletzt;
        let geaendert = self.kamera != Some(matrix);
        if geaendert {
            if seit_bewegung > 0.2 {
                self.stichprobe = 0.;
                self.fps = None;
            }
            self.zuletzt = jetzt;
            self.kamera = Some(matrix);
        }
        if seit_bewegung < 0.09 || (geaendert && seit_bewegung <= 0.2) {
            self.messen(delta as f32);
        }
        let pause = jetzt - self.zuletzt;
        let bewegt = pause < 0.2;
        let ruhe = self.bewegung.max(start).max(if mobil { 2. } else { 4. });
        let anteil = ((pause - 0.2) / 0.3).clamp(0., 1.) as f32;
        self.faktor = self.bewegung + (ruhe - self.bewegung) * anteil;
        let aufloesung = if mobil {
            dichte.min(1. + 0.5 * anteil)
        } else {
            dichte
        };
        let zeichnen = (100. * pixel * aufloesung).powi(2) * self.faktor;
        let laden = if bewegt {
            (100. * pixel * aufloesung).powi(2) * start
        } else {
            (100. * pixel * if mobil { dichte.min(1.5) } else { dichte }).powi(2) * ruhe
        };
        let repaint = if pause < 0.09 {
            Some(std::time::Duration::ZERO)
        } else if bewegt {
            Some(std::time::Duration::from_secs_f64(0.2 - pause))
        } else if pause < 0.5 && (mobil || ruhe > self.bewegung) {
            Some(std::time::Duration::ZERO)
        } else {
            None
        };
        Budget {
            zeichnen,
            laden: laden.max(zeichnen),
            bewegt,
            repaint,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bewegung_und_ruhe() {
        for mobil in [true, false] {
            let mut regler = Qualitaet::neu(wgpu::DeviceType::DiscreteGpu);
            let mut position = Mat4::IDENTITY;
            let start = regler.budget(position, 0., mobil, 1., 3.);
            assert!(start.repaint.is_none());
            for frame in 1..=25 {
                position.w_axis.x += 0.1;
                let last = regler.budget(position, frame as f64 * 0.04, mobil, 1., 3.);
                assert!(last.bewegt && last.laden >= last.zeichnen);
            }
            let langsam = regler.budget(position, 1.1, mobil, 1., 3.);
            assert!(langsam.zeichnen < langsam.laden);
            let ruhe = regler.budget(position, 1.6, mobil, 1., 3.);
            assert_eq!(ruhe.zeichnen, start.zeichnen);
            assert!(ruhe.repaint.is_none());
            position.w_axis.x += 0.1;
            regler.budget(position, 120., mobil, 1., 3.);
            assert_eq!(regler.fps, None);
        }
    }

    #[test]
    fn seltene_eingaben_sind_keine_langsamen_frames() {
        let mut regler = Qualitaet::neu(wgpu::DeviceType::DiscreteGpu);
        let mut matrix = Mat4::IDENTITY;
        for frame in 0..60 {
            if frame % 3 == 0 {
                matrix.w_axis.x += 1.;
            }
            regler.budget(matrix, frame as f64 / 60., false, 1., 1.);
        }
        assert!(regler.fps.unwrap() > 59.);
        assert!(regler.faktor >= 4.);
    }

    #[test]
    fn profile_und_feste_modi() {
        let mut regler = Qualitaet::neu(wgpu::DeviceType::IntegratedGpu);
        let mut matrix = Mat4::IDENTITY;
        regler.budget(matrix, 0., false, 1., 1.);
        matrix.w_axis.x = 1.;
        assert_eq!(regler.budget(matrix, 0.1, false, 1., 1.).zeichnen, 20000.);
        for index in 1..=100 {
            matrix.w_axis.x += 1.;
            regler.budget(matrix, 0.1 + index as f64 * 0.012, false, 1., 1.);
        }
        assert!(regler.faktor > 2. && regler.faktor <= 8.);
        for (modus, wert) in [(Modus::Manuell, 160000.), (Modus::Original, 0.)] {
            regler.modus = modus;
            let fest = regler.budget(matrix, 2., true, 1., 2.);
            assert_eq!((fest.laden, fest.zeichnen), (wert, wert));
            assert!(fest.repaint.is_none());
        }
    }
}
