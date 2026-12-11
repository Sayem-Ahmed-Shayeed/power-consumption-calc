# Laptop kWh Meter Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A root Rust service that estimates this laptop's wall-side kWh and cost for the month, shown in the GNOME top bar.

**Architecture:** `src/meter.rs` holds the pure logic (fit, accounting, rollover, state text), tested with `cargo test`. `src/main.rs` reads sysfs every 10 s, feeds the meter, and writes the state and output files. A GNOME Shell extension reads the output file every 30 s.

**Tech Stack:** Rust std only (local time via libc `localtime_r` declared with `extern "C"`), systemd, GNOME Shell 50 ESM extension.

**Spec:** `/run/media/sha-weed/adc6c87e-0116-4a25-a6e9-8555193c1e51/power_consumption_calc/docs/superpowers/specs/2026-12-11-laptop-kwh-meter-design.md`

## Global Constraints
- No crates in `[dependencies]`.
- Sample every 10 s. Save state every 60 s. Skip system estimate when dt > 60 s.
- Charger efficiency 0.88. Battery charge efficiency 0.95.
- Calibrated after 180 battery samples (30 min). Fallback `cpu_W + 4 + 3·brightness`.
- State `/var/lib/powercalc/state`, output `/run/powercalc` (mode 644), rate `/etc/powercalc.conf` (default 8.0 Tk/kWh).
- Not a git repo, so no commit steps (the user commits on request).

## Review Focus
- Constant screen brightness in every battery sample: the fit must not return NaN/inf (ridge term). Test in Task 1.
- RAPL counter wraparound: CPU watts must stay sane, not huge. Test in Task 1.
- Charging while powered off or suspended: battery gain counted on the next sample. Test in Task 1.
- First sample after boot (no previous energy): nothing added, no panic. Test in Task 1.
- Missing/corrupt state file or rate file: start fresh / use 8.0, never crash. Test in Task 1 (parse of garbage).

---

### Task 1: Meter logic

**Files:** Create `Cargo.toml`, `src/meter.rs` (with `#[cfg(test)] mod tests`), stub `src/main.rs`.

**Interfaces (Produces):**
- `pub struct Sample { pub on_ac: bool, pub bat_w: f64, pub energy_wh: f64, pub cpu_w: f64, pub bright: f64, pub dt_s: f64 }`
- `pub struct Meter { pub month_kwh: f64, pub today_kwh: f64, pub est_w: f64, .. }` with `Default`
- `impl Meter { pub fn step(&mut self, s: &Sample, day_key: u32); pub fn calibrated(&self) -> bool; pub fn to_text(&self) -> String; pub fn from_text(t: &str) -> Meter }` (`day_key` = yyyymmdd, month = day_key/100. `from_text` of garbage returns `Default`.)
- `pub fn delta_uj(prev: u64, now: u64, max: u64) -> u64`

Algorithm for `step`: roll over (month change resets month+today, day change resets today) → battery gain `max(0, energy_wh - last)` if last known, add `gain/0.95/0.88/1000` → if `on_ac && dt<=60` add `est_w*dt/3600/0.88/1000` → if `!on_ac && bat_w>0 && dt<=60` add (cpu_w, bright, bat_w) to fit sums → `last = energy_wh`. `est_w` = fit prediction (normal equations for `[cpu, bright, 1]`, plus 1e-6 on the diagonal) when calibrated, else the fallback, and never below `cpu_w`.

- [ ] **Step 1: Write tests:** `fit_recovers_linear` (samples from `2·cpu+5·b+3`, 200 of them, predict at cpu=4,b=0.5 ≈ 13.5 ±0.01) · `constant_brightness_finite` · `wrap` (`delta_uj(max-10, 5, max) == 16`, the counter runs 0..=max) and no-wrap `delta_uj(5, 9, max) == 4` · `ac_hour_counts` (on AC, cpu 10, uncalibrated, b=0 → est 14 W, 360 × 10 s ≈ 14/0.88/1000 kWh) · `battery_adds_nothing_then_charge_counts` (discharge 10 Wh → 0, then +10 Wh on AC with dt=3600 → only gain counted: 10/0.95/0.88/1000) · `first_sample_no_add` · `rollover` (day change resets today, month change resets both) · `text_roundtrip` and `garbage_text_is_default`.
- [ ] **Step 2:** `cargo test` → fails to compile.
- [ ] **Step 3:** Implement in `src/meter.rs`.
- [ ] **Step 4:** `cargo test` → all pass.

### Task 2: Service loop, unit and installer

**Files:** `src/main.rs`, `powercalc.service`, `install.sh`.

**Interfaces (Consumes):** Task 1 API.

- `main`: load state, loop: read `/sys/class/power_supply/{ADP0/online,BAT0/power_now (µW),BAT0/energy_now (µWh)}`, `/sys/class/powercap/intel-rapl:0/{energy_uj,max_energy_range_uj}`, `/sys/class/backlight/intel_backlight/{brightness,max_brightness}`. dt from `Instant`. `day_key` via `localtime_r`. `step`, write `/run/powercalc` as `key=value` lines: `month_kwh today_kwh cost watts calibrated rate`. Every 6th loop write state via temp file + rename. A missing sensor reads as 0, not a panic.
- Unit: `Type=simple`, `ExecStart=/usr/local/bin/powercalc`, `Restart=always`, `Nice=19`, `WantedBy=multi-user.target`.
- `install.sh` (run with sudo): build release as the invoking user, install binary + unit, create `/etc/powercalc.conf` with `8` if absent, `systemctl enable --now powercalc`, copy extension into `$SUDO_USER`'s `~/.local/share/gnome-shell/extensions/powercalc@local`.

- [ ] **Step 1:** `cargo build --release` → no warnings.
- [ ] **Step 2:** Run `sudo ./target/release/powercalc` for 30 s, then `cat /run/powercalc` → six keys, watts > 0.

### Task 3: GNOME top-bar extension

**Files:** `extension/metadata.json` (uuid `powercalc@local`, shell-version `["50"]`), `extension/extension.js`.

- `PanelMenu.Button` with `St.Label` `⚡ {month_kwh:.2f} kWh · Tk {cost:.0f}` (`⚡ …` when the file is missing). Menu items: `Today: x kWh`, `Now: x W`, `Calibrating (needs 30 min on battery)` or `Calibrated`. Read the file with `Gio.File.load_contents` every 30 s via `GLib.timeout_add_seconds`. Remove the timeout and destroy the button in `disable()`.

- [ ] **Step 1:** `gnome-extensions enable powercalc@local` after re-login → label visible.
