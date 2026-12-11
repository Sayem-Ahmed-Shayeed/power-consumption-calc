//! Pure accounting: learns total draw on battery, estimates it on AC, sums wall-side kWh.

pub const CHARGER_EFF: f64 = 0.88;
pub const BATTERY_EFF: f64 = 0.95;
pub const MAX_GAP_S: f64 = 60.0;
const CALIBRATED_N: u64 = 180; // 30 min of 10 s battery samples
const MAX_CPU_W: f64 = 80.0; // above this the reading is a resume/counter glitch, not real load

pub struct Sample {
    pub on_ac: bool,
    pub bat_w: f64,
    pub energy_wh: f64,
    pub cpu_w: f64,
    pub bright: f64,
    pub dt_s: f64,
}

#[derive(Default)]
pub struct Meter {
    pub month_kwh: f64,
    pub today_kwh: f64,
    pub est_w: f64,
    day: u32,
    last_wh: Option<f64>,
    n: u64,
    xx: [[f64; 3]; 3],
    xy: [f64; 3],
}

impl Meter {
    pub fn step(&mut self, s: &Sample, day_key: u32) {
        if day_key / 100 != self.day / 100 {
            self.month_kwh = 0.0;
        }
        if day_key != self.day {
            self.today_kwh = 0.0;
            self.day = day_key;
        }
        let mut kwh = 0.0;
        let gap = s.dt_s > MAX_GAP_S;
        // energy_now 0 means a failed read. On battery the gauge can tick up without charging,
        // so only count gains on AC or across a gap (charged while off or asleep).
        let energy_ok = s.energy_wh > 0.0;
        if let (Some(last), true, true) = (self.last_wh, energy_ok, s.on_ac || gap) {
            kwh += (s.energy_wh - last).max(0.0) / BATTERY_EFF / CHARGER_EFF / 1000.0;
        }
        let fresh = !gap && (0.0..=MAX_CPU_W).contains(&s.cpu_w);
        if fresh {
            self.est_w = self.predict(s.cpu_w, s.bright);
        }
        if s.on_ac && fresh {
            kwh += self.est_w * s.dt_s / 3600.0 / CHARGER_EFF / 1000.0;
        }
        if !s.on_ac && s.bat_w > 0.0 && fresh {
            let x = [s.cpu_w, s.bright, 1.0];
            for i in 0..3 {
                for j in 0..3 {
                    self.xx[i][j] += x[i] * x[j];
                }
                self.xy[i] += x[i] * s.bat_w;
            }
            self.n += 1;
        }
        self.month_kwh += kwh;
        self.today_kwh += kwh;
        if energy_ok {
            self.last_wh = Some(s.energy_wh);
        }
    }

    pub fn calibrated(&self) -> bool {
        self.n >= CALIBRATED_N
    }

    /// Estimated total laptop draw in watts.
    pub fn predict(&self, cpu_w: f64, bright: f64) -> f64 {
        let p = match self.coef() {
            Some(c) if self.calibrated() => c[0] * cpu_w + c[1] * bright + c[2],
            _ => cpu_w + 4.0 + 3.0 * bright,
        };
        p.max(cpu_w)
    }

    // Least squares via normal equations. Ridge scaled by n keeps it solvable when
    // brightness never changes (brightness and intercept are then collinear).
    fn coef(&self) -> Option<[f64; 3]> {
        let mut a = self.xx;
        let mut b = self.xy;
        for i in 0..3 {
            a[i][i] += 1e-6 * self.n as f64;
        }
        for c in 0..3 {
            let p = (c..3).max_by(|&i, &j| a[i][c].abs().total_cmp(&a[j][c].abs()))?;
            a.swap(c, p);
            b.swap(c, p);
            if a[c][c].abs() < 1e-12 {
                return None;
            }
            for r in c + 1..3 {
                let f = a[r][c] / a[c][c];
                for k in c..3 {
                    a[r][k] -= f * a[c][k];
                }
                b[r] -= f * b[c];
            }
        }
        let mut x = [0.0; 3];
        for r in (0..3).rev() {
            x[r] = (b[r] - (r + 1..3).map(|k| a[r][k] * x[k]).sum::<f64>()) / a[r][r];
        }
        x.iter().all(|v| v.is_finite()).then_some(x)
    }

    pub fn to_text(&self) -> String {
        let xx: Vec<String> = self.xx.iter().flatten().map(f64::to_string).collect();
        let xy: Vec<String> = self.xy.iter().map(f64::to_string).collect();
        let last = self.last_wh.map(|v| v.to_string()).unwrap_or_default();
        format!(
            "day={}\nmonth_kwh={}\ntoday_kwh={}\nlast_wh={}\nn={}\nxx={}\nxy={}\n",
            self.day, self.month_kwh, self.today_kwh, last, self.n, xx.join(" "), xy.join(" ")
        )
    }

    /// Unreadable or corrupt state starts fresh rather than crashing the service.
    pub fn from_text(t: &str) -> Meter {
        Self::parse(t).unwrap_or_default()
    }

    fn parse(t: &str) -> Option<Meter> {
        let mut m = Meter::default();
        let floats = |v: &str| v.split(' ').map(|f| f.parse::<f64>().ok()).collect::<Option<Vec<_>>>();
        for line in t.lines() {
            let (k, v) = line.split_once('=')?;
            match k {
                "day" => m.day = v.parse().ok()?,
                "month_kwh" => m.month_kwh = v.parse().ok()?,
                "today_kwh" => m.today_kwh = v.parse().ok()?,
                "last_wh" => m.last_wh = if v.is_empty() { None } else { Some(v.parse().ok()?) },
                "n" => m.n = v.parse().ok()?,
                "xx" => {
                    let f = floats(v).filter(|f| f.len() == 9)?;
                    for i in 0..9 {
                        m.xx[i / 3][i % 3] = f[i];
                    }
                }
                "xy" => m.xy = floats(v)?.try_into().ok()?,
                _ => return None,
            }
        }
        Some(m)
    }
}

/// Microjoules elapsed on a RAPL counter that runs 0..=max and wraps. None if a read is bogus.
pub fn delta_uj(prev: u64, now: u64, max: u64) -> Option<u64> {
    if max == 0 || prev > max || now > max {
        return None;
    }
    Some(if now >= prev { now - prev } else { max - prev + now + 1 })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bat(cpu: f64, b: f64, w: f64) -> Sample {
        Sample { on_ac: false, bat_w: w, energy_wh: 30.0, cpu_w: cpu, bright: b, dt_s: 10.0 }
    }
    fn ac(cpu: f64, energy: f64, dt: f64) -> Sample {
        Sample { on_ac: true, bat_w: 0.0, energy_wh: energy, cpu_w: cpu, bright: 0.0, dt_s: dt }
    }
    const D: u32 = 20261212;

    #[test]
    fn fit_recovers_linear() {
        let mut m = Meter::default();
        for i in 0..200 {
            let (cpu, b) = ((i % 17) as f64, (i % 7) as f64 / 6.0);
            m.step(&bat(cpu, b, 2.0 * cpu + 5.0 * b + 3.0), D);
        }
        assert!(m.calibrated());
        assert!((m.predict(4.0, 0.5) - 13.5).abs() < 0.01, "{}", m.predict(4.0, 0.5));
    }

    #[test]
    fn constant_brightness_finite() {
        let mut m = Meter::default();
        for i in 0..200 {
            let cpu = (i % 11) as f64;
            m.step(&bat(cpu, 0.4, 1.5 * cpu + 6.0), D);
        }
        let p = m.predict(5.0, 0.4);
        assert!(p.is_finite() && (p - 13.5).abs() < 0.05, "{p}");
    }

    #[test]
    fn wrap() {
        let max = 262143328850;
        assert_eq!(delta_uj(max - 10, 5, max), Some(16));
        assert_eq!(delta_uj(5, 9, max), Some(4));
    }

    #[test]
    fn bad_rapl_reads_give_none() {
        assert_eq!(delta_uj(5, 9, 0), None); // max_energy_range_uj unreadable
        assert_eq!(delta_uj(5, 9, 8), None); // reading above max is bogus
    }

    #[test]
    fn ac_hour_counts() {
        let mut m = Meter::default();
        for _ in 0..361 {
            m.step(&ac(10.0, 36.0, 10.0), D);
        }
        // first sample adds nothing for battery; all 361 samples add system energy (dt=10)
        let want = 14.0 * 3610.0 / 3600.0 / 0.88 / 1000.0;
        assert!((m.month_kwh - want).abs() < 1e-9, "{} vs {want}", m.month_kwh);
        assert!((m.est_w - 14.0).abs() < 1e-9);
    }

    #[test]
    fn battery_adds_nothing_then_charge_counts() {
        let mut m = Meter::default();
        m.step(&Sample { energy_wh: 30.0, ..bat(5.0, 0.5, 10.0) }, D);
        m.step(&Sample { energy_wh: 20.0, ..bat(5.0, 0.5, 10.0) }, D);
        assert_eq!(m.month_kwh, 0.0);
        m.step(&ac(5.0, 30.0, 3600.0), D); // gap > 60 s: only the battery gain counts
        let want = 10.0 / 0.95 / 0.88 / 1000.0;
        assert!((m.month_kwh - want).abs() < 1e-12);
        assert_eq!(m.today_kwh, m.month_kwh);
    }

    #[test]
    fn first_sample_no_add() {
        let mut m = Meter::default();
        m.step(&ac(5.0, 30.0, 3600.0), D);
        assert_eq!(m.month_kwh, 0.0);
    }

    #[test]
    fn rollover() {
        let mut m = Meter::default();
        m.step(&ac(5.0, 30.0, 10.0), D);
        m.step(&ac(5.0, 31.0, 10.0), D);
        let one = m.month_kwh;
        assert!(one > 0.0);
        m.step(&ac(5.0, 31.0, 10.0), D + 1);
        assert!(m.month_kwh > one && m.today_kwh < one);
        m.step(&ac(5.0, 31.0, 10.0), 20270101);
        assert!(m.month_kwh < one && m.month_kwh == m.today_kwh);
    }

    #[test]
    fn text_roundtrip() {
        let mut m = Meter::default();
        for i in 0..50 {
            m.step(&bat(i as f64, 0.3, 9.0), D);
        }
        m.step(&ac(5.0, 35.0, 10.0), D);
        let t = m.to_text();
        assert_eq!(Meter::from_text(&t).to_text(), t);
    }

    #[test]
    fn garbage_text_is_default() {
        assert_eq!(Meter::from_text("??\nmonth=abc\n").to_text(), Meter::default().to_text());
    }

    #[test]
    fn resume_spike_cpu_ignored() {
        let mut m = Meter::default();
        m.step(&bat(1440.0, 0.5, 8.0), D);
        assert_eq!(m.n, 0);
        m.step(&ac(5.0, 30.0, 10.0), D);
        m.step(&ac(1440.0, 30.0, 10.0), D);
        let normal = m.month_kwh;
        assert!(normal < 1e-4, "{normal}");
    }

    #[test]
    fn energy_read_failure_ignored() {
        let mut m = Meter::default();
        m.step(&ac(5.0, 30.0, 3600.0), D);
        m.step(&ac(5.0, 0.0, 3600.0), D);
        m.step(&ac(5.0, 30.0, 3600.0), D);
        assert_eq!(m.month_kwh, 0.0);
    }

    #[test]
    fn battery_gauge_uptick_ignored() {
        let mut m = Meter::default();
        m.step(&Sample { energy_wh: 20.0, ..bat(5.0, 0.5, 10.0) }, D);
        m.step(&Sample { energy_wh: 20.05, ..bat(5.0, 0.5, 10.0) }, D);
        assert_eq!(m.month_kwh, 0.0);
        // but charging while off, booting on battery (gap), still counts
        m.step(&Sample { energy_wh: 30.0, dt_s: f64::INFINITY, ..bat(5.0, 0.5, 10.0) }, D);
        assert!(m.month_kwh > 0.0);
    }
}
