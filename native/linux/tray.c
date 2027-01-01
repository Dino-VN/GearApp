// The icon in the system tray of Linux: a StatusNotifierItem with a com.canonical.dbusmenu, as KDE, Waybar, Noctalia,
// Quickshell and GNOME with the AppIndicator extension show them.
//
// Same interface as native/windows/tray.c. Everything runs on the interface thread: each turn of the app asks for the chosen
// entries, and that is when the messages of the bus are read. Nothing here waits for the bus after the first connection.
#include <dbus/dbus.h>
#include <malloc.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <unistd.h>
#include "../windows/tray_icon.h"

#define WATCHER   "org.kde.StatusNotifierWatcher"
#define ITEM      "org.kde.StatusNotifierItem"
#define MENU      "com.canonical.dbusmenu"
#define PROPS     "org.freedesktop.DBus.Properties"
#define ITEM_PATH "/StatusNotifierItem"
#define MENU_PATH "/MenuBar"

#define MAX_LABEL   512
#define MAX_DEVICES 12
#define ICON_SIZE   32

enum { ACT_OPEN = 1, ACT_RESCAN = 2, ACT_QUIT = 4, ACT_SETTINGS = 8, ACT_DEVICE = 0x100 };
// The lines of the text in the order native/windows/tray.c tells of; those between have no use here.
enum { LABEL_TIP = 1, LABEL_OPEN = 2, LABEL_RESCAN = 3, LABEL_SETTINGS = 4, LABEL_QUIT = 5, LABEL_EMPTY = 6, LABELS = 14 };
// Entries of the menu; the devices follow from ROW_DEVICE on.
enum { ROW_ROOT, ROW_EMPTY, ROW_LINE_1, ROW_OPEN, ROW_RESCAN, ROW_SETTINGS, ROW_LINE_2, ROW_QUIT, ROW_DEVICE = 100 };

typedef struct {
    int  number;  // What the app calls it, for as long as it runs.
    char label[2 * MAX_LABEL];
} Device;

typedef struct {
    DBusConnection *bus;
    char     name[64];
    bool     refused;     // There is no bus for this session.
    bool     registered;  // A tray took the icon.
    dbus_uint32_t asked;  // The call that registers it, while it is not answered.
    uint64_t actions;
    uint32_t revision;
    char     labels[LABELS][MAX_LABEL];
    Device   devices[MAX_DEVICES];
    int      device_count;
} Tray;

static Tray g_tray = { .revision = 1 };

// ---- Values

static void put_variant(DBusMessageIter *to, int type, const char *sign, const void *value) {
    DBusMessageIter v;
    dbus_message_iter_open_container(to, DBUS_TYPE_VARIANT, sign, &v);
    dbus_message_iter_append_basic(&v, type, value);
    dbus_message_iter_close_container(to, &v);
}

static void put_text(DBusMessageIter *to, const char *text) { put_variant(to, DBUS_TYPE_STRING, "s", &text); }
static void put_bool(DBusMessageIter *to, bool on) { dbus_bool_t b = on; put_variant(to, DBUS_TYPE_BOOLEAN, "b", &b); }

// The pixels as a(iiay): width, height and alpha, red, green, blue.
static void put_pixels(DBusMessageIter *to, bool some) {
    DBusMessageIter list, one, bytes;
    dbus_message_iter_open_container(to, DBUS_TYPE_ARRAY, "(iiay)", &list);
    if (some) {
        static unsigned char argb[ICON_SIZE * ICON_SIZE * 4];
        for (size_t i = 0; i < sizeof argb; i += 4) {
            argb[i] = TRAY_RGBA[i + 3];
            argb[i + 1] = TRAY_RGBA[i];
            argb[i + 2] = TRAY_RGBA[i + 1];
            argb[i + 3] = TRAY_RGBA[i + 2];
        }
        dbus_int32_t size = ICON_SIZE;
        const unsigned char *at = argb;
        dbus_message_iter_open_container(&list, DBUS_TYPE_STRUCT, NULL, &one);
        dbus_message_iter_append_basic(&one, DBUS_TYPE_INT32, &size);
        dbus_message_iter_append_basic(&one, DBUS_TYPE_INT32, &size);
        dbus_message_iter_open_container(&one, DBUS_TYPE_ARRAY, "y", &bytes);
        dbus_message_iter_append_fixed_array(&bytes, DBUS_TYPE_BYTE, &at, sizeof argb);
        dbus_message_iter_close_container(&one, &bytes);
        dbus_message_iter_close_container(&list, &one);
    }
    dbus_message_iter_close_container(to, &list);
}

static void put_icon(DBusMessageIter *to, bool some) {
    DBusMessageIter v;
    dbus_message_iter_open_container(to, DBUS_TYPE_VARIANT, "a(iiay)", &v);
    put_pixels(&v, some);
    dbus_message_iter_close_container(to, &v);
}

static void put_tip(DBusMessageIter *to) {
    DBusMessageIter v, s;
    const char *none = "", *title = "GearApp", *text = g_tray.labels[LABEL_TIP];
    dbus_message_iter_open_container(to, DBUS_TYPE_VARIANT, "(sa(iiay)ss)", &v);
    dbus_message_iter_open_container(&v, DBUS_TYPE_STRUCT, NULL, &s);
    dbus_message_iter_append_basic(&s, DBUS_TYPE_STRING, &none);
    put_pixels(&s, false);
    dbus_message_iter_append_basic(&s, DBUS_TYPE_STRING, &title);
    dbus_message_iter_append_basic(&s, DBUS_TYPE_STRING, &text);
    dbus_message_iter_close_container(&v, &s);
    dbus_message_iter_close_container(to, &v);
}

// ---- Properties of both interfaces

static const char *const ITEM_PROPS[] = { "Category", "Id", "Title", "Status", "WindowId", "IconName", "IconPixmap", "OverlayIconName", "OverlayIconPixmap",
                                          "AttentionIconName", "AttentionIconPixmap", "AttentionMovieName", "IconThemePath", "ToolTip", "ItemIsMenu", "Menu", NULL };
static const char *const MENU_PROPS[] = { "Version", "TextDirection", "Status", "IconThemePath", NULL };

static bool is(const char *a, const char *b) { return !strcmp(a, b); }

static void put_property(DBusMessageIter *to, bool menu, const char *name) {
    if (menu) {
        if (is(name, "Version")) { dbus_uint32_t v = 3; put_variant(to, DBUS_TYPE_UINT32, "u", &v); }
        else if (is(name, "TextDirection")) put_text(to, "ltr");
        else if (is(name, "Status")) put_text(to, "normal");
        else {
            DBusMessageIter v, list;
            dbus_message_iter_open_container(to, DBUS_TYPE_VARIANT, "as", &v);
            dbus_message_iter_open_container(&v, DBUS_TYPE_ARRAY, "s", &list);
            dbus_message_iter_close_container(&v, &list);
            dbus_message_iter_close_container(to, &v);
        }
        return;
    }
    if (is(name, "Category")) put_text(to, "Hardware");
    else if (is(name, "Id")) put_text(to, "gearapp");
    else if (is(name, "Title")) put_text(to, "GearApp");
    else if (is(name, "Status")) put_text(to, "Active");
    else if (is(name, "WindowId")) { dbus_int32_t v = 0; put_variant(to, DBUS_TYPE_INT32, "i", &v); }
    else if (is(name, "IconPixmap")) put_icon(to, true);
    else if (is(name, "OverlayIconPixmap") || is(name, "AttentionIconPixmap")) put_icon(to, false);
    else if (is(name, "ToolTip")) put_tip(to);
    else if (is(name, "ItemIsMenu")) put_bool(to, false);
    else if (is(name, "Menu")) { const char *path = MENU_PATH; put_variant(to, DBUS_TYPE_OBJECT_PATH, "o", &path); }
    else put_text(to, "");  // Names of icons: the pixels are enough, and a name that a theme lacks shows as a broken picture.
}

static bool has_property(bool menu, const char *name) {
    for (const char *const *p = menu ? MENU_PROPS : ITEM_PROPS; *p; p++) if (is(*p, name)) return true;
    return false;
}

static void put_all(DBusMessageIter *to, bool menu) {
    DBusMessageIter list, one;
    dbus_message_iter_open_container(to, DBUS_TYPE_ARRAY, "{sv}", &list);
    for (const char *const *p = menu ? MENU_PROPS : ITEM_PROPS; *p; p++) {
        dbus_message_iter_open_container(&list, DBUS_TYPE_DICT_ENTRY, NULL, &one);
        dbus_message_iter_append_basic(&one, DBUS_TYPE_STRING, p);
        put_property(&one, menu, *p);
        dbus_message_iter_close_container(&list, &one);
    }
    dbus_message_iter_close_container(to, &list);
}

// ---- The menu

// Puts the numbers of the rows into `out`, from the top down.
static int rows(dbus_int32_t *out) {
    int n = 0;
    if (g_tray.device_count == 0) out[n++] = ROW_EMPTY;
    for (int i = 0; i < g_tray.device_count; i++) out[n++] = ROW_DEVICE + g_tray.devices[i].number;
    for (int row = ROW_LINE_1; row <= ROW_QUIT; row++) out[n++] = row;
    return n;
}

static const char *row_label(int row) {
    switch (row) {
        case ROW_EMPTY:    return g_tray.labels[LABEL_EMPTY];
        case ROW_OPEN:     return g_tray.labels[LABEL_OPEN];
        case ROW_RESCAN:   return g_tray.labels[LABEL_RESCAN];
        case ROW_SETTINGS: return g_tray.labels[LABEL_SETTINGS];
        case ROW_QUIT:     return g_tray.labels[LABEL_QUIT];
    }
    for (int i = 0; i < g_tray.device_count; i++) if (row == ROW_DEVICE + g_tray.devices[i].number) return g_tray.devices[i].label;
    return "";
}

static void put_entry(DBusMessageIter *list, const char *key, void (*put)(DBusMessageIter *, const void *), const void *value) {
    DBusMessageIter one;
    dbus_message_iter_open_container(list, DBUS_TYPE_DICT_ENTRY, NULL, &one);
    dbus_message_iter_append_basic(&one, DBUS_TYPE_STRING, &key);
    put(&one, value);
    dbus_message_iter_close_container(list, &one);
}

static void text_value(DBusMessageIter *to, const void *text) { put_text(to, text); }
static void off_value(DBusMessageIter *to, const void *unused) { (void)unused; put_bool(to, false); }

static void put_row_props(DBusMessageIter *to, int row) {
    DBusMessageIter list;
    dbus_message_iter_open_container(to, DBUS_TYPE_ARRAY, "{sv}", &list);
    if (row == ROW_ROOT) put_entry(&list, "children-display", text_value, "submenu");
    else if (row == ROW_LINE_1 || row == ROW_LINE_2) put_entry(&list, "type", text_value, "separator");
    else {
        // An underscore marks the letter to press: two of them stand for one.
        char label[4 * MAX_LABEL];
        size_t n = 0;
        for (const char *c = row_label(row); *c && n + 3 < sizeof label; c++) {
            label[n++] = *c;
            if (*c == '_') label[n++] = '_';
        }
        label[n] = 0;
        put_entry(&list, "label", text_value, label);
        if (row == ROW_EMPTY) put_entry(&list, "enabled", off_value, NULL);
    }
    dbus_message_iter_close_container(to, &list);
}

static void put_row(DBusMessageIter *to, dbus_int32_t row, bool children) {
    DBusMessageIter one, list, v;
    dbus_message_iter_open_container(to, DBUS_TYPE_STRUCT, NULL, &one);
    dbus_message_iter_append_basic(&one, DBUS_TYPE_INT32, &row);
    put_row_props(&one, row);
    dbus_message_iter_open_container(&one, DBUS_TYPE_ARRAY, "v", &list);
    if (row == ROW_ROOT && children) {
        dbus_int32_t all[MAX_DEVICES + ROW_DEVICE];
        int n = rows(all);
        for (int i = 0; i < n; i++) {
            dbus_message_iter_open_container(&list, DBUS_TYPE_VARIANT, "(ia{sv}av)", &v);
            put_row(&v, all[i], false);
            dbus_message_iter_close_container(&list, &v);
        }
    }
    dbus_message_iter_close_container(&one, &list);
    dbus_message_iter_close_container(to, &one);
}

static void choose(dbus_int32_t row) {
    if (row == ROW_OPEN) g_tray.actions |= ACT_OPEN;
    else if (row == ROW_RESCAN) g_tray.actions |= ACT_RESCAN;
    else if (row == ROW_SETTINGS) g_tray.actions |= ACT_SETTINGS;
    else if (row == ROW_QUIT) g_tray.actions |= ACT_QUIT;
    // The number of a device takes the byte at bit 8, plus 1.
    else if (row >= ROW_DEVICE && row < ROW_DEVICE + 255) g_tray.actions = (g_tray.actions & ~0xff00ull) | (uint64_t)(row - ROW_DEVICE + 1) * ACT_DEVICE;
}

// One event: its row and what happened there.
static void menu_event(DBusMessageIter *at) {
    if (dbus_message_iter_get_arg_type(at) != DBUS_TYPE_INT32) return;
    dbus_int32_t row;
    dbus_message_iter_get_basic(at, &row);
    if (!dbus_message_iter_next(at) || dbus_message_iter_get_arg_type(at) != DBUS_TYPE_STRING) return;
    const char *what;
    dbus_message_iter_get_basic(at, &what);
    if (is(what, "clicked")) choose(row);
}

static void put_no_rows(DBusMessageIter *to) {
    DBusMessageIter list;
    dbus_message_iter_open_container(to, DBUS_TYPE_ARRAY, "i", &list);
    dbus_message_iter_close_container(to, &list);
}

// Fills the answer to a call of the menu; false for one it does not know.
static bool menu_call(DBusMessage *m, const char *name, DBusMessageIter *out) {
    DBusMessageIter in, list, one;
    bool any = dbus_message_iter_init(m, &in);
    if (is(name, "GetLayout")) {
        dbus_int32_t parent = 0, depth = -1;
        if (any && dbus_message_iter_get_arg_type(&in) == DBUS_TYPE_INT32) {
            dbus_message_iter_get_basic(&in, &parent);
            if (dbus_message_iter_next(&in) && dbus_message_iter_get_arg_type(&in) == DBUS_TYPE_INT32) dbus_message_iter_get_basic(&in, &depth);
        }
        dbus_message_iter_append_basic(out, DBUS_TYPE_UINT32, &g_tray.revision);
        put_row(out, parent, depth != 0);
    } else if (is(name, "GetGroupProperties")) {
        dbus_int32_t want[MAX_DEVICES + ROW_DEVICE];
        int n = 0;
        if (any && dbus_message_iter_get_arg_type(&in) == DBUS_TYPE_ARRAY) {
            dbus_message_iter_recurse(&in, &list);
            for (; dbus_message_iter_get_arg_type(&list) == DBUS_TYPE_INT32 && n < MAX_DEVICES + ROW_DEVICE; dbus_message_iter_next(&list)) dbus_message_iter_get_basic(&list, &want[n++]);
        }
        if (n == 0) n = rows(want);
        dbus_message_iter_open_container(out, DBUS_TYPE_ARRAY, "(ia{sv})", &list);
        for (int i = 0; i < n; i++) {
            dbus_message_iter_open_container(&list, DBUS_TYPE_STRUCT, NULL, &one);
            dbus_message_iter_append_basic(&one, DBUS_TYPE_INT32, &want[i]);
            put_row_props(&one, want[i]);
            dbus_message_iter_close_container(&list, &one);
        }
        dbus_message_iter_close_container(out, &list);
    } else if (is(name, "GetProperty")) {
        dbus_int32_t row = 0;
        const char *key = "";
        dbus_message_get_args(m, NULL, DBUS_TYPE_INT32, &row, DBUS_TYPE_STRING, &key, DBUS_TYPE_INVALID);
        bool line = row == ROW_LINE_1 || row == ROW_LINE_2;
        if (is(key, "enabled")) put_bool(out, row != ROW_EMPTY);
        else if (is(key, "visible")) put_bool(out, true);
        else put_text(out, is(key, "label") ? row_label(row) : is(key, "type") ? line ? "separator" : "standard" : "");
    } else if (is(name, "Event")) {
        if (any) menu_event(&in);
    } else if (is(name, "EventGroup")) {
        if (any && dbus_message_iter_get_arg_type(&in) == DBUS_TYPE_ARRAY) {
            dbus_message_iter_recurse(&in, &list);
            for (; dbus_message_iter_get_arg_type(&list) == DBUS_TYPE_STRUCT; dbus_message_iter_next(&list)) {
                dbus_message_iter_recurse(&list, &one);
                menu_event(&one);
            }
        }
        put_no_rows(out);
    } else if (is(name, "AboutToShow")) {
        dbus_bool_t stale = FALSE;
        dbus_message_iter_append_basic(out, DBUS_TYPE_BOOLEAN, &stale);
    } else if (is(name, "AboutToShowGroup")) {
        put_no_rows(out);
        put_no_rows(out);
    } else return false;
    return true;
}

// ---- The bus

static const char ITEM_XML[] = "<!DOCTYPE node PUBLIC \"-//freedesktop//DTD D-BUS Object Introspection 1.0//EN\" \"http://www.freedesktop.org/standards/dbus/1.0/introspect.dtd\">"
    "<node><interface name=\"" ITEM "\">"
    "<property name=\"Category\" type=\"s\" access=\"read\"/><property name=\"Id\" type=\"s\" access=\"read\"/><property name=\"Title\" type=\"s\" access=\"read\"/>"
    "<property name=\"Status\" type=\"s\" access=\"read\"/><property name=\"WindowId\" type=\"i\" access=\"read\"/><property name=\"IconName\" type=\"s\" access=\"read\"/>"
    "<property name=\"IconPixmap\" type=\"a(iiay)\" access=\"read\"/><property name=\"OverlayIconName\" type=\"s\" access=\"read\"/><property name=\"OverlayIconPixmap\" type=\"a(iiay)\" access=\"read\"/>"
    "<property name=\"AttentionIconName\" type=\"s\" access=\"read\"/><property name=\"AttentionIconPixmap\" type=\"a(iiay)\" access=\"read\"/><property name=\"AttentionMovieName\" type=\"s\" access=\"read\"/>"
    "<property name=\"IconThemePath\" type=\"s\" access=\"read\"/><property name=\"ToolTip\" type=\"(sa(iiay)ss)\" access=\"read\"/><property name=\"ItemIsMenu\" type=\"b\" access=\"read\"/>"
    "<property name=\"Menu\" type=\"o\" access=\"read\"/>"
    "<method name=\"Activate\"><arg type=\"i\" direction=\"in\"/><arg type=\"i\" direction=\"in\"/></method>"
    "<method name=\"SecondaryActivate\"><arg type=\"i\" direction=\"in\"/><arg type=\"i\" direction=\"in\"/></method>"
    "<method name=\"ContextMenu\"><arg type=\"i\" direction=\"in\"/><arg type=\"i\" direction=\"in\"/></method>"
    "<method name=\"Scroll\"><arg type=\"i\" direction=\"in\"/><arg type=\"s\" direction=\"in\"/></method>"
    "<signal name=\"NewToolTip\"/><signal name=\"NewIcon\"/><signal name=\"NewTitle\"/><signal name=\"NewStatus\"><arg type=\"s\"/></signal>"
    "</interface></node>";

static const char MENU_XML[] = "<!DOCTYPE node PUBLIC \"-//freedesktop//DTD D-BUS Object Introspection 1.0//EN\" \"http://www.freedesktop.org/standards/dbus/1.0/introspect.dtd\">"
    "<node><interface name=\"" MENU "\">"
    "<property name=\"Version\" type=\"u\" access=\"read\"/><property name=\"TextDirection\" type=\"s\" access=\"read\"/><property name=\"Status\" type=\"s\" access=\"read\"/><property name=\"IconThemePath\" type=\"as\" access=\"read\"/>"
    "<method name=\"GetLayout\"><arg type=\"i\" direction=\"in\"/><arg type=\"i\" direction=\"in\"/><arg type=\"as\" direction=\"in\"/><arg type=\"u\" direction=\"out\"/><arg type=\"(ia{sv}av)\" direction=\"out\"/></method>"
    "<method name=\"GetGroupProperties\"><arg type=\"ai\" direction=\"in\"/><arg type=\"as\" direction=\"in\"/><arg type=\"a(ia{sv})\" direction=\"out\"/></method>"
    "<method name=\"GetProperty\"><arg type=\"i\" direction=\"in\"/><arg type=\"s\" direction=\"in\"/><arg type=\"v\" direction=\"out\"/></method>"
    "<method name=\"Event\"><arg type=\"i\" direction=\"in\"/><arg type=\"s\" direction=\"in\"/><arg type=\"v\" direction=\"in\"/><arg type=\"u\" direction=\"in\"/></method>"
    "<method name=\"EventGroup\"><arg type=\"a(isvu)\" direction=\"in\"/><arg type=\"ai\" direction=\"out\"/></method>"
    "<method name=\"AboutToShow\"><arg type=\"i\" direction=\"in\"/><arg type=\"b\" direction=\"out\"/></method>"
    "<method name=\"AboutToShowGroup\"><arg type=\"ai\" direction=\"in\"/><arg type=\"ai\" direction=\"out\"/><arg type=\"ai\" direction=\"out\"/></method>"
    "<signal name=\"LayoutUpdated\"><arg type=\"u\"/><arg type=\"i\"/></signal><signal name=\"ItemsPropertiesUpdated\"><arg type=\"a(ia{sv})\"/><arg type=\"a(ias)\"/></signal>"
    "</interface></node>";

static void answer(DBusMessage *m) {
    const char *face = dbus_message_get_interface(m), *name = dbus_message_get_member(m), *path = dbus_message_get_path(m);
    bool menu = path && is(path, MENU_PATH), known = menu || (path && is(path, ITEM_PATH));
    if (!face) face = "";
    DBusMessage *reply = dbus_message_new_method_return(m);
    if (!reply) return;
    DBusMessageIter out;
    dbus_message_iter_init_append(reply, &out);
    if (!known) known = false;
    else if (is(face, "org.freedesktop.DBus.Introspectable")) {
        const char *xml = menu ? MENU_XML : ITEM_XML;
        dbus_message_iter_append_basic(&out, DBUS_TYPE_STRING, &xml);
    } else if (is(face, PROPS)) {
        const char *of = "", *key = "";
        if (is(name, "GetAll")) put_all(&out, menu);
        else if (is(name, "Get") && dbus_message_get_args(m, NULL, DBUS_TYPE_STRING, &of, DBUS_TYPE_STRING, &key, DBUS_TYPE_INVALID) && has_property(menu, key)) put_property(&out, menu, key);
        else known = false;
    } else if (menu) known = menu_call(m, name, &out);
    else if (is(name, "Activate") || is(name, "SecondaryActivate")) g_tray.actions |= ACT_OPEN;
    else known = is(name, "ContextMenu") || is(name, "Scroll") || is(name, "ProvideXdgActivationToken");
    if (!known) {
        dbus_message_unref(reply);
        reply = dbus_message_new_error(m, DBUS_ERROR_UNKNOWN_METHOD, "GearApp has no such thing");
    }
    if (reply && !dbus_message_get_no_reply(m)) dbus_connection_send(g_tray.bus, reply, NULL);
    if (reply) dbus_message_unref(reply);
}

static void ask_for_place(void) {
    DBusMessage *m = dbus_message_new_method_call(WATCHER, "/StatusNotifierWatcher", WATCHER, "RegisterStatusNotifierItem");
    if (!m) return;
    const char *name = g_tray.name;
    dbus_message_append_args(m, DBUS_TYPE_STRING, &name, DBUS_TYPE_INVALID);
    dbus_message_set_auto_start(m, FALSE);
    dbus_connection_send(g_tray.bus, m, &g_tray.asked);
    dbus_message_unref(m);
}

static bool connect_bus(void) {
    if (g_tray.bus) return true;
    if (g_tray.refused) return false;
    // A connection of its own: the shared one also belongs to the screen reader support of the interface.
    g_tray.bus = dbus_bus_get_private(DBUS_BUS_SESSION, NULL);
    if (!g_tray.bus) { g_tray.refused = true; return false; }
    dbus_connection_set_exit_on_disconnect(g_tray.bus, FALSE);
    snprintf(g_tray.name, sizeof g_tray.name, ITEM "-%d-1", (int)getpid());
    dbus_bus_request_name(g_tray.bus, g_tray.name, DBUS_NAME_FLAG_DO_NOT_QUEUE, NULL);
    // The bar may start after the app, or anew.
    dbus_bus_add_match(g_tray.bus, "type='signal',sender='org.freedesktop.DBus',interface='org.freedesktop.DBus',member='NameOwnerChanged',arg0='" WATCHER "'", NULL);
    ask_for_place();
    return true;
}

static void drop_bus(void) {
    if (!g_tray.bus) return;
    dbus_connection_close(g_tray.bus);
    dbus_connection_unref(g_tray.bus);
    g_tray.bus = NULL;
    g_tray.registered = false;
    g_tray.asked = 0;
}

static void read_bus(void) {
    if (!g_tray.bus) return;
    dbus_connection_read_write(g_tray.bus, 0);
    DBusMessage *m;
    while ((m = dbus_connection_pop_message(g_tray.bus))) {
        int type = dbus_message_get_type(m);
        if (type == DBUS_MESSAGE_TYPE_METHOD_CALL) answer(m);
        else if ((type == DBUS_MESSAGE_TYPE_METHOD_RETURN || type == DBUS_MESSAGE_TYPE_ERROR) && g_tray.asked && dbus_message_get_reply_serial(m) == g_tray.asked) {
            g_tray.registered = type == DBUS_MESSAGE_TYPE_METHOD_RETURN;
            g_tray.asked = 0;
        } else if (dbus_message_is_signal(m, "org.freedesktop.DBus", "NameOwnerChanged")) {
            const char *name = "", *old = "", *now = "";
            if (dbus_message_get_args(m, NULL, DBUS_TYPE_STRING, &name, DBUS_TYPE_STRING, &old, DBUS_TYPE_STRING, &now, DBUS_TYPE_INVALID) && is(name, WATCHER)) {
                g_tray.registered = false;
                g_tray.asked = 0;
                if (*now) ask_for_place();
            }
        }
        dbus_message_unref(m);
    }
    if (!dbus_connection_get_is_connected(g_tray.bus)) { drop_bus(); g_tray.refused = true; }
    // Without waiting for a slow reader.
    else dbus_connection_read_write(g_tray.bus, 0);
}

static void tell(const char *path, const char *face, const char *name, bool layout) {
    DBusMessage *m = dbus_message_new_signal(path, face, name);
    if (!m) return;
    dbus_int32_t root = ROW_ROOT;
    if (layout) dbus_message_append_args(m, DBUS_TYPE_UINT32, &g_tray.revision, DBUS_TYPE_INT32, &root, DBUS_TYPE_INVALID);
    dbus_connection_send(g_tray.bus, m, NULL);
    dbus_message_unref(m);
}

// ---- What the app calls

// Copies at most what fits, without cutting a letter in two: the bus ends the connection over broken UTF-8.
static void copy_text(char *to, size_t cap, const uint8_t *from, uint64_t len) {
    size_t n = len < cap - 1 ? (size_t)len : cap - 1;
    if (n < len) while (n > 0 && (from[n] & 0xc0) == 0x80) n--;
    memcpy(to, from, n);
    to[n] = 0;
    if (!dbus_validate_utf8(to, NULL)) for (size_t i = 0; i < n; i++) if ((unsigned char)to[i] > 126) to[i] = '?';
}

static void field(const uint8_t *text, uint64_t *from, uint64_t to, char *out, size_t cap) {
    uint64_t end = *from;
    while (end < to && text[end] != '\t') end++;
    copy_text(out, cap, text + *from, end - *from);
    *from = end < to ? end + 1 : to;
}

static int whole(const char *s) {
    int v = 0;
    while (*s >= '0' && *s <= '9' && v < 100000) v = v * 10 + (*s++ - '0');
    return v;
}

// `text` as native/windows/tray.c takes it. Returns 1 when a tray shows the icon.
int32_t gearapp_tray_update(const uint8_t *text, uint64_t len) {
    if (!connect_bus()) return 0;
    bool tip = false, menu = false;
    uint64_t from = 0;
    int devices = 0;
    for (int i = 0; from < len || i < LABELS; i++) {
        uint64_t to = from;
        while (to < len && text[to] != '\n') to++;
        if (i < LABELS) {
            char part[MAX_LABEL];
            copy_text(part, sizeof part, text + from, to - from);
            if (i == LABEL_TIP) for (char *c = part; *c; c++) if (*c == '\r') *c = '\n';
            if (!is(part, g_tray.labels[i])) {
                memcpy(g_tray.labels[i], part, sizeof part);
                if (i == LABEL_TIP) tip = true;
                else if (i >= LABEL_OPEN && i <= LABEL_EMPTY) menu = true;
            }
        } else if (devices < MAX_DEVICES) {
            char kind[8], flags[16], battery[16], name[MAX_LABEL], detail[MAX_LABEL], number[16], label[2 * MAX_LABEL];
            field(text, &from, to, kind, sizeof kind);
            field(text, &from, to, flags, sizeof flags);
            field(text, &from, to, battery, sizeof battery);
            field(text, &from, to, name, sizeof name);
            field(text, &from, to, detail, sizeof detail);
            field(text, &from, to, number, sizeof number);
            if (*battery) snprintf(label, sizeof label, "%.200s · %d%%", name, whole(battery) > 100 ? 100 : whole(battery));
            else snprintf(label, sizeof label, "%.200s", name);
            if (!dbus_validate_utf8(label, NULL)) snprintf(label, sizeof label, "GearApp");
            Device *d = &g_tray.devices[devices++];
            if (devices > g_tray.device_count || d->number != whole(number) || !is(d->label, label)) {
                d->number = whole(number);
                memcpy(d->label, label, sizeof label);
                menu = true;
            }
        }
        from = to < len ? to + 1 : len;
    }
    if (devices != g_tray.device_count) menu = true;
    g_tray.device_count = devices;
    if (tip) tell(ITEM_PATH, ITEM, "NewToolTip", false);
    if (menu) { g_tray.revision++; tell(MENU_PATH, MENU, "LayoutUpdated", true); }
    read_bus();
    return g_tray.registered ? 1 : 0;
}

// The entries chosen since the last call.
uint64_t gearapp_tray_take(void) {
    read_bus();
    uint64_t chosen = g_tray.actions;
    g_tray.actions = 0;
    return chosen;
}

void gearapp_tray_remove(void) {
    if (g_tray.bus) dbus_connection_flush(g_tray.bus);
    drop_bus();
}

void gearapp_tray_rest(void) { malloc_trim(0); }

// One heap for all threads. Otherwise the many of the graphics driver get one each, and every window that was closed for the
// background left some megabytes behind in them.
__attribute__((constructor)) static void one_heap(void) { mallopt(M_ARENA_MAX, 1); }
