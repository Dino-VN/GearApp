// The battery of each device on the top bar of GNOME. A click shows the devices and their DPI levels, scrolling changes the level.
// GNOME reads this where GearApp is installed, so it is replaced with every update of the app; see desktop/bar.sh.
import Clutter from 'gi://Clutter';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import GObject from 'gi://GObject';
import St from 'gi://St';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import * as PanelMenu from 'resource:///org/gnome/shell/ui/panelMenu.js';
import * as PopupMenu from 'resource:///org/gnome/shell/ui/popupMenu.js';

const APP = GLib.build_filenamev([GLib.get_user_data_dir(), 'gearapp', 'app', 'gearapp']);
const NONE = {running: false, language: '', low: 15, devices: []};

function look(device, low) {
    if (device.charging) return 'gearapp-charging';
    if (!device.online) return 'gearapp-asleep';
    return device.battery !== null && device.battery <= low ? 'gearapp-low' : '';
}

const Indicator = GObject.registerClass(class GearAppIndicator extends PanelMenu.Button {
    _init() {
        super._init(0.5, 'GearApp');
        this._box = new St.BoxLayout({style_class: 'panel-status-menu-box'});
        this.add_child(this._box);
        this._turned = 0;
        this._stepped = 0;
        this.show_status(NONE);
    }

    show_status(status) {
        this._status = status;
        const devices = status.running ? status.devices : [];
        this._box.destroy_all_children();
        for (const device of devices.filter(d => !d.hidden)) {
            // A mouse on its cable has no battery to show, but its DPI.
            const text = device.battery !== null ? `${device.battery}%` : device.dpi !== null ? `${device.dpi}` : '';
            if (!text) continue;
            const style = look(device, status.low);
            this._box.add_child(new St.Icon({
                icon_name: device.kind === 'keyboard' ? 'input-keyboard-symbolic' : 'input-mouse-symbolic',
                style_class: `system-status-icon ${style}`,
            }));
            this._box.add_child(new St.Label({text, y_align: Clutter.ActorAlign.CENTER, style_class: `gearapp-text ${style}`}));
        }
        this.visible = this._box.get_n_children() > 0;
        // Not under the hand of who is choosing, unless it is what was chosen.
        const menu = JSON.stringify([status.language, devices]);
        if (menu !== this._drawn) {
            this._drawn = menu;
            this._fill(devices);
        }
    }

    _fill(devices) {
        const vi = this._status.language === 'vi';
        this.menu.removeAll();
        for (const device of devices) {
            this.menu.addMenuItem(new PopupMenu.PopupSeparatorMenuItem(device.name));
            const about = new PopupMenu.PopupMenuItem(device.detail, {reactive: false});
            this.menu.addMenuItem(about);
            device.levels.forEach((dpi, i) => {
                const item = new PopupMenu.PopupMenuItem(`${dpi} DPI`, {reactive: device.online});
                item.setOrnament(device.level === i + 1 ? PopupMenu.Ornament.DOT : PopupMenu.Ornament.NONE);
                item.connect('activate', () => this.ask('--dpi', `${dpi}`, '--device', device.name));
                this.menu.addMenuItem(item);
            });
        }
        this.menu.addMenuItem(new PopupMenu.PopupSeparatorMenuItem());
        this.menu.addAction(vi ? 'Mở GearApp' : 'Open GearApp', () => this.ask());
    }

    ask(...words) {
        try {
            Gio.Subprocess.new([APP, ...words], Gio.SubprocessFlags.STDOUT_SILENCE | Gio.SubprocessFlags.STDERR_SILENCE);
        } catch (e) {
            logError(e, 'GearApp');
        }
    }

    vfunc_scroll_event(event) {
        const way = event.get_scroll_direction();
        if (way === Clutter.ScrollDirection.SMOOTH) this._turned -= event.get_scroll_delta()[1];
        else if (way === Clutter.ScrollDirection.UP) this._turned = 1;
        else if (way === Clutter.ScrollDirection.DOWN) this._turned = -1;
        // A wheel also sends its steps as smooth ones, and a touchpad many small ones.
        const now = GLib.get_monotonic_time();
        if (Math.abs(this._turned) >= 1) {
            if (now - this._stepped > 150000) {
                this._stepped = now;
                this.ask('--dpi', this._turned > 0 ? 'next' : 'prev');
            }
            this._turned = 0;
        }
        return Clutter.EVENT_STOP;
    }
});

export default class GearAppExtension extends Extension {
    enable() {
        this._indicator = new Indicator();
        Main.panel.addToStatusArea(this.uuid, this._indicator);
        this._stop = new Gio.Cancellable();
        this._follow(this._stop);
    }

    disable() {
        this._stop.cancel();
        this._stop = null;
        if (this._wait) GLib.source_remove(this._wait);
        this._wait = 0;
        this._app?.force_exit();
        this._app = null;
        this._indicator.destroy();
        this._indicator = null;
    }

    // `--watch` writes a line after every change. It ends when GearApp was updated, and the new one takes over.
    _follow(stop) {
        const later = () => {
            if (stop.is_cancelled()) return;
            this._app = null;
            this._wait = GLib.timeout_add_seconds(GLib.PRIORITY_DEFAULT, 3, () => {
                this._wait = 0;
                this._follow(stop);
                return GLib.SOURCE_REMOVE;
            });
        };
        try {
            this._app = Gio.Subprocess.new([APP, '--status', '--watch'], Gio.SubprocessFlags.STDOUT_PIPE | Gio.SubprocessFlags.STDERR_SILENCE);
        } catch {
            this._indicator.show_status(NONE);
            later();
            return;
        }
        const lines = new Gio.DataInputStream({base_stream: this._app.get_stdout_pipe()});
        const next = () => lines.read_line_async(GLib.PRIORITY_DEFAULT, stop, (_, result) => {
            let line = null;
            try {
                [line] = lines.read_line_finish_utf8(result);
            } catch {}
            if (stop.is_cancelled()) return;
            if (line === null) {
                later();
                return;
            }
            try {
                this._indicator.show_status(JSON.parse(line));
            } catch (e) {
                logError(e, 'GearApp');
            }
            next();
        });
        next();
    }
}
