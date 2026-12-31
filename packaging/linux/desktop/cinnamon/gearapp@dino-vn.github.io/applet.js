// The battery of each device on the panel of Cinnamon. A click shows the devices and their DPI levels, scrolling changes the level.
// Cinnamon reads this where GearApp is installed, so it is replaced with every update of the app; see desktop/bar.sh.
const Applet = imports.ui.applet;
const Clutter = imports.gi.Clutter;
const Gio = imports.gi.Gio;
const GLib = imports.gi.GLib;
const PopupMenu = imports.ui.popupMenu;
const St = imports.gi.St;

const APP = GLib.build_filenamev([GLib.get_user_data_dir(), 'gearapp', 'app', 'gearapp']);
const NONE = {running: false, language: '', low: 15, devices: []};

class GearAppApplet extends Applet.Applet {
    constructor(orientation, panel_height, instance_id) {
        super(orientation, panel_height, instance_id);
        this.setAllowedLayout(Applet.AllowedLayout.BOTH);
        this._vertical = orientation === St.Side.LEFT || orientation === St.Side.RIGHT;
        this._box = new St.BoxLayout();
        this.actor.add_actor(this._box);
        this._manager = new PopupMenu.PopupMenuManager(this);
        this._menu = new Applet.AppletPopupMenu(this, orientation);
        this._manager.addMenu(this._menu);
        this.actor.connect('scroll-event', (_, event) => this._scrolled(event));
        this._stepped = 0;
        this._show(NONE);
        this._stop = new Gio.Cancellable();
        this._follow(this._stop);
    }

    _show(status) {
        this._status = status;
        const devices = status.running ? status.devices : [];
        this._box.destroy_all_children();
        this._box.set_vertical(this._vertical);
        for (const device of devices.filter(d => !d.hidden)) {
            // A mouse on its cable has no battery to show, but its DPI.
            const text = device.battery !== null ? `${device.battery}%` : device.dpi !== null ? `${device.dpi}` : '';
            if (!text) continue;
            const color = device.charging ? 'color: #57e389;' : device.online && device.battery !== null && device.battery <= status.low ? 'color: #ff7b63;' : '';
            const opacity = device.online || device.charging ? 255 : 140;
            this._box.add_actor(new St.Icon({
                icon_name: device.kind === 'keyboard' ? 'input-keyboard-symbolic' : 'input-mouse-symbolic',
                icon_type: St.IconType.SYMBOLIC, icon_size: this.getPanelIconSize(St.IconType.SYMBOLIC), style: color, opacity,
            }));
            if (!this._vertical) this._box.add_actor(new St.Label({text, style: `padding: 0 5px 0 3px; ${color}`, opacity, y_align: Clutter.ActorAlign.CENTER, y_expand: true}));
        }
        this.actor.visible = this._box.get_n_children() > 0;
        this.set_applet_tooltip(devices.map(d => `${d.name} · ${d.detail}`).join('\n'));
        const menu = JSON.stringify([status.language, devices]);
        if (menu !== this._drawn) {
            this._drawn = menu;
            this._fill(devices);
        }
    }

    _fill(devices) {
        this._menu.removeAll();
        for (const device of devices) {
            this._menu.addMenuItem(new PopupMenu.PopupMenuItem(device.name, {reactive: false}));
            this._menu.addMenuItem(new PopupMenu.PopupMenuItem(device.detail, {reactive: false}));
            device.levels.forEach((dpi, i) => {
                const item = new PopupMenu.PopupMenuItem(`${dpi} DPI`, {reactive: device.online});
                item.setShowDot(device.level === i + 1);
                item.connect('activate', () => this._ask('--dpi', `${dpi}`, '--device', device.name));
                this._menu.addMenuItem(item);
            });
            this._menu.addMenuItem(new PopupMenu.PopupSeparatorMenuItem());
        }
        this._menu.addAction(this._status.language === 'vi' ? 'Mở GearApp' : 'Open GearApp', () => this._ask());
    }

    _ask(...words) {
        try {
            Gio.Subprocess.new([APP, ...words], Gio.SubprocessFlags.STDOUT_SILENCE | Gio.SubprocessFlags.STDERR_SILENCE);
        } catch (e) {
            global.logError(e);
        }
    }

    _scrolled(event) {
        const way = event.get_scroll_direction();
        const now = GLib.get_monotonic_time();
        if ((way === Clutter.ScrollDirection.UP || way === Clutter.ScrollDirection.DOWN) && now - this._stepped > 150000) {
            this._stepped = now;
            this._ask('--dpi', way === Clutter.ScrollDirection.UP ? 'next' : 'prev');
        }
        return Clutter.EVENT_STOP;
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
        } catch (e) {
            this._show(NONE);
            later();
            return;
        }
        const lines = new Gio.DataInputStream({base_stream: this._app.get_stdout_pipe()});
        const next = () => lines.read_line_async(GLib.PRIORITY_DEFAULT, stop, (_, result) => {
            let line = null;
            try {
                [line] = lines.read_line_finish_utf8(result);
            } catch (e) {}
            if (stop.is_cancelled()) return;
            if (line === null) {
                later();
                return;
            }
            try {
                this._show(JSON.parse(line));
            } catch (e) {
                global.logError(e);
            }
            next();
        });
        next();
    }

    on_applet_clicked() {
        this._menu.toggle();
    }

    on_orientation_changed(orientation) {
        this._vertical = orientation === St.Side.LEFT || orientation === St.Side.RIGHT;
        this._show(this._status);
    }

    on_panel_height_changed() {
        this._show(this._status);
    }

    on_applet_removed_from_panel() {
        this._stop.cancel();
        if (this._wait) GLib.source_remove(this._wait);
        if (this._app) this._app.force_exit();
        this._menu.destroy();
    }
}

function main(metadata, orientation, panel_height, instance_id) {
    return new GearAppApplet(orientation, panel_height, instance_id);
}
