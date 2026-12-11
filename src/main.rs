mod meter;

use meter::{delta_uj, Meter, Sample};
use std::{fs, io::Write, thread, time::{Duration, Instant, SystemTime}};

const STATE: &str = "/var/lib/powercalc/state";
const OUT: &str = "/run/powercalc";
const RATE: &str = "/etc/powercalc.conf";
const PS: &str = "/sys/class/power_supply";
const RAPL: &str = "/sys/class/powercap/intel-rapl:0";
const BL: &str = "/sys/class/backlight/intel_backlight";

/// A missing or unreadable sensor reads as 0 so the service keeps running.
fn num(path: &str) -> f64 {
    fs::read_to_string(path).ok().and_then(|s| s.trim().parse().ok()).unwrap_or(0.0)
}

fn rapl_uj() -> Option<u64> {
    fs::read_to_string(format!("{RAPL}/energy_uj")).ok().and_then(|s| s.trim().parse().ok())
}

/// fsync before rename so a sudden power loss (dead battery) can't leave an empty state file.
fn write_atomic(path: &str, text: &str) {
    let tmp = format!("{path}.tmp");
    let ok = fs::File::create(&tmp).and_then(|mut f| { f.write_all(text.as_bytes())?; f.sync_all() });
    if ok.is_ok() {
        let _ = fs::rename(&tmp, path);
    }
}

#[repr(C)]
struct Tm { sec: i32, min: i32, hour: i32, mday: i32, mon: i32, year: i32, wday: i32, yday: i32, isdst: i32, gmtoff: i64, zone: *const i8 }
extern "C" {
    fn time(t: *mut i64) -> i64;
    fn localtime_r(t: *const i64, tm: *mut Tm) -> *mut Tm;
}

/// Local date as yyyymmdd (std has no local time, libc is already linked).
fn day_key() -> u32 {
    unsafe {
        let t = time(std::ptr::null_mut());
        let mut tm: Tm = std::mem::zeroed();
        localtime_r(&t, &mut tm);
        ((tm.year + 1900) * 10000 + (tm.mon + 1) * 100 + tm.mday) as u32
    }
}

fn main() {
    let _ = fs::create_dir_all("/var/lib/powercalc");
    let mut m = Meter::from_text(&fs::read_to_string(STATE).unwrap_or_default());
    let max_uj = num(&format!("{RAPL}/max_energy_range_uj")) as u64;
    let mut prev_uj = rapl_uj();
    let mut prev_t = Instant::now();
    let mut prev_wall = SystemTime::now();
    let mut dt = f64::INFINITY; // first sample only sets baselines
    for tick in 0u64.. {
        let now_uj = rapl_uj();
        // NaN marks "unknown": the meter then skips the estimate and the fit for this sample.
        let cpu_w = match (prev_uj, now_uj) {
            (Some(p), Some(n)) if dt.is_finite() && dt > 0.0 => delta_uj(p, n, max_uj).map_or(f64::NAN, |d| d as f64 / 1e6 / dt),
            _ => f64::NAN,
        };
        let max_bl = num(&format!("{BL}/max_brightness"));
        let s = Sample {
            on_ac: num(&format!("{PS}/ADP0/online")) == 1.0,
            bat_w: num(&format!("{PS}/BAT0/power_now")) / 1e6,
            energy_wh: num(&format!("{PS}/BAT0/energy_now")) / 1e6,
            cpu_w,
            bright: if max_bl > 0.0 { num(&format!("{BL}/brightness")) / max_bl } else { 0.0 },
            dt_s: dt,
        };
        m.step(&s, day_key());
        let rate = fs::read_to_string(RATE).ok().and_then(|s| s.trim().parse().ok()).unwrap_or(8.93);
        write_atomic(OUT, &format!(
            "month_kwh={:.3}\ntoday_kwh={:.3}\ncost={:.2}\nwatts={:.1}\ncalibrated={}\nrate={}\n",
            m.month_kwh, m.today_kwh, m.month_kwh * rate, m.est_w, m.calibrated() as u8, rate
        ));
        if tick % 6 == 0 {
            write_atomic(STATE, &m.to_text());
        }
        prev_uj = now_uj;
        thread::sleep(Duration::from_secs(10));
        // Instant pauses during suspend but RAPL keeps counting, so a wall-clock jump
        // beyond the monotonic dt means we slept: treat it as a gap.
        let (t, wall) = (Instant::now(), SystemTime::now());
        dt = (t - prev_t).as_secs_f64();
        let wall_dt = wall.duration_since(prev_wall).map_or(0.0, |d| d.as_secs_f64());
        if wall_dt > dt + 5.0 {
            dt = f64::INFINITY;
        }
        (prev_t, prev_wall) = (t, wall);
    }
}
