# Laptop kWh meter: design

## Intent
Show how many kWh this laptop (Lenovo 82H8, i5-1135G7, GNOME 50 on Wayland) has drawn from the wall this month, and what that costs on the electricity bill. It must work on battery and on AC, and stay ultra lightweight.

## Goals / non-goals / anti-goals
- Goal: wall-side kWh for the current month, today's kWh, and cost, visible at a glance in the top bar.
- Goal: as accurate as software allows (about ±10%), honest about being an estimate while on AC.
- Non-goal: history beyond the current month, graphs, per-app breakdown, other devices.
- Anti-goal: a heavy app (GTK/Electron window, many crates, frequent wakeups). Loosening RAPL permissions system-wide (it was locked for a side-channel attack).

## Approaches
- A. Smart plug with energy metering (Shelly local API): ±1–2%, needs a purchase. Not chosen.
- **B. Software-only, self-calibrating (chosen by user).** Learn the laptop's total draw on battery, estimate it on AC.

## How it works
One Rust binary, std only, running as a root systemd service. It wakes every 10 s and reads:
- `BAT0/power_now`, `BAT0/energy_now`, `BAT0/status`, `ADP0/online`
- `intel-rapl:0/energy_uj` (CPU package energy, wraps at `max_energy_range_uj`)
- `intel_backlight/brightness / max_brightness`

Calibration: on battery, `power_now` is the true total draw. Each sample adds to a running least-squares fit of
`total_W = a·cpu_W + b·brightness + c` (3×3 normal equations, stored as sums, so memory stays constant).
The fit counts as calibrated after 30 minutes of battery samples. Until then it uses `cpu_W + 4 W + 3 W·brightness` and flags it "uncalibrated".

Wall energy accounting (no double counting):
- On AC: estimated system draw × dt, plus measured battery energy gain (`energy_now` rise).
- On battery: adds nothing now. That energy is counted when the battery is recharged.
- Everything is divided by charger efficiency 0.88, and battery gain is also divided by charge efficiency 0.95 (both assumed constants).
- Battery gain is state-based (last `energy_now` is saved), so charging during suspend or power-off is still counted. The system estimate is skipped for gaps over 60 s (suspend).

State: `/var/lib/powercalc/state` (month, month kWh, day, today kWh, last `energy_now`, fit sums), saved every minute. It resets on the 1st of the month and at midnight for "today".
Output: `/run/powercalc` (world-readable text): month kWh, today kWh, cost, current estimated watts, calibrated yes/no.
Rate: one number (Tk per kWh) in `/etc/powercalc.conf`, read at each output.

Display: a ~40-line GNOME Shell extension that reads `/run/powercalc` every 30 s and shows `⚡ 3.21 kWh · Tk 26` in the top bar. Clicking it shows today, current watts and calibration status. It adds no extra process.

Install: `cargo build --release`, copy the binary to `/usr/local/bin`, enable the systemd unit, copy the extension to `~/.local/share/gnome-shell/extensions/`, log out and back in (Wayland).

## Checks
Assert-based self-check (`cargo test`) for the least-squares solve, RAPL wraparound, the AC/battery accounting rules, and month/day rollover.

## Left to the builder
File formats, exact sample/save timing, extension styling.
