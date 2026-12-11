import GLib from 'gi://GLib';
import Gio from 'gi://Gio';
import St from 'gi://St';
import Clutter from 'gi://Clutter';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import * as PanelMenu from 'resource:///org/gnome/shell/ui/panelMenu.js';
import * as PopupMenu from 'resource:///org/gnome/shell/ui/popupMenu.js';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';

function readStats() {
    try {
        const [, bytes] = Gio.File.new_for_path('/run/powercalc').load_contents(null);
        const stats = {};
        for (const line of new TextDecoder().decode(bytes).split('\n')) {
            const [k, v] = line.split('=');
            if (v !== undefined) stats[k] = v;
        }
        return stats;
    } catch {
        return null;
    }
}

export default class PowerCalc extends Extension {
    enable() {
        this._button = new PanelMenu.Button(0.0, 'Power Calc');
        this._label = new St.Label({text: '⚡ …', y_align: Clutter.ActorAlign.CENTER});
        this._button.add_child(this._label);
        this._today = new PopupMenu.PopupMenuItem('', {reactive: false});
        this._now = new PopupMenu.PopupMenuItem('', {reactive: false});
        this._cal = new PopupMenu.PopupMenuItem('', {reactive: false});
        for (const item of [this._today, this._now, this._cal])
            this._button.menu.addMenuItem(item);
        Main.panel.addToStatusArea(this.uuid, this._button);
        this._update();
        this._timer = GLib.timeout_add_seconds(GLib.PRIORITY_LOW, 30, () => {
            this._update();
            return GLib.SOURCE_CONTINUE;
        });
    }

    _update() {
        const s = readStats();
        if (!s) {
            this._label.text = '⚡ …';
            this._cal.label.text = 'powercalc service not running';
            return;
        }
        this._label.text = `⚡ ${Number(s.month_kwh).toFixed(2)} kWh · Tk ${Number(s.cost).toFixed(0)}`;
        this._today.label.text = `Today: ${Number(s.today_kwh).toFixed(3)} kWh`;
        this._now.label.text = `Now: ${s.watts} W`;
        this._cal.label.text = s.calibrated === '1' ? 'Calibrated' : 'Calibrating (needs 30 min on battery)';
    }

    disable() {
        GLib.source_remove(this._timer);
        this._timer = null;
        this._button.destroy();
        this._button = this._label = this._today = this._now = this._cal = null;
    }
}
