# powercalc

An ultra-lightweight Rust service that estimates how many kWh your Linux laptop has drawn from the wall this month, and what it costs. A GNOME top-bar extension shows it as `⚡ 3.21 kWh · Tk 26`.

## How it measures
- **On battery:** the battery reports the laptop's true total draw. powercalc uses these readings to learn how total watts relate to CPU package power (Intel RAPL) and screen brightness on *your* machine.
- **On AC:** it estimates the laptop's draw from what it learned, and adds the energy measured going into the battery.
- **Charger losses:** wall energy assumes 88% charger efficiency and 95% battery charge efficiency.

Expect about ±10% accuracy, mostly from the assumed charger efficiency. It shows "Calibrating" until it has 30 minutes of battery data.

## Install (GNOME 50, Intel CPU)
```sh
sudo ./install.sh
# log out and back in, then:
gnome-extensions enable powercalc@local
```
Set your electricity rate (currency per kWh) in `/etc/powercalc.conf`. The default is 8.

Live numbers: `cat /run/powercalc`. Saved state: `/var/lib/powercalc/state`.

Std-only Rust, no crates. The binary is about 340 KB, takes a reading every 10 s and saves every 60 s.
