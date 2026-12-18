//! Isolated service loop. Never drive PA1 or write settings during capture.
use crate::{hw::*, BAND};
use ui::{
    app::{App, Key},
    diagnostics::Monitor,
    meter::{Frame, Mode, Stream},
};

pub fn run(app: &App) {
    probe_hw::start();
    let mut monitor = Monitor::default();
    let mut stream = Stream::default();
    meter_uart::drain(|_| {});
    meter_uart::send(&Mode::Diode.command());
    let start = timer::now();
    let mut last = start;
    let mut drawn = start.wrapping_sub(15);
    let mut attempts = 1;
    loop {
        let now = timer::now();
        let dt = now.wrapping_sub(last);
        if dt == 0 {
            continue;
        }
        last = now;
        if now.wrapping_sub(start) >= 12000 {
            break;
        }
        let mut dirty = false;
        let key = keys::poll(dt.min(65535) as u16);
        match key {
            Some(keys::Event::Power) => {
                probe_hw::stop();
                power::off()
            }
            Some(keys::Event::Key(Key::Back)) => break,
            _ => {}
        }
        meter_uart::drain(|b| {
            if let Some(frame) = stream.feed(b) {
                match frame {
                    Frame::Event(id) if Mode::from_id(id).is_some() => {
                        let ready = id == Mode::Diode as u8;
                        if !ready || !monitor.ready {
                            monitor = Monitor::default();
                        }
                        monitor.ready = ready;
                    }
                    Frame::Display(r) => monitor.frame(now, r, stream.display_bytes()),
                    _ => {}
                }
            }
        });
        // Drain queued bytes first so an old sample cannot trigger a new trial.
        if let Some(keys::Event::Key(k)) = key {
            monitor.key(k, now);
            dirty = true;
        }
        if !monitor.ready && attempts < 3 && now.wrapping_sub(start) >= attempts * 100 {
            meter_uart::send(&Mode::Diode.command());
            attempts += 1;
        }
        let refresh = dirty || now.wrapping_sub(drawn) >= 15;
        if monitor.page == 0 && refresh && !monitor.frozen {
            monitor.samples = probe_hw::scope();
        }
        if monitor.page == 2 {
            monitor.hz = probe_hw::frequency();
            monitor.trial.observe(timer::now(), monitor.hz);
        }
        if refresh {
            drawn = now;
            // SAFETY: exclusive service loop, main renderer is suspended.
            let band = unsafe { &mut *core::ptr::addr_of_mut!(BAND) };
            ui::render_frame(band, |c| monitor.draw(c, app.s.english), lcd::push_rows);
        }
    }
    probe_hw::stop();
    meter_uart::drain(|_| {});
}
