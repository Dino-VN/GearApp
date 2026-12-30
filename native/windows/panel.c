// The panel beside the taskbar, made like the quick settings of the Windows it runs on: a tile per device, and below them
// a bar that opens the app, looks for devices again and opens the settings.
//
// Windows 11: round corners, glass, names under the tiles, a gap to the taskbar. Windows 10: flat and square, names
// inside the tiles, directly on the taskbar. Both come out of the taskbar, on
// whichever side of the screen it is, and go back into it. Devices can be dragged
// into another order. The pin of a tile, or dragging it onto the taskbar, brings a device there or takes it away.
#include <windows.h>
#include <windowsx.h>
#include <dwmapi.h>
#include "paint.h"
#include "strip.h"

#define ACTIONS 3
#define COLUMNS 3

typedef struct { float x, y, w, h; } Box;
typedef enum { BELOW, ABOVE, BESIDE_LEFT, BESIDE_RIGHT } Side;  // Where the taskbar is, seen from the panel.

static struct {
    HWND      hwnd, bar;
    StripItem items[STRIP_MAX];
    StripText text;
    int       count, dpi, hover;
    Side      side;
    float     lit[STRIP_MAX + ACTIONS];
    RECT      from, bar_at;
    bool      light, calm, glass, moved, pressed, open;
    float     rise, began, turn;  // How far it is out, where this move began, and how much of the move is done.
    COLORREF  accent;
    Spring    level[STRIP_MAX], x[STRIP_MAX], y[STRIP_MAX];
    // Dragging: the device held or -1, and where the pointer went down on it.
    int       held;
    float     down_x, down_y;
    bool      dragging, over_pin, over_bar;
    ULONGLONG settle;
    HFONT     words, strong, big, signs, bolts;
} g_panel;

static int px(int n) { return MulDiv(n, g_panel.dpi, 96); }

static int columns(void) { return max(1, min(g_panel.count, COLUMNS)); }
static int rows(void) { return (g_panel.count + COLUMNS - 1) / COLUMNS; }
static int full_w(void) { return px(360); }
static int edge_x(void) { return px(flat_windows() ? 12 : 24); }
static int gap_x(void) { return px(flat_windows() ? 4 : 12); }
static int row_h(void) { return px(flat_windows() ? 84 : 98); }
static int foot_h(void) { return px(flat_windows() ? 44 : 49); }
static int tile_h(void) { return px(flat_windows() ? 80 : 48); }
static int full_h(void) { return px(flat_windows() ? 12 : 24) + rows() * row_h() + px(flat_windows() ? 8 : 4) + foot_h(); }

// Devices first, then the buttons.
static Box place(int i) {
    float pad = (float)edge_x(), gap = (float)gap_x();
    if (i < g_panel.count) {
        float w = ((float)full_w() - 2 * pad - gap * (float)(columns() - 1)) / (float)columns();
        return (Box){ pad + (w + gap) * (float)(i % COLUMNS), (float)(px(flat_windows() ? 12 : 24) + i / COLUMNS * row_h()), w, (float)tile_h() };
    }
    float side = (float)px(36), y = (float)(full_h() - foot_h()) + ((float)foot_h() - side) / 2, end = (float)(full_w() - px(12));
    if (i == g_panel.count) return (Box){ (float)px(12), y, (float)px(160), side };
    return (Box){ end - side * (float)(g_panel.count + ACTIONS - i) - (i == g_panel.count + 1 ? (float)px(4) : 0), y, side, side };
}

static int spot_at(float x, float y) {
    for (int i = 0; i < g_panel.count + ACTIONS; i++) {
        Box b = place(i);
        // The name below a tile belongs to it.
        if (i < g_panel.count) b.h = (float)(row_h() - px(4));
        if (x >= b.x && x < b.x + b.w && y >= b.y && y < b.y + b.h) return i;
    }
    return -1;
}

// The pin in the upper right corner of a tile.
static Box pin_of(int i) {
    Box b = place(i);
    float side = (float)px(20);
    // Windows 10 has the level up there.
    return (Box){ b.x + b.w - side, flat_windows() ? b.y + (float)px(46) : b.y, side, side };
}

static void look_at_pin(float x, float y) {
    int i = g_panel.hover;
    Box b = pin_of(max(i, 0));
    bool on = i >= 0 && i < g_panel.count && g_panel.items[i].battery >= 0 && x >= b.x && x < b.x + b.w && y >= b.y && y < b.y + b.h;
    if (on != g_panel.over_pin) g_panel.moved = true;
    g_panel.over_pin = on;
}

static void toggle_pin(int i) {
    if (i < 0 || i >= g_panel.count) return;
    g_panel.items[i].hidden = !g_panel.items[i].hidden;
    g_panel.settle = GetTickCount64() + 600;
    g_panel.moved = true;
    strip_tell((POINT){ 0, 0 }, WM_MOVE, g_panel.items[i].device | STRIP_PIN << 8);
}

static void hover(int i) {
    if (i == g_panel.hover) return;
    g_panel.hover = i;
    g_panel.pressed = false;
    g_panel.moved = true;
}

// Devices glide to their places.
static void aim(bool now) {
    for (int i = 0; i < g_panel.count; i++) {
        Box b = place(i);
        if (i == g_panel.held && g_panel.dragging) continue;
        g_panel.x[i].to = b.x;
        g_panel.y[i].to = b.y;
        if (now) { jump(&g_panel.x[i], b.x); jump(&g_panel.y[i], b.y); }
    }
}

static void swap_springs(Spring *a, Spring *b) { Spring s = *a; *a = *b; *b = s; }

// The held device follows the pointer; one step at a time the others make room.
static void drag_to(float x, float y) {
    if (!g_panel.dragging) {
        if (fabsf(x - g_panel.down_x) + fabsf(y - g_panel.down_y) < (float)GetSystemMetrics(SM_CXDRAG)) return;
        g_panel.dragging = true;
    }
    int over = spot_at(x, y);
    while (over >= 0 && over < g_panel.count && over != g_panel.held) {
        int i = g_panel.held, k = i + (over > i ? 1 : -1);
        StripItem d = g_panel.items[i];
        g_panel.items[i] = g_panel.items[k];
        g_panel.items[k] = d;
        swap_springs(&g_panel.x[i], &g_panel.x[k]);
        swap_springs(&g_panel.y[i], &g_panel.y[k]);
        swap_springs(&g_panel.level[i], &g_panel.level[k]);
        float lit = g_panel.lit[i];
        g_panel.lit[i] = g_panel.lit[k];
        g_panel.lit[k] = lit;
        g_panel.held = g_panel.hover = k;
    }
    // On the taskbar a device that is only here can be dropped.
    bool out = g_panel.side == BELOW ? y > (float)full_h() : g_panel.side == ABOVE ? y < 0 : g_panel.side == BESIDE_LEFT ? x < 0 : x > (float)full_w();
    bool over_bar = out && g_panel.items[g_panel.held].hidden && g_panel.items[g_panel.held].battery >= 0;
    if (over_bar != g_panel.over_bar) strip_invite(over_bar);
    g_panel.over_bar = over_bar;
    Box b = place(g_panel.held);
    // It stays inside the panel.
    jump(&g_panel.x[g_panel.held], fminf(fmaxf(x - b.w / 2, 0), (float)full_w() - b.w));
    jump(&g_panel.y[g_panel.held], fminf(fmaxf(y - b.h / 2, 0), (float)(full_h() - row_h())));
    aim(false);
    g_panel.moved = true;
}

static void let_go(bool keep) {
    bool dragged = g_panel.dragging, on_bar = g_panel.over_bar;
    int i = g_panel.held;
    if (on_bar) strip_invite(false);
    g_panel.over_bar = false;
    g_panel.dragging = false;
    g_panel.held = -1;
    g_panel.pressed = false;
    g_panel.moved = true;
    if (!dragged || i < 0) return;
    aim(false);
    if (!keep) return;
    if (on_bar) {
        toggle_pin(i);
        return;
    }
    if (g_panel.count < 2 || i >= g_panel.count) return;
    bool last = i + 1 >= g_panel.count;
    int device = g_panel.items[i].device, other = g_panel.items[last ? i - 1 : i + 1].device;
    g_panel.settle = GetTickCount64() + 600;
    strip_tell((POINT){ 0, 0 }, last ? STRIP_AFTER : WM_MOVE, device | other << 8);
}

static void go(bool open) {
    if (open == g_panel.open) return;
    g_panel.open = open;
    g_panel.began = g_panel.rise;
    g_panel.turn = 0;
    g_panel.moved = true;
}

static void leave(void) { go(false); }

static void choose(int i) {
    if (i < 0) return;
    POINT at;
    GetCursorPos(&at);
    // The app may come to the front: this panel is in front now and passes that on.
    if (i < g_panel.count) strip_tell(at, WM_LBUTTONUP, g_panel.items[i].device);
    else strip_tell(at, WM_COMMAND, i - g_panel.count);
    leave();
}

static void drop_fonts(void) {
    HFONT *all[] = { &g_panel.words, &g_panel.strong, &g_panel.big, &g_panel.signs, &g_panel.bolts };
    for (int i = 0; i < 5; i++) {
        if (*all[i]) DeleteObject(*all[i]);
        *all[i] = NULL;
    }
}

static void make_fonts(void) {
    if (g_panel.words) return;
    const wchar_t *words = word_face(), *signs = sign_face();
    g_panel.words = soft_font(px(11), FW_NORMAL, words);
    g_panel.strong = soft_font(px(12), FW_NORMAL, words);
    g_panel.big = soft_font(px(flat_windows() ? 13 : 14), FW_SEMIBOLD, strong_face());
    g_panel.signs = soft_font(px(flat_windows() ? 20 : 17), FW_NORMAL, signs);
    g_panel.bolts = soft_font(px(10), FW_NORMAL, signs);
}

// The colour Windows uses for what is on: a lighter or darker shade of the one the user chose.
static COLORREF accent_color(bool light) {
    BYTE shades[32];
    DWORD size = sizeof shades;
    int i = flat_windows() ? 3 : light ? 4 : 1;
    if (RegGetValueW(HKEY_CURRENT_USER, L"Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Accent", L"AccentPalette", RRF_RT_REG_BINARY, NULL, shades, &size) || size < 32) {
        return flat_windows() ? RGB(0x00, 0x78, 0xd4) : light ? RGB(0x00, 0x5f, 0xb8) : RGB(0x4c, 0xc2, 0xff);
    }
    return RGB(shades[i * 4], shades[i * 4 + 1], shades[i * 4 + 2]);
}

// Black or white, whichever reads better on `c`.
static COLORREF text_on(COLORREF c) {
    return GetRValue(c) * 3 + GetGValue(c) * 6 + GetBValue(c) > 1500 ? RGB(0, 0, 0) : RGB(255, 255, 255);
}

static void paint_tile(const Canvas *c, int i, COLORREF ink) {
    const StripItem *d = &g_panel.items[i];
    Box b = place(i);
    b.x = g_panel.x[i].at;
    b.y = g_panel.y[i].at;
    bool flat = flat_windows(), low = d->battery >= 0 && d->battery <= 20 && !d->charging, down = i == g_panel.hover && g_panel.pressed, held = g_panel.dragging && i == g_panel.held;
    float x = b.x, y = b.y, right = x + b.w, bottom = y + b.h, radius = flat ? 0 : (float)px(4), lit = g_panel.lit[i];
    COLORREF on = low ? (g_panel.light || flat ? RGB(0xc4, 0x2b, 0x1c) : RGB(0xff, 0x99, 0xa4)) : g_panel.accent, text = d->online ? text_on(on) : ink;
    // The one being dragged covers those below it.
    if (held) {
        float more = (float)px(6);
        fill_box(c, x - more, y - more, right + more, flat ? bottom + more : y + (float)row_h() - more, flat ? 0 : radius + more, g_panel.light ? RGB(0xf9, 0xf9, 0xf9) : RGB(0x38, 0x38, 0x38), 245);
    }
    if (d->online) {
        fill_box(c, x, y, right, bottom, radius, on, 255);
        fill_box(c, x, y, right, bottom, radius, text_on(on), down ? 40 : 20 * lit);
    } else if (flat) {
        fill_box(c, x, y, right, bottom, 0, ink, down ? 60 : 28 + 22 * lit);
    } else {
        light_box(c, x, y, right, bottom, radius, g_panel.light, down, 1);
        light_box(c, x, y, right, bottom, radius, g_panel.light, down, lit * 0.6f);
    }
    // The pin: always there for a device that is only in the panel, else under the pointer.
    bool only_here = d->hidden != (held && g_panel.over_bar);
    if (d->battery >= 0 && (only_here || lit > 0)) {
        Box pin = pin_of(i);
        float px0 = pin.x + x - place(i).x, py0 = pin.y + y - place(i).y;
        if (g_panel.over_pin && i == g_panel.hover) fill_box(c, px0, py0, px0 + pin.w, py0 + pin.h, radius, text, 45);
        write_text(c, g_panel.bolts, only_here ? L"\xe718" : L"\xe77a", (RECT){ (int)px0, (int)py0, (int)(px0 + pin.w), (int)(py0 + pin.h) }, text, only_here ? 255 : (int)(255 * lit), DT_CENTER);
    }
    wchar_t level[8] = L"";
    if (d->battery >= 0) wsprintfW(level, L"%d%%", min(max((int)lroundf(g_panel.level[i].at), 0), 100));
    const wchar_t *sign = d->keyboard ? SIGN_KEYBOARD : SIGN_MOUSE;
    int l = (int)lroundf(x), r = (int)lroundf(right), t = (int)lroundf(y), m = (int)lroundf(x + b.w / 2);
    // How full it is, along the lower edge.
    if (d->battery >= 0) {
        float in = (float)px(10), h = (float)px(3), foot = bottom - (float)px(flat ? 6 : 7), wide = b.w - 2 * in;
        fill_box(c, x + in, foot - h, x + in + wide, foot, h / 2, text, 60);
        fill_box(c, x + in, foot - h, x + in + fmaxf(wide * unit(g_panel.level[i].at / 100), h), foot, h / 2, text, 255);
    }
    if (flat) {
        write_text(c, g_panel.signs, sign, (RECT){ l + px(10), t + px(7), l + px(36), t + px(31) }, text, 255, DT_LEFT);
        write_text(c, g_panel.big, level, (RECT){ l + px(36), t + px(7), r - px(10), t + px(31) }, text, 255, DT_RIGHT);
        if (d->charging) write_text(c, g_panel.bolts, SIGN_BOLT, (RECT){ l + px(34), t + px(7), l + px(46), t + px(31) }, text, 255, DT_LEFT);
        write_text(c, g_panel.strong, d->name, (RECT){ l + px(10), t + px(34), r - px(6), t + px(51) }, text, 255, DT_LEFT | DT_END_ELLIPSIS);
        write_text(c, g_panel.words, d->detail, (RECT){ l + px(10), t + px(50), r - px(6), t + px(66) }, text, 190, DT_LEFT | DT_END_ELLIPSIS);
        return;
    }
    int foot = t + px(d->battery >= 0 ? 40 : 48);
    if (d->battery < 0) {
        write_text(c, g_panel.signs, sign, (RECT){ l, t, r, foot }, text, 255, DT_CENTER);
    } else {
        // The icon left of the middle, the level right of it, as a pair.
        int mid = m - px(8) - (d->charging ? px(5) : 0);
        write_text(c, g_panel.signs, sign, (RECT){ mid - px(26), t, mid - px(2), foot }, text, 255, DT_CENTER);
        if (d->charging) write_text(c, g_panel.bolts, SIGN_BOLT, (RECT){ mid + px(3), t, mid + px(14), foot }, text, 255, DT_LEFT);
        write_text(c, g_panel.big, level, (RECT){ mid + px(d->charging ? 14 : 4), t, r, foot }, text, 255, DT_LEFT);
    }
    int alpha = d->online ? 255 : 170;
    write_text(c, g_panel.strong, d->name, (RECT){ l - px(4), t + px(53), r + px(4), t + px(70) }, ink, alpha, DT_CENTER | DT_END_ELLIPSIS);
    write_text(c, g_panel.words, d->detail, (RECT){ l - px(4), t + px(69), r + px(4), t + px(85) }, ink, alpha * 7 / 10, DT_CENTER | DT_END_ELLIPSIS);
}

static void paint(Canvas *to, int w, int h) {
    Canvas c = *to;
    make_fonts();
    bool flat = flat_windows();
    COLORREF ink = g_panel.light ? RGB(0x1b, 0x1b, 0x1b) : RGB(255, 255, 255), under = flat ? (g_panel.light ? RGB(0xf2, 0xf2, 0xf2) : RGB(0x1f, 0x1f, 0x1f)) : g_panel.light ? RGB(0xf3, 0xf3, 0xf3) : RGB(0x2c, 0x2c, 0x2c);
    // A thin tint keeps the text readable on any wallpaper.
    uint32_t a = g_panel.glass ? (g_panel.light ? 90 : 60) : 255;
    uint32_t base = a << 24 | GetRValue(under) * a / 255 << 16 | GetGValue(under) * a / 255 << 8 | GetBValue(under) * a / 255;
    for (int i = 0; i < w * h; i++) c.out[i] = base;
    float top = (float)(full_h() - foot_h());
    if (flat) {
        fill_box(&c, 0, 0, (float)w, 1, 0, ink, 40);
        fill_box(&c, 0, 0, 1, (float)h, 0, ink, 40);
    } else {
        fill_box(&c, 0, top, (float)w, (float)full_h(), 0, RGB(0, 0, 0), g_panel.light ? 10 : 36);
        fill_box(&c, 0, top, (float)w, top + 1, 0, RGB(0, 0, 0), g_panel.light ? 16 : 40);
    }
    for (int i = 0; i < g_panel.count; i++) if (!g_panel.dragging || i != g_panel.held) paint_tile(&c, i, ink);
    const wchar_t *signs[ACTIONS] = { NULL, L"\xe72c", L"\xe713" };
    for (int k = 0; k < ACTIONS; k++) {
        int i = g_panel.count + k;
        Box b = place(i);
        RECT r = { (int)b.x, (int)b.y, (int)(b.x + b.w), (int)(b.y + b.h) };
        bool down = i == g_panel.hover && g_panel.pressed;
        if (flat) fill_box(&c, b.x, b.y, b.x + b.w, b.y + b.h, 0, ink, down ? 50 : 26 * g_panel.lit[i]);
        else light_box(&c, b.x, b.y, b.x + b.w, b.y + b.h, (float)px(4), g_panel.light, down, g_panel.lit[i]);
        if (signs[k]) {
            write_text(&c, g_panel.signs, signs[k], r, ink, down ? 180 : 255, DT_CENTER);
        } else {
            r.left += px(12);
            r.right -= px(8);
            write_text(&c, g_panel.strong, g_panel.text.open, r, ink, down ? 180 : 255, DT_LEFT | DT_END_ELLIPSIS);
        }
    }
    if (g_panel.dragging && g_panel.held >= 0) paint_tile(&c, g_panel.held, ink);
    GdiFlush();
}

static LRESULT CALLBACK panel_proc(HWND h, UINT msg, WPARAM wp, LPARAM lp) {
    RECT r;
    switch (msg) {
        case WM_NCCALCSIZE: return 0;
        case WM_NCHITTEST: return HTCLIENT;
        case WM_ERASEBKGND: return 1;
        case WM_WINDOWPOSCHANGING:
            // Below the taskbar, also when it is activated.
            if (IsWindow(g_panel.bar)) ((WINDOWPOS *)lp)->hwndInsertAfter = g_panel.bar;
            return 0;
        // Windows gives its glass only to active windows.
        case WM_NCACTIVATE: return DefWindowProcW(h, msg, TRUE, -1);
        case WM_PAINT: {
            PAINTSTRUCT p;
            HDC dc = BeginPaint(h, &p);
            GetClientRect(h, &r);
            Canvas c;
            if (r.right > 0 && r.bottom > 0) {
                if (canvas_open(&c, r.right, r.bottom)) {
                    paint(&c, r.right, r.bottom);
                    BitBlt(dc, 0, 0, r.right, r.bottom, c.front, 0, 0, SRCCOPY);
                }
                canvas_close(&c);
            }
            EndPaint(h, &p);
            return 0;
        }
        case WM_MOUSEMOVE: {
            TRACKMOUSEEVENT t = { .cbSize = sizeof t, .dwFlags = TME_LEAVE, .hwndTrack = h };
            TrackMouseEvent(&t);
            if (g_panel.held >= 0) drag_to((float)GET_X_LPARAM(lp), (float)GET_Y_LPARAM(lp));
            else hover(spot_at((float)GET_X_LPARAM(lp), (float)GET_Y_LPARAM(lp)));
            look_at_pin((float)GET_X_LPARAM(lp), (float)GET_Y_LPARAM(lp));
            return 0;
        }
        case WM_MOUSELEAVE:
            if (g_panel.held < 0) hover(-1);
            return 0;
        case WM_CAPTURECHANGED: let_go(false); return 0;
        case WM_LBUTTONDOWN:
            g_panel.pressed = g_panel.moved = true;
            g_panel.down_x = (float)GET_X_LPARAM(lp);
            g_panel.down_y = (float)GET_Y_LPARAM(lp);
            g_panel.held = spot_at(g_panel.down_x, g_panel.down_y);
            if (g_panel.held >= g_panel.count) g_panel.held = -1;
            if (g_panel.held >= 0) SetCapture(h);
            return 0;
        case WM_LBUTTONUP:
        {
            bool click = g_panel.pressed && !g_panel.dragging;
            let_go(true);
            if (GetCapture() == h) ReleaseCapture();
            if (click && g_panel.over_pin) toggle_pin(g_panel.hover);
            else if (click) choose(g_panel.hover);
            return 0;
        }
        case WM_KEYDOWN: {
            int all = g_panel.count + ACTIONS, back = GetKeyState(VK_SHIFT) < 0;
            if (wp == VK_ESCAPE) leave();
            else if (wp == VK_RETURN || wp == VK_SPACE) choose(g_panel.hover);
            else if (wp == VK_LEFT || wp == VK_UP || (wp == VK_TAB && back)) hover(g_panel.hover <= 0 ? all - 1 : g_panel.hover - 1);
            else if (wp == VK_RIGHT || wp == VK_DOWN || wp == VK_TAB) hover((g_panel.hover + 1) % all);
            return 0;
        }
        case WM_ACTIVATE:
            if (LOWORD(wp) == WA_INACTIVE) leave();
            return 0;
        case WM_NCDESTROY:
            g_panel.hwnd = NULL;
            break;
        default: break;
    }
    return DefWindowProcW(h, msg, wp, lp);
}

static void set_look(void) {
    BOOL dark = !g_panel.light;
    // Windows 10 knows neither and keeps the plain background.
    DWORD round = flat_windows() ? 1 : 2, glass = flat_windows() ? 1 : 3;
    MARGINS all = { -1, -1, -1, -1 };
    DwmExtendFrameIntoClientArea(g_panel.hwnd, &all);
    DwmSetWindowAttribute(g_panel.hwnd, 20, &dark, sizeof dark);
    DwmSetWindowAttribute(g_panel.hwnd, 33, &round, sizeof round);
    g_panel.glass = SUCCEEDED(DwmSetWindowAttribute(g_panel.hwnd, 38, &glass, sizeof glass)) && !flat_windows();
    g_panel.accent = accent_color(g_panel.light);
}

void panel_toggle(RECT from, RECT bar) {
    if (g_panel.hwnd) {
        if (g_panel.open) { leave(); return; }
    } else {
        HINSTANCE self = GetModuleHandleW(NULL);
        WNDCLASSW c = { .lpfnWndProc = panel_proc, .hInstance = self, .lpszClassName = L"GearAppPanel", .hCursor = LoadCursorW(NULL, (LPCWSTR)IDC_ARROW) };
        RegisterClassW(&c);
        // The frame styles are what Windows gives glass, shadow and round corners to; WM_NCCALCSIZE hides them.
        g_panel.hwnd = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW, c.lpszClassName, L"GearApp", WS_POPUP | WS_THICKFRAME, from.left, from.top, 1, 1, NULL, NULL, self, NULL);
        if (!g_panel.hwnd) return;
        set_look();
        g_panel.hover = g_panel.held = -1;
        g_panel.rise = 0;
        g_panel.open = false;
        aim(true);
        ZeroMemory(g_panel.lit, sizeof g_panel.lit);
        for (int i = 0; i < STRIP_MAX; i++) jump(&g_panel.level[i], 0);
    }
    g_panel.from = from;
    g_panel.bar = FindWindowW(L"Shell_TrayWnd", NULL);
    g_panel.bar_at = bar;
    MONITORINFO m = { .cbSize = sizeof m };
    GetMonitorInfoW(MonitorFromRect(&bar, MONITOR_DEFAULTTONEAREST), &m);
    bool tall = bar.bottom - bar.top > bar.right - bar.left;
    if (tall) g_panel.side = bar.left + bar.right < m.rcMonitor.left + m.rcMonitor.right ? BESIDE_LEFT : BESIDE_RIGHT;
    else g_panel.side = bar.top + bar.bottom < m.rcMonitor.top + m.rcMonitor.bottom ? ABOVE : BELOW;
    go(true);
    for (int i = 0; i < g_panel.count; i++) g_panel.level[i].to = (float)max(g_panel.items[i].battery, 0);
    g_panel.moved = true;
    panel_step(0);
    ShowWindow(g_panel.hwnd, SW_SHOW);
    SetForegroundWindow(g_panel.hwnd);
}

void panel_show(const StripItem *items, int count, const StripText *text, bool light, bool calm, int dpi) {
    if (dpi != g_panel.dpi) drop_fonts();
    bool other = count != g_panel.count;
    if (g_panel.hwnd && !other && (g_panel.dragging || GetTickCount64() < g_panel.settle)) return;
    if (other) {
        // A press or a drag was about the list of before.
        if (g_panel.hwnd) let_go(false);
        if (g_panel.hwnd && GetCapture() == g_panel.hwnd) ReleaseCapture();
        g_panel.pressed = g_panel.over_pin = false;
        g_panel.settle = 0;
        g_panel.hover = g_panel.held = -1;
        ZeroMemory(g_panel.lit, sizeof g_panel.lit);
    }
    bool look = light != g_panel.light, same = !look && dpi == g_panel.dpi && count == g_panel.count && memcmp(items, g_panel.items, (size_t)count * sizeof *items) == 0;
    g_panel.count = count;
    CopyMemory(g_panel.items, items, (size_t)count * sizeof *items);
    g_panel.text = *text;
    g_panel.light = light;
    g_panel.calm = calm;
    g_panel.dpi = dpi;
    if (!g_panel.hwnd || same) return;
    if (look) set_look();
    for (int i = 0; i < count; i++) g_panel.level[i].to = (float)max(items[i].battery, 0);
    aim(other);
    if (count == 0) leave();
    g_panel.moved = true;
}

bool panel_moving(void) { return g_panel.hwnd && g_panel.moved; }

bool panel_step(float dt) {
    if (!g_panel.hwnd) return false;
    // Out it comes fast and settles softly, back it falls ever faster: the curves of the flyouts of Windows.
    bool calm = g_panel.calm;
    g_panel.turn = calm ? 1 : fminf(g_panel.turn + dt / (g_panel.open ? 0.32f : 0.17f), 1);
    float rest = 1 - g_panel.turn, ease = g_panel.open ? 1 - rest * rest * rest * rest : g_panel.turn * g_panel.turn, end = g_panel.open ? 1.0f : 0.0f;
    g_panel.rise = g_panel.began + (end - g_panel.began) * ease;
    bool more = g_panel.turn < 1;
    for (int i = 0; i < g_panel.count + ACTIONS; i++) more |= fade(&g_panel.lit[i], i == g_panel.hover, dt, calm);
    // The levels fill a little softer than the panel opens.
    for (int i = 0; i < g_panel.count; i++) {
        more |= step(&g_panel.level[i], dt * 0.6f, 0.3f, SMOOTH, calm);
        more |= step(&g_panel.x[i], dt, 0.3f, BOUNCY, calm);
        more |= step(&g_panel.y[i], dt, 0.3f, BOUNCY, calm);
    }
    if (!g_panel.open && g_panel.turn >= 1) {
        panel_drop();
        return false;
    }
    RECT f = g_panel.from;
    MONITORINFO m = { .cbSize = sizeof m };
    GetMonitorInfoW(MonitorFromRect(&f, MONITOR_DEFAULTTONEAREST), &m);
    // It keeps its size and comes from behind the taskbar.
    int gap = flat_windows() ? 0 : px(12), w = full_w(), h = full_h();
    // At the end of the taskbar its button is on.
    bool left = f.left + f.right < m.rcMonitor.left + m.rcMonitor.right, high = f.top + f.bottom < m.rcMonitor.top + m.rcMonitor.bottom;
    int x = left ? (int)m.rcMonitor.left + gap : (int)m.rcMonitor.right - gap - w;
    int y = high ? (int)m.rcMonitor.top + gap : (int)m.rcMonitor.bottom - gap - h;
    RECT b = g_panel.bar_at;
    switch (g_panel.side) {
        case BELOW: y = (int)b.top - (int)lroundf((float)(h + gap) * g_panel.rise); break;
        case ABOVE: y = (int)b.bottom - h + (int)lroundf((float)(h + gap) * g_panel.rise); break;
        case BESIDE_LEFT: x = (int)b.right - w + (int)lroundf((float)(w + gap) * g_panel.rise); break;
        case BESIDE_RIGHT: x = (int)b.left - (int)lroundf((float)(w + gap) * g_panel.rise); break;
    }
    // The picture is ready before the window moves, so both reach the screen in the same frame.
    Canvas c;
    if (canvas_open(&c, w, h)) {
        paint(&c, w, h);
        SetWindowPos(g_panel.hwnd, g_panel.bar, x, y, w, h, SWP_NOACTIVATE | SWP_NOCOPYBITS | SWP_NOREDRAW);
        HDC dc = GetDC(g_panel.hwnd);
        BitBlt(dc, 0, 0, w, h, c.front, 0, 0, SRCCOPY);
        ReleaseDC(g_panel.hwnd, dc);
    }
    canvas_close(&c);
    g_panel.moved = more;
    return more;
}

void panel_drop(void) {
    if (g_panel.hwnd) DestroyWindow(g_panel.hwnd);
    g_panel.hwnd = NULL;
    g_panel.moved = false;
    drop_fonts();
}
