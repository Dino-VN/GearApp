// One title bar on Wayland, the one of GearApp: the desktop is asked not to draw its own, and moving, resizing, minimising and
// maximising are done here. Blood's ui always asks for a title bar and has no API for the rest.
//
// The program is searched before the libraries, so the wl_proxy_ functions below are the ones Blood's ui calls (and Mesa,
// and wgpu). It keeps the window and the mouse of Blood's ui and listens before it does; everything else passes unchanged. All of
// this runs on the thread of the window. After an update of Blood, look at pkg/ui/linux/wayland_linux.c again.
#define _GNU_SOURCE
#include <dlfcn.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <wayland-client.h>

typedef void (*Callback)(void);

// Numbers of the protocols, whose headers are not installed everywhere.
enum { TOP_MOVE = 5, TOP_RESIZE = 6, TOP_SET_MAXIMIZED = 9, TOP_UNSET_MAXIMIZED = 10, TOP_SET_MINIMIZED = 13 };
enum { STATE_MAXIMIZED = 1, STATE_FULLSCREEN = 2 };
enum { DECO_SET_MODE = 1, DECO_CLIENT = 1, DECO_SERVER = 2 };
enum { EDGE_TOP = 1, EDGE_BOTTOM = 2, EDGE_LEFT = 4, EDGE_RIGHT = 8 };
enum { SHAPES_GET_POINTER = 1, SHAPE_DESTROY = 0, SHAPE_SET = 1 };
enum { BUTTON_LEFT = 0x110 };
// In points: how wide the edge to resize at is, how far along it a corner reaches, and how far the mouse goes before a press
// is a move and not a click.
enum { EDGE = 5, CORNER = 16, SLOP = 4 };

typedef struct {
    void (*configure)(void *, struct wl_proxy *, int32_t, int32_t, struct wl_array *);
    void (*close)(void *, struct wl_proxy *);
    void (*bounds)(void *, struct wl_proxy *, int32_t, int32_t);
    void (*capabilities)(void *, struct wl_proxy *, struct wl_array *);
} TopListener;
typedef struct { void (*configure)(void *, struct wl_proxy *, uint32_t); } DecoListener;

// Of pkg/ui, linked into the same program.
extern const struct wl_interface wp_cursor_shape_manager_v1_interface;
extern const struct wl_interface wp_cursor_shape_device_v1_interface;

static struct {
    struct wl_display *last, *display; // the last one opened, and that of the window
    struct wl_proxy *top, *seat, *shapes, *shape, *registry;
    const TopListener *top_next;
    const DecoListener *deco_next;
    const struct wl_pointer_listener *mouse_next;
    void *top_data, *deco_data, *mouse_data;
    bool framed, maximized, fullscreen;
    int32_t w, h;
    struct wl_surface *under; // the surface the mouse is on
    wl_fixed_t x, y, press_x, press_y;
    uint32_t enter_serial, press_serial, edge;
    bool down, move;
} g;

static void request(struct wl_proxy *p, uint32_t op) { wl_proxy_marshal_flags(p, op, NULL, wl_proxy_get_version(p), 0); }

// The window.

static void top_configure(void *d, struct wl_proxy *p, int32_t w, int32_t h, struct wl_array *states) {
    (void)d;
    g.maximized = g.fullscreen = false;
    const uint32_t *one;
    wl_array_for_each(one, states) {
        if (*one == STATE_MAXIMIZED) g.maximized = true;
        if (*one == STATE_FULLSCREEN) g.fullscreen = true;
    }
    if (w > 0 && h > 0) { g.w = w; g.h = h; }
    g.top_next->configure(g.top_data, p, w, h, states);
}
static void top_close(void *d, struct wl_proxy *p) { (void)d; g.top_next->close(g.top_data, p); }
static void top_bounds(void *d, struct wl_proxy *p, int32_t w, int32_t h) {
    (void)d;
    if (g.top_next->bounds) g.top_next->bounds(g.top_data, p, w, h);
}
static void top_capabilities(void *d, struct wl_proxy *p, struct wl_array *all) {
    (void)d;
    if (g.top_next->capabilities) g.top_next->capabilities(g.top_data, p, all);
}
static const TopListener top_l = { top_configure, top_close, top_bounds, top_capabilities };

// The decoration for which Blood's wish is still to be taken back, see wl_proxy_get_version. Other threads draw and ask as well.
static _Thread_local struct wl_proxy *ask;

// Some desktops insist on their title bar. Then the window buttons are left to it.
static void deco_configure(void *d, struct wl_proxy *p, uint32_t mode) {
    (void)d;
    g.framed = mode == DECO_SERVER;
    g.deco_next->configure(g.deco_data, p, mode);
}
static const DecoListener deco_l = { deco_configure };

// The mouse. To Blood's ui the edges are outside of the window.

static void show_shape(uint32_t edge) {
    static const uint8_t shapes[] = {
        [EDGE_TOP] = 19, [EDGE_BOTTOM] = 22, [EDGE_LEFT] = 25, [EDGE_RIGHT] = 18, [EDGE_TOP | EDGE_LEFT] = 21,
        [EDGE_TOP | EDGE_RIGHT] = 20, [EDGE_BOTTOM | EDGE_LEFT] = 24, [EDGE_BOTTOM | EDGE_RIGHT] = 23,
    };
    if (g.shape) wl_proxy_marshal_flags(g.shape, SHAPE_SET, NULL, 1, 0, g.enter_serial, (uint32_t)shapes[edge]);
}

static uint32_t edge_at(wl_fixed_t fx, wl_fixed_t fy) {
    if (g.framed || g.maximized || g.fullscreen || g.w <= 0 || g.h <= 0) return 0;
    int32_t x = wl_fixed_to_int(fx), y = wl_fixed_to_int(fy);
    bool side = x < EDGE || x >= g.w - EDGE, level = y < EDGE || y >= g.h - EDGE;
    if (!side && !level) return 0;
    uint32_t edge = 0;
    if (x < (level ? CORNER : EDGE)) edge |= EDGE_LEFT;
    else if (x >= g.w - (level ? CORNER : EDGE)) edge |= EDGE_RIGHT;
    if (y < (side ? CORNER : EDGE)) edge |= EDGE_TOP;
    else if (y >= g.h - (side ? CORNER : EDGE)) edge |= EDGE_BOTTOM;
    return edge;
}

static void mouse_enter(void *d, struct wl_pointer *p, uint32_t serial, struct wl_surface *surface, wl_fixed_t x, wl_fixed_t y) {
    (void)d;
    g.under = surface; g.enter_serial = serial; g.x = x; g.y = y;
    g.down = g.move = false;
    g.edge = edge_at(x, y);
    if (g.edge) show_shape(g.edge);
    else g.mouse_next->enter(g.mouse_data, p, serial, surface, x, y);
}
static void mouse_leave(void *d, struct wl_pointer *p, uint32_t serial, struct wl_surface *surface) {
    (void)d;
    bool told = g.edge == 0;
    g.under = NULL; g.edge = 0;
    g.down = g.move = false;
    if (told) g.mouse_next->leave(g.mouse_data, p, serial, surface);
}
static void mouse_motion(void *d, struct wl_pointer *p, uint32_t time, wl_fixed_t x, wl_fixed_t y) {
    (void)d;
    g.x = x; g.y = y;
    if (g.down && g.move) {
        double dx = wl_fixed_to_double(x - g.press_x), dy = wl_fixed_to_double(y - g.press_y);
        if (dx * dx + dy * dy < SLOP * SLOP) return;
        // The desktop keeps the release for itself.
        g.down = g.move = false;
        g.mouse_next->button(g.mouse_data, p, g.press_serial, time, BUTTON_LEFT, WL_POINTER_BUTTON_STATE_RELEASED);
        wl_proxy_marshal_flags(g.top, TOP_MOVE, NULL, wl_proxy_get_version(g.top), 0, g.seat, g.press_serial);
        return;
    }
    // What is dragged inside, a slider, keeps the mouse.
    uint32_t edge = g.down && !g.edge ? 0 : edge_at(x, y);
    if (edge != g.edge) {
        uint32_t before = g.edge;
        g.edge = edge;
        if (edge) show_shape(edge);
        if (!before) g.mouse_next->leave(g.mouse_data, p, g.enter_serial, g.under);
        // Sets the mouse pointer of what is there as well.
        if (!edge) g.mouse_next->enter(g.mouse_data, p, g.enter_serial, g.under, x, y);
    }
    if (!edge) g.mouse_next->motion(g.mouse_data, p, time, x, y);
}
static void mouse_button(void *d, struct wl_pointer *p, uint32_t serial, uint32_t time, uint32_t button, uint32_t state) {
    (void)d;
    bool pressed = state == WL_POINTER_BUTTON_STATE_PRESSED;
    if (g.edge) {
        if (pressed && button == BUTTON_LEFT && g.top && g.seat)
            wl_proxy_marshal_flags(g.top, TOP_RESIZE, NULL, wl_proxy_get_version(g.top), 0, g.seat, serial, g.edge);
        return;
    }
    if (button == BUTTON_LEFT) {
        g.down = pressed; g.move = false;
        if (pressed) { g.press_serial = serial; g.press_x = g.x; g.press_y = g.y; }
    }
    g.mouse_next->button(g.mouse_data, p, serial, time, button, state);
}
static void mouse_axis(void *d, struct wl_pointer *p, uint32_t t, uint32_t axis, wl_fixed_t v) { (void)d; g.mouse_next->axis(g.mouse_data, p, t, axis, v); }
static void mouse_frame(void *d, struct wl_pointer *p) { (void)d; if (g.mouse_next->frame) g.mouse_next->frame(g.mouse_data, p); }
static void mouse_source(void *d, struct wl_pointer *p, uint32_t s) { (void)d; if (g.mouse_next->axis_source) g.mouse_next->axis_source(g.mouse_data, p, s); }
static void mouse_stop(void *d, struct wl_pointer *p, uint32_t t, uint32_t axis) { (void)d; if (g.mouse_next->axis_stop) g.mouse_next->axis_stop(g.mouse_data, p, t, axis); }
static void mouse_discrete(void *d, struct wl_pointer *p, uint32_t axis, int32_t n) { (void)d; if (g.mouse_next->axis_discrete) g.mouse_next->axis_discrete(g.mouse_data, p, axis, n); }
// All that version 5 sends, the newest Blood's ui asks for.
static const struct wl_pointer_listener mouse_l = {
    .enter = mouse_enter, .leave = mouse_leave, .motion = mouse_motion, .button = mouse_button, .axis = mouse_axis,
    .frame = mouse_frame, .axis_source = mouse_source, .axis_stop = mouse_stop, .axis_discrete = mouse_discrete,
};

// The pointer shapes for the edges, asked for on their own: Blood's ui keeps its own to itself.

static struct wl_proxy *mouse;
static void follow_mouse(void) {
    if (g.shape) wl_proxy_marshal_flags(g.shape, SHAPE_DESTROY, NULL, 1, WL_MARSHAL_FLAG_DESTROY);
    g.shape = g.shapes && mouse ? wl_proxy_marshal_flags(g.shapes, SHAPES_GET_POINTER, &wp_cursor_shape_device_v1_interface, 1, 0, NULL, mouse) : NULL;
}
static void found(void *d, struct wl_registry *registry, uint32_t name, const char *interface, uint32_t version) {
    (void)d; (void)version;
    if (g.shapes || strcmp(interface, "wp_cursor_shape_manager_v1") != 0) return;
    g.shapes = wl_registry_bind(registry, name, &wp_cursor_shape_manager_v1_interface, 1);
    follow_mouse();
}
static void gone(void *d, struct wl_registry *registry, uint32_t name) { (void)d; (void)registry; (void)name; }
static const struct wl_registry_listener registry_l = { .global = found, .global_remove = gone };

// What the libraries call.

struct wl_display *wl_display_connect(const char *name) {
    static struct wl_display *(*next)(const char *);
    if (!next) next = (struct wl_display *(*)(const char *))dlsym(RTLD_NEXT, "wl_display_connect");
    struct wl_display *display = next ? next(name) : NULL;
    if (display) g.last = display;
    return display;
}

// A request asks for the version of its object first. So the one after Blood's wish for a title bar, at the latest the first
// commit of the window, is where that wish is taken back. After the answer of the desktop it would be too late: COSMIC has made
// its title bar by then, and shows it until the mouse comes near.
uint32_t wl_proxy_get_version(struct wl_proxy *p) {
    static uint32_t (*next)(struct wl_proxy *);
    if (!next) next = (uint32_t (*)(struct wl_proxy *))dlsym(RTLD_NEXT, "wl_proxy_get_version");
    if (!next) return 1;
    struct wl_proxy *deco = ask;
    if (deco && p != deco) {
        ask = NULL;
        wl_proxy_marshal_flags(deco, DECO_SET_MODE, NULL, next(deco), 0, (uint32_t)DECO_CLIENT);
    }
    return next(p);
}

// In the background the window is closed altogether. The next one has a connection of its own, and nothing of this one may be
// used there.
void wl_display_disconnect(struct wl_display *display) {
    static void (*next)(struct wl_display *);
    if (!next) next = (void (*)(struct wl_display *))dlsym(RTLD_NEXT, "wl_display_disconnect");
    if (display == g.display) {
        if (g.shape) wl_proxy_destroy(g.shape);
        if (g.shapes) wl_proxy_destroy(g.shapes);
        if (g.registry) wl_proxy_destroy(g.registry);
        memset(&g, 0, sizeof g);
        mouse = ask = NULL;
    } else if (display == g.last) {
        g.last = NULL;
    }
    if (next) next(display);
}

int wl_proxy_add_listener(struct wl_proxy *p, Callback *listener, void *data) {
    static int (*next)(struct wl_proxy *, Callback *, void *);
    if (!next) next = (int (*)(struct wl_proxy *, Callback *, void *))dlsym(RTLD_NEXT, "wl_proxy_add_listener");
    if (!next) return -1;
    const char *kind = wl_proxy_get_class(p);
    if (strcmp(kind, "wl_seat") == 0) {
        g.seat = p;
    } else if (strcmp(kind, "wl_pointer") == 0) {
        g.mouse_next = (const struct wl_pointer_listener *)listener; g.mouse_data = data;
        g.edge = 0; g.down = g.move = false;
        mouse = p;
        follow_mouse();
        return next(p, (Callback *)&mouse_l, NULL);
    } else if (strcmp(kind, "xdg_toplevel") == 0) {
        // A new one each time the window comes back.
        g.top = p; g.top_next = (const TopListener *)listener; g.top_data = data;
        g.framed = g.maximized = g.fullscreen = false;
        if (!g.display && g.last) {
            g.display = g.last;
            g.registry = (struct wl_proxy *)wl_display_get_registry(g.display);
            if (g.registry) next(g.registry, (Callback *)&registry_l, NULL);
        }
        return next(p, (Callback *)&top_l, NULL);
    } else if (strcmp(kind, "zxdg_toplevel_decoration_v1") == 0) {
        g.deco_next = (const DecoListener *)listener; g.deco_data = data;
        ask = p;
        return next(p, (Callback *)&deco_l, NULL);
    }
    return next(p, listener, data);
}

// What src/ui/shell/window.blood calls.

// 0 without a Wayland window, else 1, with 2 when the desktop draws a title bar all the same and 4 when maximised.
int32_t gearapp_window_state(void) { return g.top ? 1 | (g.framed ? 2 : 0) | (g.maximized ? 4 : 0) : 0; }

// 0 minimise, 1 maximise or restore, 3 move with the mouse as soon as it moves. Only while the window is shown.
void gearapp_window_op(uint64_t op) {
    if (!g.top) return;
    if (op == 0) request(g.top, TOP_SET_MINIMIZED);
    else if (op == 1) request(g.top, g.maximized ? TOP_UNSET_MAXIMIZED : TOP_SET_MAXIMIZED);
    else if (op == 3) g.move = g.down && g.seat;
}

// The look of the desktop, for the window buttons.

// Changes when one of the files or folders does, whose paths come one to a line. One that is not there counts as well.
uint64_t gearapp_window_stamp(const uint8_t *paths, uint64_t len) {
    uint64_t stamp = 1469598103934665603u;
    char path[4096];
    for (uint64_t from = 0; from < len;) {
        uint64_t to = from;
        while (to < len && paths[to] != '\n') to++;
        struct stat about;
        uint64_t when = 0;
        if (to - from < sizeof path) {
            memcpy(path, paths + from, to - from);
            path[to - from] = 0;
            if (stat(path, &about) == 0) when = (uint64_t)about.st_mtim.tv_sec * 1000000000u + (uint64_t)about.st_mtim.tv_nsec;
        }
        stamp = (stamp ^ when) * 1099511628211u;
        from = to + 1;
    }
    return stamp;
}

// Draws an SVG file into `side` x `side` bytes, how much each point is covered; its colours are not used, as desktops do with
// these icons. 1 when done. The library is that of the desktop and not needed to start: without it GearApp has its own icons.
int32_t gearapp_window_glyph(const uint8_t *name, uint64_t len, uint8_t *out, uint64_t room, uint64_t side) {
    typedef struct { double x, y, w, h; } Area;
    static void *rsvg, *cairo;
    static bool tried;
    char path[4096];
    if (len == 0 || len >= sizeof path || side == 0 || side > 256 || room < side * side) return 0;
    memcpy(path, name, len);
    path[len] = 0;
    if (!tried) {
        tried = true;
        rsvg = dlopen("librsvg-2.so.2", RTLD_NOW | RTLD_LOCAL);
        cairo = dlopen("libcairo.so.2", RTLD_NOW | RTLD_LOCAL);
    }
    if (!rsvg || !cairo) return 0;
    void *(*open_file)(const char *, void **) = (void *(*)(const char *, void **))dlsym(rsvg, "rsvg_handle_new_from_file");
    int (*render)(void *, void *, const Area *, void **) = (int (*)(void *, void *, const Area *, void **))dlsym(rsvg, "rsvg_handle_render_document");
    // From GObject, which librsvg brings along.
    void (*unref)(void *) = (void (*)(void *))dlsym(rsvg, "g_object_unref");
    void *(*surface_new)(int, int, int) = (void *(*)(int, int, int))dlsym(cairo, "cairo_image_surface_create");
    void *(*create)(void *) = (void *(*)(void *))dlsym(cairo, "cairo_create");
    void (*destroy)(void *) = (void (*)(void *))dlsym(cairo, "cairo_destroy");
    void (*flush)(void *) = (void (*)(void *))dlsym(cairo, "cairo_surface_flush");
    uint8_t *(*data)(void *) = (uint8_t *(*)(void *))dlsym(cairo, "cairo_image_surface_get_data");
    int (*stride)(void *) = (int (*)(void *))dlsym(cairo, "cairo_image_surface_get_stride");
    void (*surface_destroy)(void *) = (void (*)(void *))dlsym(cairo, "cairo_surface_destroy");
    if (!open_file || !render || !unref || !surface_new || !create || !destroy || !flush || !data || !stride || !surface_destroy) return 0;

    void *svg = open_file(path, NULL);
    if (!svg) return 0;
    void *surface = surface_new(0 /* ARGB32 */, (int)side, (int)side), *cr = create(surface);
    const Area area = { 0, 0, (double)side, (double)side };
    bool some = false;
    if (render(svg, cr, &area, NULL)) {
        flush(surface);
        const uint8_t *from = data(surface);
        for (uint64_t y = 0; from && y < side; y++) {
            const uint32_t *row = (const uint32_t *)(const void *)(from + y * (uint64_t)stride(surface));
            for (uint64_t x = 0; x < side; x++) {
                out[y * side + x] = (uint8_t)(row[x] >> 24);
                if (row[x] >> 24) some = true;
            }
        }
    }
    destroy(cr);
    surface_destroy(surface);
    unref(svg);
    return some ? 1 : 0;
}
