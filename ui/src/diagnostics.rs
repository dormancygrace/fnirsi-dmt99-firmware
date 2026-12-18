//! Passive buzzer diagnostics. All event times are observations in 10 ms ticks.
use crate::{
    app::{tr, Key, BG, GREEN, ON_SURFACE, ON_SURFACE_VAR, PRIMARY, SURFACE},
    meter::Reading,
    Canvas, Txt, BODY, SMALL,
};
use core::fmt::Write;

pub const N: usize = 128;
pub const STEP_US: u32 = 25;

#[derive(Default)]
pub struct Trial {
    pub start: Option<u32>,
    baseline: u32,
    pub pulse: Option<u32>,
    pub uart: Option<u32>,
    pub expired: bool,
}

impl Trial {
    fn elapsed(&mut self, now: u32) -> Option<u32> {
        let ticks = now.wrapping_sub(self.start?);
        if self.expired || ticks >= 500 {
            self.expired = true;
            return None;
        }
        Some(ticks)
    }

    pub fn observe(&mut self, now: u32, hz: u32) {
        if let Some(t) = self.elapsed(now) {
            if hz != 0 && hz.abs_diff(self.baseline) > self.baseline / 5 {
                self.pulse.get_or_insert(t);
            }
        }
    }

    pub fn delta_ms(&self) -> Option<i32> {
        Some((self.uart? as i32 - self.pulse? as i32) * 10)
    }
}

pub struct Monitor {
    pub page: u8,
    pub ready: bool,
    pub frozen: bool,
    pub samples: Option<[u16; N]>,
    pub hz: u32,
    pub trial: Trial,
    pub reading: Option<Reading>,
    pub raw: Option<[u8; 12]>,
    pub reference: Option<[u8; 12]>,
    pub frames: u32,
    received: u32,
}

impl Default for Monitor {
    fn default() -> Self {
        Self {
            page: 0,
            ready: false,
            frozen: false,
            samples: None,
            hz: 0,
            trial: Trial::default(),
            reading: None,
            raw: None,
            reference: None,
            frames: 0,
            received: 0,
        }
    }
}

impl Monitor {
    pub fn frame(&mut self, now: u32, r: Reading, bytes: [u8; 12]) {
        if self.frozen {
            return;
        }
        self.received = now;
        self.frames = self.frames.wrapping_add(1);
        self.reading = Some(r);
        self.raw = Some(bytes);
        self.reference.get_or_insert(bytes);
        if let Some(t) = self.trial.elapsed(now) {
            if r.unit == 6 && r.number().is_some_and(|(m, d)| m.abs() * 1000 < 50 * d) {
                self.trial.uart.get_or_insert(t);
            }
        }
    }

    pub fn key(&mut self, k: Key, now: u32) {
        match k {
            Key::Left | Key::Right => {
                self.page = (self.page + if k == Key::Left { 2 } else { 1 }) % 3;
                self.frozen = false;
                self.trial = Trial::default();
                self.hz = 0;
                self.samples = None;
            }
            Key::Down if self.page == 1 => self.reference = self.raw,
            Key::Ok if self.page != 2 => self.frozen = !self.frozen,
            Key::Ok
                if self.ready
                    && now.wrapping_sub(self.received) < 50
                    && self.reading.is_some_and(|r| r.is_overload()) =>
            {
                self.trial = Trial {
                    start: Some(now),
                    baseline: self.hz,
                    ..Trial::default()
                };
            }
            _ => {}
        }
    }

    pub fn draw(&self, c: &mut Canvas, en: bool) {
        c.clear(BG);
        let title = match self.page {
            0 => tr(en, "Сигнал PA1", "PA1 waveform"),
            1 => tr(en, "Кадр UART", "UART frame"),
            _ => tr(en, "Задержка", "Latency"),
        };
        c.text(&BODY, 16, 24, title, ON_SURFACE);
        c.text_right(
            &SMALL,
            304,
            23,
            if !self.ready {
                tr(en, "Нет ответа", "No ACK")
            } else if self.frozen {
                "HOLD"
            } else {
                "Hi-Z"
            },
            PRIMARY,
        );
        c.round_rect(10, 36, 300, 148, 18, SURFACE);
        let mut line = Txt::<48>::new();
        match self.page {
            0 => {
                if let Some(v) = &self.samples {
                    let lo = *v.iter().min().unwrap() as u32;
                    let hi = *v.iter().max().unwrap() as u32;
                    let _ = write!(line, "{} - {} mV", lo * 3300 / 4096, hi * 3300 / 4096);
                    c.text(&BODY, 24, 61, line.as_str(), ON_SURFACE);
                    c.text_right(&SMALL, 296, 60, "3.2 ms", ON_SURFACE_VAR);
                    let mut prev = 0;
                    for (i, &sample) in v.iter().enumerate() {
                        let y = 139 - sample as i32 * 68 / 4095;
                        if i == 0 {
                            prev = y;
                        }
                        c.fill_rect(
                            32 + 2 * i as i32,
                            y.min(prev),
                            2,
                            (y - prev).abs() + 1,
                            PRIMARY,
                        );
                        prev = y;
                    }
                    let mut stats = Txt::<36>::new();
                    if let Some((freq, duty)) = wave(v) {
                        let _ = write!(stats, "~{} Hz    {}%", freq, duty);
                    } else {
                        let _ = stats.write_str(tr(en, "Нет устойчивого тона", "No stable tone"));
                    }
                    c.text_centered(&BODY, 160, 169, stats.as_str(), GREEN);
                } else {
                    c.text_centered(
                        &BODY,
                        160,
                        115,
                        tr(en, "Нет данных АЦП", "No ADC data"),
                        ON_SURFACE_VAR,
                    );
                }
            }
            1 => {
                if let (Some(raw), Some(base)) = (self.raw, self.reference) {
                    for (i, b) in raw.iter().enumerate() {
                        let mut hex = Txt::<4>::new();
                        let _ = write!(hex, "{b:02X}");
                        c.text(
                            &BODY,
                            26 + 46 * (i % 6) as i32,
                            63 + 29 * (i / 6) as i32,
                            hex.as_str(),
                            if *b == base[i] { ON_SURFACE_VAR } else { GREEN },
                        );
                    }
                    let _ = write!(line, "B7  {:08b}", raw[7]);
                    c.text(&BODY, 24, 125, line.as_str(), PRIMARY);
                    let mut bits = Txt::<20>::new();
                    let _ = write!(bits, "XOR  {:08b}", raw[7] ^ base[7]);
                    c.text(&BODY, 24, 156, bits.as_str(), GREEN);
                } else {
                    c.text_centered(&BODY, 160, 115, tr(en, "Нет кадров", "No frames"), PRIMARY);
                }
            }
            _ => {
                let _ = write!(line, "TIM2   {} Hz", self.hz);
                c.text(&BODY, 24, 62, line.as_str(), PRIMARY);
                for (y, label, t) in [
                    (91, "PA1", self.trial.pulse),
                    (118, "UART", self.trial.uart),
                ] {
                    c.text(&BODY, 24, y, label, ON_SURFACE_VAR);
                    let mut time = Txt::<20>::new();
                    if let Some(t) = t {
                        let _ = write!(time, "{} ms", t * 10);
                    } else {
                        let _ = time.write_str("---");
                    }
                    c.text_right(&BODY, 296, y, time.as_str(), ON_SURFACE);
                }
                let mut delta = Txt::<48>::new();
                if let Some(d) = self.trial.delta_ms() {
                    let _ = write!(delta, "UART - PA1   {d} ms");
                } else {
                    let _ = delta.write_str(if self.trial.expired {
                        tr(en, "Нет пары событий", "Incomplete trial")
                    } else if self.trial.start.is_some() {
                        tr(en, "Замкните щупы", "Short probes")
                    } else {
                        tr(en, "При OL нажмите OK", "Press OK at OL")
                    });
                }
                c.text_centered(&BODY, 160, 160, delta.as_str(), GREEN);
            }
        }
        let mut info = Txt::<32>::new();
        if let Some(r) = self.reading {
            let mut b = [0; 8];
            let n = r.text(&mut b);
            let _ = write!(
                info,
                "{} {}   #{}",
                core::str::from_utf8(&b[..n]).unwrap_or("").trim(),
                r.unit_str(),
                self.frames
            );
        }
        c.text(&SMALL, 14, 204, info.as_str(), ON_SURFACE);
        c.text_right(
            &SMALL,
            306,
            204,
            ["1 / 3", "2 / 3", "3 / 3"][self.page as usize],
            PRIMARY,
        );
        c.text_centered(
            &SMALL,
            160,
            228,
            match self.page {
                0 => tr(
                    en,
                    "◀ ▶   OK пауза   Меню выход",
                    "◀ ▶   OK pause   Menu exit",
                ),
                1 => tr(
                    en,
                    "◀ ▶   ▼ образец   OK пауза",
                    "◀ ▶   ▼ baseline   OK pause",
                ),
                _ => tr(
                    en,
                    "◀ ▶   OK старт   Меню выход",
                    "◀ ▶   OK start   Menu exit",
                ),
            },
            ON_SURFACE_VAR,
        );
    }
}

/// Estimate frequency from rising crossings, rejecting small or irregular signals.
pub fn wave(v: &[u16; N]) -> Option<(u32, u32)> {
    let lo = *v.iter().min()?;
    let hi = *v.iter().max()?;
    if hi - lo < 128 {
        return None;
    }
    let mid = (lo + hi) / 2;
    let mut first = None;
    let mut prev = 0;
    let mut count = 0;
    let mut min = N;
    let mut max = 0;
    for i in 1..N {
        if v[i - 1] < mid && v[i] >= mid {
            if first.is_some() {
                min = min.min(i - prev);
                max = max.max(i - prev);
                count += 1;
            }
            first.get_or_insert(i);
            prev = i;
        }
    }
    if count < 2 || max > min + 2 {
        return None;
    }
    let span = (prev - first?) as u32;
    let high = v[first?..prev].iter().filter(|&&x| x >= mid).count() as u32;
    Some((1_000_000 * count / (STEP_US * span), high * 100 / span))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::meter::{Frame, Stream};
    fn open() -> Reading {
        Reading {
            symbols: [17, 0, 14, 17],
            unit: 6,
            ..Reading::default()
        }
    }

    #[test]
    fn waveform_rejects_flat_and_small_signals() {
        assert_eq!(wave(&[1024; N]), None);
        assert_eq!(
            wave(&core::array::from_fn(|i| if i % 10 < 5 {
                100
            } else {
                110
            })),
            None
        );
        assert_eq!(
            wave(&core::array::from_fn(|i| if i % 10 < 4 {
                3000
            } else {
                100
            })),
            Some((4000, 40))
        );
    }

    #[test]
    fn raw_after_resync_and_hold() {
        let mut s = Stream::default();
        let raw = [0x5A, 0xA5, 0, 0, 0, 0, 0, 128, 2, 0, 0, 0];
        let mut m = Monitor {
            ready: true,
            page: 1,
            ..Monitor::default()
        };
        for b in [0xAA, 0x55, 0x5A].into_iter().chain(raw) {
            if let Some(Frame::Display(r)) = s.feed(b) {
                m.frame(1, r, s.display_bytes());
            }
        }
        assert_eq!(m.raw, Some(raw));
        m.key(Key::Ok, 2);
        m.frame(3, open(), [0; 12]);
        assert_eq!(m.raw, Some(raw));
        m.key(Key::Ok, 4);
        m.frame(5, open(), [0; 12]);
        assert_eq!(m.reference, Some(raw));
        m.key(Key::Down, 6);
        assert_eq!(m.reference, m.raw);
    }

    #[test]
    fn edge_then_short_across_wrap() {
        let mut m = Monitor {
            ready: true,
            page: 2,
            hz: 3000,
            ..Monitor::default()
        };
        let t = u32::MAX - 15;
        m.frame(t, open(), [0; 12]);
        m.key(Key::Ok, t);
        m.trial.observe(t + 1, 3050);
        assert_eq!(m.trial.pulse, None);
        m.trial.observe(t + 10, 4000);
        let r = Reading {
            symbols: [0, 0, 5, 0],
            decimal_after: 1,
            unit: 6,
            ..Reading::default()
        };
        m.frame(20, r, [0; 12]);
        assert_eq!(m.trial.delta_ms(), None);
        m.frame(
            34,
            Reading {
                symbols: [0, 0, 4, 9],
                ..r
            },
            [0; 12],
        );
        assert_eq!(m.trial.delta_ms(), Some(400));
        m.trial.observe(44, 4500);
        assert_eq!(m.trial.delta_ms(), Some(400));
    }

    #[test]
    fn require_fresh_open_and_expire_missing_signal() {
        let mut m = Monitor {
            page: 2,
            ..Monitor::default()
        };
        m.frame(0, open(), [0; 12]);
        m.key(Key::Ok, 1);
        assert!(m.trial.start.is_none());
        m.ready = true;
        m.frame(2, open(), [0; 12]);
        m.key(Key::Ok, 52);
        assert!(m.trial.start.is_none());
        m.frame(53, open(), [0; 12]);
        m.key(Key::Ok, 54);
        m.trial.observe(554, 3750);
        assert!(m.trial.expired);
        assert_eq!(m.trial.delta_ms(), None);
    }

    #[test]
    fn uart_can_arrive_first() {
        let mut m = Monitor {
            ready: true,
            page: 2,
            ..Monitor::default()
        };
        m.frame(0, open(), [0; 12]);
        m.key(Key::Ok, 1);
        m.frame(
            12,
            Reading {
                symbols: [0; 4],
                unit: 6,
                ..Reading::default()
            },
            [0; 12],
        );
        m.trial.observe(17, 3750);
        assert_eq!(m.trial.delta_ms(), Some(-50));
        m.key(Key::Left, 20);
        assert_eq!(m.trial.delta_ms(), None);
    }

    #[test]
    fn service_entry_and_resume() {
        use crate::{
            app::{App, Settings},
            meter::Mode,
        };
        let mut app = App::new(Settings::default());
        app.key(Key::Right);
        let saved = app.s.to_bytes();
        for k in [Key::Back, Key::Up, Key::Ok] {
            app.key(k);
        }
        assert!(app.about_open());
        app.resume_meter();
        assert!(!app.about_open());
        assert_eq!(app.take_command(), Some(Mode::DcV.command()));
        assert_eq!(app.s.to_bytes(), saved);
    }

    #[test]
    fn layouts_fit_both_languages() {
        for en in [true, false] {
            for s in [
                tr(
                    en,
                    "◀ ▶   OK пауза   Меню выход",
                    "◀ ▶   OK pause   Menu exit",
                ),
                tr(
                    en,
                    "◀ ▶   ▼ образец   OK пауза",
                    "◀ ▶   ▼ baseline   OK pause",
                ),
                tr(
                    en,
                    "◀ ▶   OK старт   Меню выход",
                    "◀ ▶   OK start   Menu exit",
                ),
            ] {
                assert!(SMALL.width(s) <= 300);
            }
            assert!(BODY.width(tr(en, "Нет устойчивого тона", "No stable tone")) <= 280);
            assert!(BODY.width("UART - PA1   -4990 ms") <= 280);
        }
    }
}
