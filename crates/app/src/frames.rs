//! How long the frames of the window take.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

const KEPT: usize = 30_000;

/// The last frames drawn.
#[derive(Default)]
pub struct Frames {
    /// Start, and processor time spent.
    list: VecDeque<(Instant, Duration)>,
}

/// Frames of some span of time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Speed {
    pub frames: usize,
    pub per_second: f64,
    /// Processor time of a frame, seconds: middle and worst.
    pub work: f64,
    pub work_worst: f64,
    /// Longest wait between two frames, seconds.
    pub gap_worst: f64,
}

impl Frames {
    pub fn add(&mut self, start: Instant, spent: Duration) {
        if self.list.len() == KEPT {
            self.list.pop_front();
        }
        self.list.push_back((start, spent));
    }

    /// Processor time of the frames in seconds, newest first.
    pub fn newest(&self) -> impl Iterator<Item = f32> + '_ {
        self.list.iter().rev().map(|(_, spent)| spent.as_secs_f32())
    }

    /// Frames per second just now; none when the window rests.
    pub fn rate(&self) -> Option<f64> {
        let last = self.list.back()?.0;
        let begin = last.checked_sub(Duration::from_secs(1))?;
        self.since(begin).map(|speed| speed.per_second)
    }

    /// How many since then.
    pub fn count(&self, begin: Instant) -> usize {
        self.list
            .iter()
            .rev()
            .take_while(|it| it.0 >= begin)
            .count()
    }

    /// None with fewer than three frames since then.
    pub fn since(&self, begin: Instant) -> Option<Speed> {
        let list: Vec<_> = self.list.iter().filter(|(t, _)| *t >= begin).collect();
        let [first, _, .., last] = list.as_slice() else {
            return None;
        };
        let span = (last.0 - first.0).as_secs_f64();
        let gaps = list.windows(2).map(|w| (w[1].0 - w[0].0).as_secs_f64());
        let mut work: Vec<f64> = list.iter().map(|(_, d)| d.as_secs_f64()).collect();
        work.sort_by(f64::total_cmp);
        (span > 0.0).then(|| Speed {
            frames: list.len(),
            per_second: (list.len() - 1) as f64 / span,
            work: work[work.len() / 2],
            work_worst: work[work.len() - 1],
            gap_worst: gaps.fold(0.0, f64::max),
        })
    }
}

impl std::fmt::Display for Speed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let ms = |s: f64| 1e3 * s;
        let pace = if self.work * self.per_second < 0.7 {
            "The screen or the graphics card sets the pace, not the processor."
        } else {
            "The processor sets the pace."
        };
        writeln!(f, "  Frames per second     {:.0}", self.per_second)?;
        writeln!(
            f,
            "  Processor per frame   {:.1} ms, at most {:.1} ms",
            ms(self.work),
            ms(self.work_worst)
        )?;
        writeln!(f, "  Longest pause         {:.1} ms", ms(self.gap_worst))?;
        write!(f, "  {pace}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_steady_run_with_one_hitch() {
        let mut f = Frames::default();
        let t0 = Instant::now();
        let ms = Duration::from_millis;
        assert_eq!(f.since(t0), None);
        let mut t = t0;
        for i in 0..100 {
            f.add(t, ms(if i == 50 { 40 } else { 2 }));
            t += ms(if i == 50 { 50 } else { 10 });
        }
        let s = f.since(t0).unwrap();
        assert_eq!(s.frames, 100);
        assert!((s.gap_worst - 0.05).abs() < 1e-9);
        assert!((s.per_second - 99.0 / 1.03).abs() < 0.1, "{s:?}");
        assert!((s.work - 0.002).abs() < 1e-9 && (s.work_worst - 0.04).abs() < 1e-9);
        // only the later part
        let calm = f.since(t0 + ms(600)).unwrap();
        assert!((calm.gap_worst - 0.01).abs() < 1e-9);
        let text = s.to_string();
        assert!(text.contains("Frames per second     96"), "{text}");
        assert!(text.contains("Longest pause         50.0 ms"), "{text}");
    }
}
