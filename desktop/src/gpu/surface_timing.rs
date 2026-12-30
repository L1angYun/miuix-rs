// SPDX-License-Identifier: GPL-3.0-only

//! Optional host timestamps. A present call returning does not mean scan-out.
//! Do not poll the device, query windows or write files in the frame loop.

use std::{
    io::{self, Write},
    sync::{Arc, Mutex},
    time::Instant,
};

const LIMIT: usize = 8192;

struct Record {
    owner: &'static str,
    dialog: bool,
    size: [u32; 2],
    acquire: [Instant; 2],
    // No texture on this attempt. Leave the three presentation fields empty.
    paint_and_present: Option<[Instant; 3]>,
}

struct Buffer {
    rows: Vec<Record>,
    omitted: u64,
}

impl Buffer {
    fn record(&mut self, row: Record) {
        if self.rows.len() < LIMIT {
            self.rows.push(row);
        } else {
            self.omitted += 1;
        }
    }
}

#[derive(Clone)]
pub(crate) struct Capture {
    origin: Instant,
    records: Arc<Mutex<Buffer>>,
}

impl Capture {
    pub(crate) fn new() -> Self {
        Self {
            origin: Instant::now(),
            records: Arc::new(Mutex::new(Buffer {
                rows: Vec::with_capacity(LIMIT),
                omitted: 0,
            })),
        }
    }

    pub(crate) fn stream(&self, owner: &'static str) -> Box<Stream> {
        Box::new(Stream {
            owner,
            capture: self.clone(),
            pending: None,
        })
    }

    pub(crate) fn write(&self, mut out: impl Write, smoke: bool) -> io::Result<()> {
        let log = self.records.lock().unwrap();
        let micros = |time: Instant| time.duration_since(self.origin).as_micros();
        writeln!(
            out,
            "owner,dialog,smoke,width,height,acquire_start_us,acquire_end_us,paint_start_us,paint_end_us,present_end_us,omitted"
        )?;
        for row in &log.rows {
            let [w, h] = row.size;
            let [a, b] = row.acquire.map(micros);
            write!(out, "{},{},{smoke},{w},{h},{a},{b},", row.owner, row.dialog)?;
            if let Some(times) = row.paint_and_present {
                let [c, d, e] = times.map(micros);
                write!(out, "{c},{d},{e}")?;
            } else {
                write!(out, ",,")?;
            }
            writeln!(out, ",{}", log.omitted)?;
        }
        out.flush()
    }
}

pub(crate) struct Stream {
    owner: &'static str,
    capture: Capture,
    pending: Option<Record>,
}

impl Stream {
    pub(super) fn acquired(
        &mut self,
        size: [u32; 2],
        dialog: bool,
        times: [Instant; 2],
        ready: bool,
    ) {
        debug_assert!(self.pending.is_none());
        let row = Record {
            owner: self.owner,
            dialog,
            size,
            acquire: times,
            paint_and_present: None,
        };
        if ready {
            self.pending = Some(row);
        } else {
            self.capture.records.lock().unwrap().record(row);
        }
    }

    pub(super) fn presented(&mut self, times: [Instant; 3]) {
        let mut row = self
            .pending
            .take()
            .expect("native surface acquired before present");
        row.paint_and_present = Some(times);
        self.capture.records.lock().unwrap().record(row);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn one_clock_separates_windows_retries_and_popup_presentations() {
        let log = Capture::new();
        let mut main = log.stream("miuix");
        let mut colors = log.stream("miuix-colors");
        let t = |micros| log.origin + Duration::from_micros(micros);
        main.acquired([400, 800], true, [t(5), t(9)], false);
        colors.acquired([500, 900], false, [t(10), t(11)], true);
        colors.presented([t(13), t(16), t(18)]);
        main.acquired([400, 800], true, [t(20), t(21)], true);
        main.presented([t(23), t(26), t(29)]);
        let mut out = Vec::new();
        log.write(&mut out, true).unwrap();
        let text = String::from_utf8(out).unwrap();
        assert!(text.lines().all(|row| row.split(',').count() == 11));
        assert_eq!(
            text.lines().skip(1).collect::<Vec<_>>(),
            [
                "miuix,true,true,400,800,5,9,,,,0",
                "miuix-colors,false,true,500,900,10,11,13,16,18,0",
                "miuix,true,true,400,800,20,21,23,26,29,0",
            ]
        );
    }

    #[test]
    fn bounded_capture_reports_overflow_without_growing() {
        let log = Capture::new();
        let mut main = log.stream("miuix");
        let initial = log.records.lock().unwrap().rows.capacity();
        for _ in 0..LIMIT + 2 {
            main.acquired([1, 1], false, [log.origin; 2], false);
        }
        let buffer = log.records.lock().unwrap();
        assert_eq!((buffer.rows.len(), buffer.omitted), (LIMIT, 2));
        assert_eq!(buffer.rows.capacity(), initial);
    }
}
