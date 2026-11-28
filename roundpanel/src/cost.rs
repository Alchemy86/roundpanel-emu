//! Device speed: what a frame would cost on the real board, from what it did.
//!
//! The emulator runs your drawing natively, roughly 150 times faster per step
//! than the ESP32-S3, so the window's frame rate says nothing about the
//! board's. What does carry across is *how much work* a frame did: pixels
//! shaded, rows set up, 64-bit divides taken, cells built. Count those in the
//! drawing code, give the harness the counts, and a calibration fitted to the
//! board turns them into board milliseconds.
//!
//! Three pieces, all generic -- the application names its own counters:
//!
//! - [`Tally`]: the counters. Hand one to the harness from
//!   [`App::tally`](crate::App::tally); it is read and cleared after every
//!   frame.
//! - [`Calibration`]: milliseconds a count costs on the board, plus a fixed
//!   part a frame and the other core's share. A small text file:
//!
//!   ```text
//!   # board ms a frame = fixed_ms + the sum of cost x count
//!   fixed_ms 6.0
//!   core1_ms 19.7     # a frame takes at least this long (the send on core 1)
//!   cost px 0.00045
//!   cost div64 0.00074
//!   ```
//!
//! - [`Pacer`]: runs the application only as often as the board would, and
//!   prints an `rp-cost:` heartbeat a device second -- the same line the
//!   firmware should print, so one parser reads both.
//!
//! `--device-speed FILE` on any [`run_cli`](crate::run_cli) application turns
//! pacing on; `--calibrate OUT LOG...` fits a calibration to board logs.
//! [`estimate`] does the same with no window, for a test that fails when a
//! change costs the board frames. See `docs/performance.md`.
//!
//! The model is linear and the board is not: caches, PSRAM traffic and the
//! other core make the same count cost different amounts in different places.
//! It is for comparing two versions of your code on the desktop, and for
//! catching a change that suddenly does far more work. The board is the final
//! word; re-fit after a change that makes a counted unit cheaper, because the
//! counts will not move and the model cannot see it.

use std::path::Path;

use crate::{App, Ctx, Frame, Panel, PixelFormat};

/// An application's own work counters, named once.
///
/// Count at the granularity that is already there -- a row, a span, a sprite
/// -- not once a pixel on a path that is already cheap, so the same counting
/// can stay in the firmware build at next to no cost.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tally {
    names: &'static [&'static str],
    counts: Vec<u64>,
}

impl Tally {
    /// One counter for each name. The names are what the calibration file and
    /// the heartbeat call them, so keep them to one word each.
    pub fn new(names: &'static [&'static str]) -> Tally {
        Tally {
            names,
            counts: vec![0; names.len()],
        }
    }

    /// Add `n` to counter `i` (an index into the names).
    #[inline]
    pub fn add(&mut self, i: usize, n: u64) {
        self.counts[i] += n;
    }

    pub fn get(&self, i: usize) -> u64 {
        self.counts[i]
    }

    pub fn names(&self) -> &'static [&'static str] {
        self.names
    }

    pub fn counts(&self) -> &[u64] {
        &self.counts
    }

    /// Start every counter again from nothing.
    pub fn clear(&mut self) {
        self.counts.iter_mut().for_each(|c| *c = 0);
    }
}

/// What a calibration says one frame costs.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct FrameCost {
    /// The drawing core's milliseconds: `fixed_ms` plus every count priced.
    pub draw_ms: f64,
    /// The frame: the longer of the drawing and `core1_ms`.
    pub frame_ms: f64,
}

impl FrameCost {
    pub fn fps(&self) -> f64 {
        1000.0 / self.frame_ms.max(1e-6)
    }
}

/// Board milliseconds a frame costs, from its counts.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Calibration {
    /// Paid by every frame whatever it counted: the loop, the clear, the
    /// parts nobody counts.
    pub fixed_ms: f64,
    /// Work alongside on the other core (the encode and the send, on this
    /// board): a frame cannot be shorter. Zero when everything is on one core
    /// -- then put the send in `fixed_ms` instead.
    pub core1_ms: f64,
    /// Milliseconds one count of each named counter costs.
    pub cost: Vec<(String, f64)>,
}

impl Calibration {
    /// Read the text format: `fixed_ms V`, `core1_ms V` and `cost NAME V`
    /// lines; `#` starts a comment.
    pub fn parse(text: &str) -> Result<Calibration, String> {
        let mut cal = Calibration::default();
        for (n, line) in text.lines().enumerate() {
            let line = line.split('#').next().unwrap_or("").trim();
            if line.is_empty() {
                continue;
            }
            let w: Vec<&str> = line.split_whitespace().collect();
            let num = |s: &str| {
                s.parse::<f64>()
                    .map_err(|_| format!("calibration line {}: {s:?} is not a number", n + 1))
            };
            match w.as_slice() {
                ["fixed_ms", v] => cal.fixed_ms = num(v)?,
                ["core1_ms", v] => cal.core1_ms = num(v)?,
                ["cost", name, v] => cal.cost.push((name.to_string(), num(v)?)),
                _ => return Err(format!("calibration line {}: {line:?}", n + 1)),
            }
        }
        Ok(cal)
    }

    pub fn load(path: impl AsRef<Path>) -> Result<Calibration, String> {
        let path = path.as_ref();
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        Calibration::parse(&text).map_err(|e| format!("{}: {e}", path.display()))
    }

    /// The text format, ready to write out.
    pub fn to_text(&self) -> String {
        let mut s = String::from(
            "# Board milliseconds a frame = fixed_ms + the sum of cost x count;\n\
             # a frame takes at least core1_ms. Fitted by --calibrate.\n",
        );
        s += &format!(
            "fixed_ms {:.4}\ncore1_ms {:.4}\n",
            self.fixed_ms, self.core1_ms
        );
        for (name, v) in &self.cost {
            s += &format!("cost {name} {v:.9}\n");
        }
        s
    }

    /// Milliseconds one count of `name` costs; zero for a counter the
    /// calibration has never seen.
    pub fn cost_of(&self, name: &str) -> f64 {
        self.cost
            .iter()
            .find(|(n, _)| n == name)
            .map_or(0.0, |(_, v)| *v)
    }

    /// One frame's cost from its counts.
    pub fn frame(&self, names: &[&str], counts: &[u64]) -> FrameCost {
        let draw_ms = self.fixed_ms
            + names
                .iter()
                .zip(counts)
                .map(|(n, c)| self.cost_of(n) * *c as f64)
                .sum::<f64>();
        FrameCost {
            draw_ms,
            frame_ms: draw_ms.max(self.core1_ms),
        }
    }

    /// Counters this calibration prices that `names` does not have, and
    /// counters in `names` it has no price for: almost always a typo.
    pub fn mismatches(&self, names: &[&str]) -> (Vec<String>, Vec<String>) {
        let unused = self
            .cost
            .iter()
            .filter(|(n, _)| !names.contains(&n.as_str()))
            .map(|(n, _)| n.clone())
            .collect();
        let unpriced = names
            .iter()
            .filter(|n| !self.cost.iter().any(|(c, _)| c == *n))
            .map(|n| n.to_string())
            .collect();
        (unused, unpriced)
    }

    /// Fit a calibration to heartbeat windows: least squares on board
    /// milliseconds a frame against counts a frame, each window weighted by
    /// its frames, no cost allowed below zero. `core1_ms` is kept from
    /// `core1_ms` -- the windows only see the drawing core.
    pub fn fit(windows: &[Window], core1_ms: f64) -> Result<Calibration, String> {
        let mut names: Vec<String> = Vec::new();
        for w in windows {
            for (n, _) in &w.counts {
                if !names.contains(n) {
                    names.push(n.clone());
                }
            }
        }
        let rows: Vec<(Vec<f64>, f64, f64)> = windows
            .iter()
            .filter(|w| w.frames > 0.0)
            .map(|w| {
                let mut x = vec![1.0];
                for n in &names {
                    let c = w
                        .counts
                        .iter()
                        .find(|(m, _)| m == n)
                        .map_or(0.0, |(_, v)| *v);
                    x.push(c / w.frames);
                }
                (x, w.ms / w.frames, w.frames)
            })
            .collect();
        if rows.len() < names.len() + 1 {
            return Err(format!(
                "{} windows cannot fit {} unknowns (the fixed part and {} counters); log more",
                rows.len(),
                names.len() + 1,
                names.len()
            ));
        }
        let beta = nonnegative_least_squares(&rows, names.len() + 1);
        Ok(Calibration {
            fixed_ms: beta[0],
            core1_ms,
            cost: names.into_iter().zip(beta[1..].iter().copied()).collect(),
        })
    }
}

/// One heartbeat window: frames drawn, the drawing core's milliseconds over
/// all of them, and each counter's total.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Window {
    pub frames: f64,
    pub ms: f64,
    pub counts: Vec<(String, f64)>,
}

/// The heartbeat line, from the board or from the [`Pacer`]:
///
/// ```text
/// rp-cost: frames 25 ms 1031.50 | px 3325000 div64 1650
/// ```
///
/// `ms` is the drawing core's total over the window. Anything before
/// `rp-cost:` on the line (a timestamp, a log prefix) is ignored.
pub fn heartbeat_line(frames: u64, ms: f64, names: &[&str], counts: &[u64]) -> String {
    let mut s = format!("rp-cost: frames {frames} ms {ms:.2} |");
    for (n, c) in names.iter().zip(counts) {
        s += &format!(" {n} {c}");
    }
    s
}

/// Every `rp-cost:` window in a log.
pub fn parse_log(log: &str) -> Vec<Window> {
    let mut out = Vec::new();
    for line in log.lines() {
        let Some(at) = line.find("rp-cost:") else {
            continue;
        };
        let rest = &line[at + "rp-cost:".len()..];
        let (head, tail) = rest.split_once('|').unwrap_or((rest, ""));
        let h: Vec<&str> = head.split_whitespace().collect();
        let (Some(frames), Some(ms)) = (field(&h, "frames"), field(&h, "ms")) else {
            continue;
        };
        let t: Vec<&str> = tail.split_whitespace().collect();
        let counts = t
            .chunks(2)
            .filter_map(|p| match p {
                [n, v] => v.parse::<f64>().ok().map(|v| (n.to_string(), v)),
                _ => None,
            })
            .collect();
        out.push(Window { frames, ms, counts });
    }
    out
}

fn field(words: &[&str], name: &str) -> Option<f64> {
    words
        .windows(2)
        .find(|w| w[0] == name)
        .and_then(|w| w[1].parse().ok())
}

/// Weighted least squares with every coefficient at least zero: solve on the
/// free set, pin the most negative coefficient at zero, and again, until none
/// is negative. A tiny ridge keeps a counter that never moved from making the
/// system singular; it fits to zero.
fn nonnegative_least_squares(rows: &[(Vec<f64>, f64, f64)], k: usize) -> Vec<f64> {
    let mut free = vec![true; k];
    loop {
        let idx: Vec<usize> = (0..k).filter(|&i| free[i]).collect();
        let m = idx.len();
        let mut a = vec![vec![0.0; m + 1]; m];
        for (x, y, w) in rows {
            for (r, &i) in idx.iter().enumerate() {
                for (c, &j) in idx.iter().enumerate() {
                    a[r][c] += w * x[i] * x[j];
                }
                a[r][m] += w * x[i] * y;
            }
        }
        for (r, row) in a.iter_mut().enumerate() {
            row[r] += 1e-9;
        }
        let sol = solve(a);
        let mut beta = vec![0.0; k];
        for (r, &i) in idx.iter().enumerate() {
            beta[i] = sol[r];
        }
        let worst = idx
            .iter()
            .copied()
            .filter(|&i| beta[i] < 0.0)
            .min_by(|&a, &b| beta[a].total_cmp(&beta[b]));
        match worst {
            Some(i) => free[i] = false,
            None => return beta,
        }
    }
}

/// Gaussian elimination with partial pivoting on an augmented matrix.
fn solve(mut a: Vec<Vec<f64>>) -> Vec<f64> {
    let n = a.len();
    for col in 0..n {
        let pivot = (col..n)
            .max_by(|&i, &j| a[i][col].abs().total_cmp(&a[j][col].abs()))
            .unwrap_or(col);
        a.swap(col, pivot);
        let p = a[col][col];
        if p.abs() < 1e-300 {
            continue;
        }
        let pivot_row = a[col].clone();
        for (r, row) in a.iter_mut().enumerate() {
            if r != col {
                let f = row[col] / p;
                if f != 0.0 {
                    for (x, &q) in row[col..].iter_mut().zip(&pivot_row[col..]) {
                        *x -= f * q;
                    }
                }
            }
        }
    }
    (0..n)
        .map(|i| {
            if a[i][i].abs() < 1e-300 {
                0.0
            } else {
                a[i][n] / a[i][i]
            }
        })
        .collect()
}

/// The board's clock: when it would start its next frame, and the heartbeat
/// it would print.
pub struct Pacer {
    pub calibration: Calibration,
    /// Print the heartbeat once a device second.
    pub heartbeat: bool,
    /// The last frame, as the window's status strip shows it.
    pub last: FrameCost,
    next_us: u64,
    beat_from_us: Option<u64>,
    beat_frames: u64,
    beat_draw_ms: f64,
    beat_frame_ms: f64,
    beat_counts: Vec<u64>,
    warned: bool,
}

impl Pacer {
    pub fn new(calibration: Calibration) -> Pacer {
        Pacer {
            calibration,
            heartbeat: true,
            last: FrameCost::default(),
            next_us: 0,
            beat_from_us: None,
            beat_frames: 0,
            beat_draw_ms: 0.0,
            beat_frame_ms: 0.0,
            beat_counts: Vec::new(),
            warned: false,
        }
    }

    /// Whether the board would start a frame at `now_us`.
    pub fn due(&self, now_us: u64) -> bool {
        now_us >= self.next_us
    }

    /// A frame that started at `now_us` counted `counts`: the next one starts
    /// when the board would have finished it. A stall on the desktop (a
    /// dragged window, a debugger) does not make the board catch up in a
    /// burst; the clock restarts from now.
    pub fn frame(&mut self, now_us: u64, names: &[&str], counts: &[u64]) -> FrameCost {
        if !self.warned {
            self.warned = true;
            let (unused, unpriced) = self.calibration.mismatches(names);
            if !unpriced.is_empty() {
                eprintln!("device speed: no cost for counter(s) {unpriced:?}; they count as free");
            }
            if !unused.is_empty() {
                eprintln!("device speed: the calibration prices {unused:?}, which this app does not count");
            }
        }
        let cost = self.calibration.frame(names, counts);
        let start = if now_us > self.next_us + 200_000 {
            now_us
        } else {
            self.next_us.max(now_us.saturating_sub(1_000_000))
        };
        self.next_us = start + (cost.frame_ms * 1000.0) as u64;
        self.last = cost;

        let from = *self.beat_from_us.get_or_insert(now_us);
        self.beat_frames += 1;
        self.beat_draw_ms += cost.draw_ms;
        self.beat_frame_ms += cost.frame_ms;
        if self.beat_counts.len() != counts.len() {
            self.beat_counts = vec![0; counts.len()];
        }
        for (b, c) in self.beat_counts.iter_mut().zip(counts) {
            *b += c;
        }
        if self.heartbeat && now_us >= from + 1_000_000 {
            println!(
                "{}",
                heartbeat_line(
                    self.beat_frames,
                    self.beat_draw_ms,
                    names,
                    &self.beat_counts
                )
            );
            let n = self.beat_frames as f64;
            println!(
                "rp-device: est {:.1} fps | draw {:.1} ms, frame {:.1} ms",
                1000.0 * n / self.beat_frame_ms.max(1e-6),
                self.beat_draw_ms / n,
                self.beat_frame_ms / n
            );
            self.beat_from_us = Some(now_us);
            self.beat_frames = 0;
            self.beat_draw_ms = 0.0;
            self.beat_frame_ms = 0.0;
            self.beat_counts.iter_mut().for_each(|c| *c = 0);
        }
        cost
    }
}

/// What [`estimate`] found: the frames' counts summed, and their mean cost.
#[derive(Clone, Debug, PartialEq)]
pub struct Estimate {
    pub frames: u64,
    pub names: &'static [&'static str],
    pub counts: Vec<u64>,
    /// Mean milliseconds a frame on the drawing core.
    pub draw_ms: f64,
    /// Mean milliseconds a frame, the other core included.
    pub frame_ms: f64,
}

impl Estimate {
    pub fn fps(&self) -> f64 {
        1000.0 / self.frame_ms.max(1e-6)
    }
}

/// Run `app` for `frames` frames of an `fps` clock with no window and price
/// every frame with `cal`.
///
/// This is the regression test: hold a scene still (a fixed seed, a fixed
/// camera), and assert its estimate stays above a floor. Returns the panel as
/// it stands at the end too, so the same run can check the picture.
pub fn estimate<A: App>(
    app: &mut A,
    start_us: u64,
    frames: u64,
    fps: u64,
    cal: &Calibration,
    format: PixelFormat,
) -> Result<(Estimate, Panel), String> {
    let mut panel = Panel::new(format);
    let mut frame = Frame::new();
    let step = 1_000_000 / fps.max(1);
    let frames = frames.max(1);
    let mut names: &'static [&'static str] = &[];
    let mut counts: Vec<u64> = Vec::new();
    let (mut draw, mut whole) = (0.0, 0.0);
    for i in 0..frames {
        let ctx = Ctx {
            now_us: start_us + i * step,
            frame_no: i + 1,
            events: &[],
            touch: None,
            keys_down: [false; 2],
        };
        app.draw(&mut frame, &ctx);
        let cost = match app.tally() {
            Some(t) => {
                names = t.names();
                if counts.len() != t.counts().len() {
                    counts = vec![0; t.counts().len()];
                }
                for (s, c) in counts.iter_mut().zip(t.counts()) {
                    *s += c;
                }
                let cost = cal.frame(t.names(), t.counts());
                t.clear();
                cost
            }
            None => cal.frame(&[], &[]),
        };
        draw += cost.draw_ms;
        whole += cost.frame_ms;
    }
    panel.present(&frame)?;
    let n = frames as f64;
    Ok((
        Estimate {
            frames,
            names,
            counts,
            draw_ms: draw / n,
            frame_ms: whole / n,
        },
        panel,
    ))
}

/// `--calibrate OUT LOG... [--core1-ms MS]`: fit a calibration to the
/// `rp-cost:` windows in board logs and write it to `OUT`.
pub fn calibrate_command(args: &[String]) -> Result<(), String> {
    let mut core1_ms = 0.0;
    let mut files = Vec::new();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        if a == "--core1-ms" {
            core1_ms = it
                .next()
                .ok_or("--core1-ms wants a value")?
                .parse()
                .map_err(|e| format!("--core1-ms: {e}"))?;
        } else {
            files.push(a.clone());
        }
    }
    let (out, logs) = files
        .split_first()
        .ok_or("--calibrate OUT LOG... [--core1-ms MS]")?;
    if logs.is_empty() {
        return Err("--calibrate OUT LOG...: no logs given".into());
    }
    let mut windows = Vec::new();
    for log in logs {
        let text = std::fs::read_to_string(log).map_err(|e| format!("{log}: {e}"))?;
        windows.extend(parse_log(&text));
    }
    let cal = Calibration::fit(&windows, core1_ms)?;
    let mut err = 0.0;
    let mut frames = 0.0;
    for w in &windows {
        let f = w.frames.max(1.0);
        let model = cal.fixed_ms
            + w.counts
                .iter()
                .map(|(n, v)| cal.cost_of(n) * v / f)
                .sum::<f64>();
        err += (model - w.ms / f).abs() * w.frames;
        frames += w.frames;
    }
    std::fs::write(out, cal.to_text()).map_err(|e| format!("{out}: {e}"))?;
    println!(
        "calibrate: {} windows, {} frames, mean |error| {:.2} ms a frame -> {out}",
        windows.len(),
        frames,
        err / frames.max(1.0)
    );
    Ok(())
}

/// Pull `--device-speed FILE` out of an argument list, leaving the rest for
/// [`Cli::parse`](crate::Cli::parse).
pub fn take_device_speed(args: &mut Vec<String>) -> Result<Option<Calibration>, String> {
    let Some(i) = args.iter().position(|a| a == "--device-speed") else {
        return Ok(None);
    };
    let path = args
        .get(i + 1)
        .cloned()
        .ok_or("--device-speed wants a calibration file")?;
    args.drain(i..=i + 1);
    Calibration::load(path).map(Some)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_calibration_survives_writing_and_reading() {
        let cal = Calibration {
            fixed_ms: 6.5,
            core1_ms: 19.7,
            cost: vec![("px".into(), 0.00045), ("div64".into(), 0.00074)],
        };
        let back = Calibration::parse(&cal.to_text()).unwrap();
        assert_eq!(back.fixed_ms, 6.5);
        assert_eq!(back.core1_ms, 19.7);
        assert!((back.cost_of("div64") - 0.00074).abs() < 1e-12);
        assert_eq!(back.cost_of("nothing"), 0.0);
    }

    #[test]
    fn a_frame_is_no_shorter_than_the_other_core() {
        let cal = Calibration::parse("fixed_ms 2\ncore1_ms 20\ncost px 0.001\n").unwrap();
        let light = cal.frame(&["px"], &[1000]);
        assert_eq!(light.draw_ms, 3.0);
        assert_eq!(light.frame_ms, 20.0);
        let heavy = cal.frame(&["px"], &[40_000]);
        assert_eq!(heavy.frame_ms, 42.0);
        assert!((heavy.fps() - 1000.0 / 42.0).abs() < 1e-9);
    }

    #[test]
    fn the_fit_recovers_the_costs_that_made_the_log() {
        let truth = Calibration::parse("fixed_ms 7\ncost px 0.0005\ncost div64 0.00074\n").unwrap();
        let mut log = String::from("boot banner\n");
        let mut s = 12345u32;
        for _ in 0..40 {
            s = s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let px = 20_000 + u64::from(s >> 16) % 100_000;
            s = s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let div = u64::from(s >> 20) % 4000;
            let frames = 20;
            let ms = truth.frame(&["px", "div64"], &[px, div]).draw_ms * frames as f64;
            log += &format!(
                "[{s}] {}\n",
                heartbeat_line(frames, ms, &["px", "div64"], &[px * frames, div * frames])
            );
        }
        let fit = Calibration::fit(&parse_log(&log), 19.7).unwrap();
        assert!((fit.fixed_ms - 7.0).abs() < 1e-3, "{fit:?}");
        assert!((fit.cost_of("px") - 0.0005).abs() < 1e-8, "{fit:?}");
        assert!((fit.cost_of("div64") - 0.00074).abs() < 1e-7, "{fit:?}");
        assert_eq!(fit.core1_ms, 19.7);
    }

    #[test]
    fn a_counter_that_explains_nothing_fits_to_zero_not_below() {
        let mut log = String::new();
        for i in 0..10u64 {
            let px = 10_000 + i * 3000;
            let noise = (i * 7919) % 13;
            let ms = 5.0 + 0.001 * px as f64;
            log += &format!(
                "{}\n",
                heartbeat_line(1, ms, &["px", "noise"], &[px, noise])
            );
        }
        let fit = Calibration::fit(&parse_log(&log), 0.0).unwrap();
        assert!(fit.cost_of("noise") >= 0.0);
        assert!(fit.cost_of("noise") < 1e-6, "{fit:?}");
        assert!((fit.cost_of("px") - 0.001).abs() < 1e-6);
    }

    #[test]
    fn the_pacer_waits_as_long_as_the_board_would() {
        let mut p = Pacer::new(Calibration::parse("fixed_ms 10\ncost px 0.001").unwrap());
        p.heartbeat = false;
        assert!(p.due(0));
        let c = p.frame(0, &["px"], &[5000]);
        assert_eq!(c.frame_ms, 15.0);
        assert!(!p.due(14_999));
        assert!(p.due(15_000));
        p.frame(15_000, &["px"], &[0]);
        assert!(!p.due(24_999) && p.due(25_000));
        p.frame(900_000, &["px"], &[0]);
        assert!(
            !p.due(909_999) && p.due(910_000),
            "a stall restarts the clock"
        );
    }

    #[test]
    fn the_device_speed_argument_is_taken_out_of_the_rest() {
        let dir = std::env::temp_dir().join(format!("rp-cal-{}", std::process::id()));
        std::fs::write(&dir, "fixed_ms 3\n").unwrap();
        let mut args: Vec<String> = [
            "--scale",
            "2",
            "--device-speed",
            dir.to_str().unwrap(),
            "--bare",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        let cal = take_device_speed(&mut args).unwrap().unwrap();
        assert_eq!(cal.fixed_ms, 3.0);
        assert_eq!(args, ["--scale", "2", "--bare"]);
        std::fs::remove_file(dir).ok();
    }
}
