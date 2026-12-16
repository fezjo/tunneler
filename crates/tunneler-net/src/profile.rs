use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

const CAP: usize = 600;

#[derive(Default)]
pub struct Samples {
    values: VecDeque<f32>,
}

impl Samples {
    pub fn add(&mut self, start: Instant) {
        self.add_duration(start.elapsed());
    }

    pub fn add_duration(&mut self, duration: Duration) {
        if self.values.len() == CAP {
            self.values.pop_front();
        }
        self.values
            .push_back(duration.as_secs_f64() as f32 * 1000.0);
    }

    pub fn report(&mut self, name: &str) -> Option<String> {
        if self.values.is_empty() {
            return None;
        }
        let n = self.values.len();
        let mut values: Vec<f32> = self.values.drain(..).collect();
        values.sort_by(f32::total_cmp);
        let pick = |q: f32| values[((values.len() - 1) as f32 * q) as usize];
        Some(format!(
            "{name} p50 {:.3} p95 {:.3} p99 {:.3} p997 {:.3} p100 {:.3} ms  n {n}",
            pick(0.5),
            pick(0.95),
            pick(0.99),
            pick(0.997),
            values[values.len() - 1]
        ))
    }
}

#[derive(Default)]
pub struct TickProfile {
    pub gap: Samples,
    pub work: Samples,
    pub tick: Samples,
    pub broadcast: Samples,
}

impl TickProfile {
    pub fn report(&mut self, tick: u64) -> Option<String> {
        let work = self.work.report(&format!("work tick {tick}"))?;
        let mut lines = vec![work];
        lines.extend(self.tick.report("tick").map(|line| format!("  {line}")));
        lines.extend(
            self.broadcast
                .report("broadcast")
                .map(|line| format!("  {line}")),
        );
        lines.extend(self.gap.report("gap").map(|line| format!("  {line}")));
        Some(lines.join("\n"))
    }
}
