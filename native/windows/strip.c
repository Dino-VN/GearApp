// The battery strip on the taskbar: an icon and a level per device, left of the notification area, or on the left
// side of the taskbar: beside the weather when the app buttons are in the middle, else right after them. When Windows
// puts the weather next to the notification area, the strip goes in front of it.
//
// On a taskbar at the side of the screen the devices stand below each other. All lengths and places here are along the
// taskbar, so "left" means up there; along(), turned() and draw() are where that becomes x and y.
//
// Windows has no interface for this, so the strip is a window that the taskbar owns: it stays right above
// it and ends with it. Windows then ties the input of both threads together, so the strip has a thread of
// its own that never waits for the app.
//
// Everything moves on springs: the strip follows the tray icons, devices slide in and out and levels
// count to their new value. Under the pointer each device lights up and fades again, like the other buttons of
// the taskbar. At rest nothing is drawn.
//
// It never covers anything but free taskbar: where the app buttons leave too little room, a "more" button stands
// for the rest and opens the panel (panel.c). It lies directly above the taskbar, so whatever covers that
// covers the strip too, and it is hidden while the taskbar is. Devices can be dragged into another order,
// or onto the "more" button, which appears for that: then only the panel shows them.
#define COBJMACROS
#include <windows.h>
#include <windowsx.h>
#include <commctrl.h>
#include <dwmapi.h>
#include <uxtheme.h>
#include <ole2.h>
#include <uiautomation.h>
#include "paint.h"
#include "strip.h"

#define LOOK_MS 120u
#define ROOM_MS 10000u

// The free parts of the taskbar, on the screen: where the last app button ends, and the first gap from the left.
// `tray` is where the notification area begins, and `weather` how far in front of that the weather does, 0 when it is
// elsewhere. `from` and `to` are the ends of the taskbar this was measured on.
typedef struct { bool known, tall; LONG apps_end, gap_from, gap_to, tray, weather, from, to; } Room;

static struct {
    SRWLOCK   lock;
    HANDLE    thread, room_thread, wake, done, measure;
    bool      stop;
    StripItem items[STRIP_MAX];
    int       count;
    StripText text;
    HWND      owner;
    UINT      message;
    StripSide side;
    Room      room;
    bool      measured;  // Whether the taskbar was asked at all.
} g_strip = { .lock = SRWLOCK_INIT };

// A device on the strip. `edge` is how far its left side is from the right end of the strip.
typedef struct {
    StripItem item;
    Spring    edge, wide, seen, level;
    float     lit;  // How far the light under the pointer is on.
    bool      leaving;
} Slot;

// What the window shows. Only its thread uses this.
static struct {
    HWND          hwnd, bar, notify, tips;
    HWINEVENTHOOK hook, front_hook;
    Slot          slots[STRIP_MAX * 2];
    int           count;
    Spring        right;
    float         anchor;  // The end of the strip that stays: the right one, or on the left side the left one.
    bool          left, tall, placed;
    int           hover;  // A slot, or -1.
    bool          pressed;
    // Dragging: the slot held or -1, where the pointer went down and how far that was from the slot.
    int           held, down_x;
    float         held_at;
    bool          dragging, over_more;
    ULONGLONG     settle;  // Until then the app may not know the new order yet.
    int           y, w, h, dpi, tools;
    UINT          shell_hook;
    bool          light, calm, moved, covered;
    HFONT         words, signs, bolts;
} g_now;

static int px(int n) { return MulDiv(n, g_now.dpi, 96); }

// The same with x and y exchanged when the taskbar is at the side of the screen.
static RECT turned(RECT r, bool tall) { return tall ? (RECT){ r.top, r.left, r.bottom, r.right } : r; }

static int along(POINT p) { return g_now.tall ? p.y : p.x; }

static bool is_tall(RECT bar) { return bar.bottom - bar.top > bar.right - bar.left; }

static bool light_taskbar(void) {
    DWORD on = 0, size = sizeof on;
    RegGetValueW(HKEY_CURRENT_USER, L"Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize", L"SystemUsesLightTheme", RRF_RT_REG_DWORD, NULL, &on, &size);
    return on != 0;
}

static int width(HDC dc, HFONT f, const wchar_t *s) {
    SIZE z = { 0 };
    SelectObject(dc, f);
    GetTextExtentPoint32W(dc, s, lstrlenW(s), &z);
    return (z.cx + FINE - 1) / FINE;
}

static void drop_fonts(void) {
    HFONT all[] = { g_now.words, g_now.signs, g_now.bolts };
    for (int i = 0; i < 3; i++) if (all[i]) DeleteObject(all[i]);
    g_now.words = g_now.signs = g_now.bolts = NULL;
}

static void make_fonts(void) {
    if (g_now.words) return;
    const wchar_t *signs = sign_face();
    g_now.words = soft_font(px(g_now.tall ? 11 : 12), FW_NORMAL, word_face());
    g_now.signs = soft_font(px(16), FW_NORMAL, signs);
    g_now.bolts = soft_font(px(10), FW_NORMAL, signs);
}

static int item_width(HDC dc, const StripItem *d) {
    if (d->more) return px(32);
    if (g_now.tall) return px(44);
    wchar_t level[8];
    wsprintfW(level, L"%d%%", d->battery);
    return px(8 + 16 + 5) + width(dc, g_now.words, level) + px(8) + (d->charging ? px(12) : 0);
}

// Gives every device its place, from the right end to the left.
static void arrange(void) {
    HDC dc = CreateCompatibleDC(NULL);
    make_fonts();
    float edge = 0, total = 0;
    for (int i = 0; i < g_now.count; i++) if (!g_now.slots[i].leaving) total += (float)item_width(dc, &g_now.slots[i].item);
    g_now.right.to = g_now.anchor + (g_now.left ? total : 0);
    if (!g_now.placed) jump(&g_now.right, g_now.right.to);
    g_now.placed = true;
    for (int i = g_now.count - 1; i >= 0; i--) {
        Slot *s = &g_now.slots[i];
        if (s->leaving) continue;
        s->wide.to = (float)item_width(dc, &s->item);
        edge += s->wide.to;
        if (i == g_now.held && g_now.dragging) continue;
        s->edge.to = edge;
        if (s->wide.at == 0) {  // New: it slides in from the side the strip is on.
            jump(&s->wide, s->wide.to);
            s->edge.at = edge + (g_now.left ? (float)px(24) - (g_now.right.to - g_now.right.at) : -(float)px(24));
        }
    }
    DeleteDC(dc);
}

static void draw(void) {
    float extent = 1;
    for (int i = 0; i < g_now.count; i++) extent = fmaxf(extent, g_now.slots[i].edge.at);
    int size = (int)ceilf(extent) + px(2), w = g_now.tall ? g_now.h : size, h = g_now.tall ? size : g_now.h;
    g_now.w = size;
    make_fonts();
    Canvas c;
    if (canvas_open(&c, w, h)) {
        // Clicks fall through a pixel that is fully clear.
        for (int i = 0; i < w * h; i++) c.out[i] = 0x01000000;
        for (int k = 0; k <= g_now.count; k++) {
            // The one being dragged comes last, above the others.
            int i = k < g_now.count ? k : g_now.held;
            if (i < 0 || (k < g_now.count) == (g_now.dragging && i == g_now.held) || (k == g_now.count && !g_now.dragging)) continue;
            const Slot *s = &g_now.slots[i];
            const StripItem *d = &s->item;
            COLORREF plain = g_now.light ? RGB(0x1b, 0x1b, 0x1b) : RGB(255, 255, 255);
            COLORREF color = d->battery <= 20 && !d->charging ? (g_now.light ? RGB(0xc4, 0x2b, 0x1c) : RGB(0xff, 0x99, 0xa4)) : plain;
            bool down = i == g_now.hover && g_now.pressed;
            float left = (float)size - s->edge.at, in = flat_windows() ? 0 : (float)px(1), off = flat_windows() ? 0 : (float)px(4);
            float x0 = left + in, x1 = left + s->wide.at - in, y0 = off, y1 = (float)g_now.h - off;
            if (g_now.tall) { x0 = off; x1 = (float)w - off; y0 = left + in; y1 = left + s->wide.at - in; }
            if (flat_windows()) fill_box(&c, x0, y0, x1, y1, 0, plain, (down ? 45 : 26) * s->lit * unit(s->seen.at));
            else light_box(&c, x0, y0, x1, y1, (float)px(4), g_now.light, down, s->lit * unit(s->seen.at));
            int alpha = (int)((d->online ? 255 : 120) * unit(s->seen.at) * (down ? 0.75f : 1)), x = (int)lroundf(left) + px(8);
            const wchar_t *sign = d->more ? SIGN_MORE : d->keyboard ? SIGN_KEYBOARD : SIGN_MOUSE;
            float beat = g_now.calm ? 1 : 0.65f + 0.35f * cosf((float)(GetTickCount64() % 1600) * 6.2831853f / 1600);
            if (g_now.tall) {
                int top = (int)lroundf(left), end = top + (int)lroundf(s->wide.at);
                write_text(&c, g_now.signs, sign, d->more ? (RECT){ 0, top, w, end } : (RECT){ 0, top + px(5), w, top + px(23) }, color, alpha, DT_CENTER | DT_NOCLIP);
                if (d->more) continue;
                wchar_t level[8];
                wsprintfW(level, L"%d%%", min(max((int)lroundf(s->level.at), 0), 100));
                HDC dc = CreateCompatibleDC(NULL);
                int bolt = d->charging ? px(10) : 0, from = (w - width(dc, g_now.words, level) - bolt) / 2;
                DeleteDC(dc);
                if (bolt) write_text(&c, g_now.bolts, SIGN_BOLT, (RECT){ from, top + px(23), from + bolt, top + px(39) }, color, (int)((float)alpha * beat), DT_LEFT | DT_NOCLIP);
                write_text(&c, g_now.words, level, (RECT){ from + bolt, top + px(23), w, top + px(39) }, color, alpha, DT_LEFT | DT_NOCLIP);
                continue;
            }
            write_text(&c, g_now.signs, sign, (RECT){ x, 0, x + px(18), h }, color, alpha, DT_LEFT | DT_NOCLIP);
            if (d->more) continue;
            x += px(16 + 5);
            if (d->charging) {
                write_text(&c, g_now.bolts, SIGN_BOLT, (RECT){ x, 0, x + px(12), h }, color, (int)((float)alpha * beat), DT_LEFT | DT_NOCLIP);
                x += px(12);
            }
            wchar_t level[8];
            wsprintfW(level, L"%d%%", min(max((int)lroundf(s->level.at), 0), 100));
            write_text(&c, g_now.words, level, (RECT){ x, 0, x + px(40), h }, color, alpha, DT_LEFT | DT_NOCLIP);
        }
        POINT from = { 0, 0 };
        SIZE whole = { w, h };
        int start = (int)lroundf(g_now.right.at) - size;
        BLENDFUNCTION blend = { AC_SRC_OVER, 0, 255, AC_SRC_ALPHA };
        // The place goes first: the right end must not wobble when the width changes.
        SetWindowPos(g_now.hwnd, NULL, g_now.tall ? g_now.y : start, g_now.tall ? start : g_now.y, w, h, SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOOWNERZORDER | (g_now.covered ? SWP_HIDEWINDOW : SWP_SHOWWINDOW));
        UpdateLayeredWindow(g_now.hwnd, NULL, NULL, &whole, c.front, &from, 0, &blend, ULW_ALPHA);
    }
    canvas_close(&c);
}

static void tooltips(void) {
    if (!g_now.tips) return;
    TTTOOLINFOW t = { .cbSize = TTTOOLINFOW_V1_SIZE, .uFlags = TTF_SUBCLASS, .hwnd = g_now.hwnd };
    for (int i = 0; i < g_now.tools; i++) {
        t.uId = (UINT_PTR)i;
        SendMessageW(g_now.tips, TTM_DELTOOLW, 0, (LPARAM)&t);
    }
    g_now.tools = 0;
    for (int i = 0; i < g_now.count; i++) {
        const Slot *s = &g_now.slots[i];
        if (s->leaving) continue;
        wchar_t line[160];
        if (s->item.more) lstrcpynW(line, s->item.name, ARRAYSIZE(line));
        else wsprintfW(line, L"%s \x00b7 %d%%", s->item.name, s->item.battery);
        int x = g_now.w - (int)s->edge.at;
        t.uId = (UINT_PTR)g_now.tools++;
        t.rect = turned((RECT){ x, 0, x + (int)s->wide.at, g_now.h }, g_now.tall);
        t.lpszText = line;
        SendMessageW(g_now.tips, TTM_ADDTOOLW, 0, (LPARAM)&t);
    }
}

static int slot_at(int x) {
    for (int i = 0; i < g_now.count; i++) {
        const Slot *s = &g_now.slots[i];
        float from = (float)g_now.w - s->edge.to;
        if (!s->leaving && (float)x >= from && (float)x < from + s->wide.to) return i;
    }
    return -1;
}

static void hover(int slot) {
    if (slot == g_now.hover) return;
    g_now.hover = slot;
    g_now.pressed = false;
    g_now.moved = true;
}

// Moves everything by one frame. Returns whether there is more to come.
static bool advance(float dt) {
    float was = g_now.right.at;
    bool more = step(&g_now.right, dt, 0.3f, BOUNCY, g_now.calm);
    // On the left the end they are measured from moves: the held device stays under the pointer, leaving ones where they are.
    for (int i = 0; g_now.left && i < g_now.count; i++) {
        if (g_now.slots[i].leaving || (g_now.dragging && i == g_now.held)) jump(&g_now.slots[i].edge, g_now.slots[i].edge.at + g_now.right.at - was);
    }
    int kept = 0, hovered = -1, held = -1;
    for (int i = 0; i < g_now.count; i++) {
        Slot s = g_now.slots[i];
        more |= fade(&s.lit, i == g_now.hover, dt, g_now.calm);
        more |= step(&s.edge, dt, 0.3f, BOUNCY, g_now.calm);
        more |= step(&s.wide, dt, 0.3f, BOUNCY, g_now.calm);
        more |= step(&s.seen, dt, 0.01f, SMOOTH, g_now.calm);
        more |= step(&s.level, dt, 0.3f, SMOOTH, g_now.calm);
        if (s.leaving && s.seen.at <= 0.01f) continue;
        if (i == g_now.hover) hovered = kept;
        if (i == g_now.held) held = kept;
        g_now.slots[kept++] = s;
    }
    g_now.hover = hovered;
    g_now.held = held;
    g_now.count = kept;
    return more;
}

void strip_tell(POINT at, WORD event, int value) {
    AcquireSRWLockShared(&g_strip.lock);
    HWND owner = g_strip.owner;
    UINT message = g_strip.message;
    ReleaseSRWLockShared(&g_strip.lock);
    if (owner) PostMessageW(owner, message, MAKEWPARAM(at.x, at.y), MAKELPARAM(event, value));
}

static int more_slot(void) {
    for (int i = 0; i < g_now.count; i++) if (g_now.slots[i].item.more && !g_now.slots[i].leaving) return i;
    return -1;
}

void strip_invite(bool on) { hover(on ? more_slot() : -1); }

static void swap_slots(int a, int b) {
    Slot s = g_now.slots[a];
    g_now.slots[a] = g_now.slots[b];
    g_now.slots[b] = s;
}

// The held device follows the pointer at `x` on the screen; the others make room.
static void drag_to(int x) {
    if (!g_now.dragging) {
        if (abs(x - g_now.down_x) < GetSystemMetrics(SM_CXDRAG)) return;
        g_now.dragging = true;
        SendMessageW(g_now.tips, TTM_POP, 0, 0);
        if (more_slot() < 0 && g_now.count < (int)ARRAYSIZE(g_now.slots)) {
            // It is always at the outer end.
            int place = g_now.left ? 0 : g_now.count;
            MoveMemory(&g_now.slots[place + 1], &g_now.slots[place], (size_t)(g_now.count - place) * sizeof *g_now.slots);
            g_now.count++;
            if (g_now.left) g_now.held++;
            Slot *more = &g_now.slots[place];
            *more = (Slot){ .item = { .more = true, .online = true, .battery = 100 }, .seen = { .to = 1 }, .level = { 100, 100, 0 } };
            AcquireSRWLockShared(&g_strip.lock);
            lstrcpynW(more->item.name, g_strip.text.more, ARRAYSIZE(more->item.name));
            ReleaseSRWLockShared(&g_strip.lock);
            arrange();
        }
    }
    int drop_on = more_slot();
    g_now.over_more = drop_on >= 0 && (g_now.left ? (float)x < g_now.anchor + g_now.slots[drop_on].wide.to : (float)x >= g_now.right.to - g_now.slots[drop_on].wide.to);
    Slot *s = &g_now.slots[g_now.held];
    float widest = 0;
    for (int i = 0; i < g_now.count; i++) if (!g_now.slots[i].leaving) widest += g_now.slots[i].wide.to;
    jump(&s->edge, fminf(fmaxf(g_now.right.at - (float)x + g_now.held_at, s->wide.to), widest));
    for (;;) {
        int i = g_now.held;
        float middle = g_now.slots[i].edge.at - g_now.slots[i].wide.to / 2;
        const Slot *before = i > 0 ? &g_now.slots[i - 1] : NULL, *after = i + 1 < g_now.count ? &g_now.slots[i + 1] : NULL;
        int with = -1;
        if (before && !before->leaving && !before->item.more && middle > before->edge.to - before->wide.to / 2) with = i - 1;
        else if (after && !after->leaving && !after->item.more && middle < after->edge.to - after->wide.to / 2) with = i + 1;
        if (with < 0) break;
        swap_slots(i, with);
        g_now.held = with;
        arrange();
    }
    // Over the "more" button that lights up instead, and the device fades: it would go there.
    g_now.slots[g_now.held].seen.to = g_now.over_more ? 0.35f : 1;
    g_now.hover = g_now.over_more ? more_slot() : g_now.held;
    g_now.moved = true;
}

static void let_go(bool keep) {
    bool dragged = g_now.dragging, put_away = g_now.over_more;
    int i = g_now.held;
    g_now.dragging = g_now.over_more = false;
    g_now.held = -1;
    g_now.pressed = false;
    g_now.moved = true;
    if (!dragged || i < 0) return;
    g_now.slots[i].seen.to = 1;
    if (keep && put_away) {
        g_now.slots[i].leaving = true;
        g_now.slots[i].seen.to = 0;
        g_now.settle = GetTickCount64() + 600;
        strip_tell((POINT){ 0, 0 }, WM_MOVE, g_now.slots[i].item.device | STRIP_PIN << 8);
    }
    arrange();
    if (!keep || put_away) return;
    // The app keeps the order: it moves this device in front of the one now after it.
    int device = g_now.slots[i].item.device, other = device;
    WORD event = WM_MOVE;
    if (i + 1 < g_now.count && !g_now.slots[i + 1].leaving && !g_now.slots[i + 1].item.more) other = g_now.slots[i + 1].item.device;
    else if (i > 0 && !g_now.slots[i - 1].item.more) { other = g_now.slots[i - 1].item.device; event = STRIP_AFTER; }
    g_now.settle = GetTickCount64() + 600;
    strip_tell((POINT){ 0, 0 }, event, device | other << 8);
}

static LRESULT CALLBACK strip_proc(HWND h, UINT msg, WPARAM wp, LPARAM lp) {
    if (g_now.shell_hook && msg == g_now.shell_hook) {
        // A window came or went, so the taskbar may have more or fewer buttons.
        if (wp == HSHELL_WINDOWCREATED || wp == HSHELL_WINDOWDESTROYED) SetEvent(g_strip.measure);
        return 0;
    }
    POINT at = { GET_X_LPARAM(lp), GET_Y_LPARAM(lp) };
    switch (msg) {
        case WM_MOUSEACTIVATE: return MA_NOACTIVATE;
        case WM_SETTINGCHANGE: SetEvent(g_strip.measure); break;
        case WM_MOUSEMOVE: {
            TRACKMOUSEEVENT t = { .cbSize = sizeof t, .dwFlags = TME_LEAVE, .hwndTrack = h };
            TrackMouseEvent(&t);
            if (g_now.held >= 0) {
                ClientToScreen(h, &at);
                drag_to(along(at));
            } else {
                hover(slot_at(along(at)));
            }
            return 0;
        }
        case WM_MOUSELEAVE:
            if (g_now.held < 0) hover(-1);
            return 0;
        case WM_CAPTURECHANGED: let_go(false); return 0;
        case WM_LBUTTONDOWN:
            g_now.pressed = g_now.moved = true;
            g_now.held = slot_at(along(at));
            if (g_now.held < 0) return 0;
            g_now.held_at = (float)along(at) - ((float)g_now.w - g_now.slots[g_now.held].edge.at);
            if (g_now.slots[g_now.held].item.more) g_now.held = -1;
            else SetCapture(h);
            ClientToScreen(h, &at);
            g_now.down_x = along(at);
            return 0;
        case WM_LBUTTONUP: {
            int i = slot_at(along(at));
            bool dragged = g_now.dragging;
            let_go(true);
            if (GetCapture() == h) ReleaseCapture();
            if (dragged) return 0;
            ClientToScreen(h, &at);
            if (i < 0) return 0;
            const Slot *s = &g_now.slots[i];
            if (s->item.more) {
                RECT from, bar;
                GetWindowRect(h, &from);
                GetWindowRect(g_now.bar, &bar);
                from = turned(from, g_now.tall);
                from.left += g_now.w - (int)s->edge.to;
                from.right = from.left + (int)s->wide.to;
                panel_toggle(turned(from, g_now.tall), bar);
            } else {
                strip_tell(at, WM_LBUTTONUP, s->item.device);
            }
            return 0;
        }
        case WM_RBUTTONUP: {
            int i = slot_at(along(at));
            if (g_now.held >= 0) return 0;
            ClientToScreen(h, &at);
            strip_tell(at, WM_CONTEXTMENU, i >= 0 && !g_now.slots[i].item.more ? g_now.slots[i].item.device + 1 : 0);
            return 0;
        }
        case WM_NCDESTROY:
            // Explorer ended and took its children along.
            g_now.hwnd = NULL;
            break;
        default: break;
    }
    return DefWindowProcW(h, msg, wp, lp);
}

static void CALLBACK taskbar_moved(HWINEVENTHOOK hook, DWORD event, HWND h, LONG object, LONG child, DWORD thread, DWORD time) {
    (void)hook; (void)child; (void)thread; (void)time;
    if (event == EVENT_SYSTEM_FOREGROUND || (object == OBJID_WINDOW && (h == g_now.notify || h == g_now.bar))) SetEvent(g_strip.wake);
    // The app buttons and the weather moved too: another alignment, or the notification area has more icons.
    if (object == OBJID_WINDOW && event != EVENT_SYSTEM_FOREGROUND && g_now.bar && IsChild(g_now.bar, h)) SetEvent(g_strip.measure);
}

static void drop(void) {
    if (g_now.hook) UnhookWinEvent(g_now.hook);
    if (g_now.front_hook) UnhookWinEvent(g_now.front_hook);
    panel_drop();
    if (g_now.tips) DestroyWindow(g_now.tips);
    if (g_now.hwnd) DestroyWindow(g_now.hwnd);
    drop_fonts();
    ZeroMemory(&g_now, sizeof g_now);
    g_now.hover = g_now.held = -1;
}

static bool make(HWND bar, HWND notify) {
    HINSTANCE self = GetModuleHandleW(NULL);
    WNDCLASSW c = { .lpfnWndProc = strip_proc, .hInstance = self, .lpszClassName = L"GearAppStrip", .hCursor = LoadCursorW(NULL, (LPCWSTR)IDC_ARROW) };
    RegisterClassW(&c);
    g_now.hwnd = CreateWindowExW(WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW, c.lpszClassName, L"GearApp", WS_POPUP, 0, 0, 1, 1, bar, NULL, self, NULL);
    if (!g_now.hwnd) return false;
    g_now.bar = bar;
    g_now.notify = notify;
    g_now.hover = g_now.held = -1;
    g_now.tips = CreateWindowExW(WS_EX_TOPMOST, TOOLTIPS_CLASSW, NULL, WS_POPUP | TTS_NOPREFIX | TTS_ALWAYSTIP, 0, 0, 0, 0, g_now.hwnd, NULL, self, NULL);
    DWORD process = 0, thread = GetWindowThreadProcessId(notify, &process);
    g_now.hook = SetWinEventHook(EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_LOCATIONCHANGE, NULL, taskbar_moved, process, thread, WINEVENT_OUTOFCONTEXT);
    if (RegisterShellHookWindow(g_now.hwnd)) g_now.shell_hook = RegisterWindowMessageW(L"SHELLHOOK");
    g_now.front_hook = SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, NULL, taskbar_moved, 0, 0, WINEVENT_OUTOFCONTEXT);
    return true;
}

static bool same_device(const StripItem *a, const StripItem *b) { return a->more == b->more && a->keyboard == b->keyboard && lstrcmpW(a->name, b->name) == 0; }

// Matches the slots with the devices: known ones keep their motion, missing ones leave.
static void take_items(const StripItem *items, int count) {
    Slot next[ARRAYSIZE(g_now.slots)];
    bool used[ARRAYSIZE(g_now.slots)] = { false };
    int n = 0;
    ZeroMemory(next, sizeof next);
    for (int i = 0; i < count; i++) {
        Slot s = { 0 };
        for (int k = 0; k < g_now.count; k++) {
            if (used[k] || !same_device(&g_now.slots[k].item, &items[i])) continue;
            used[k] = true;
            s = g_now.slots[k];
            break;
        }
        s.item = items[i];
        s.leaving = false;
        s.seen.to = 1;
        s.level.to = (float)items[i].battery;
        next[n++] = s;
    }
    for (int k = 0; k < g_now.count && n < (int)ARRAYSIZE(next); k++) {
        if (used[k]) continue;
        Slot s = g_now.slots[k];
        s.leaving = true;
        s.edge.to = s.edge.at;
        s.seen.to = 0;
        next[n++] = s;
    }
    CopyMemory(g_now.slots, next, sizeof next);
    g_now.count = n;
    g_now.hover = -1;
    let_go(false);
}

// Whether something else is on the screen where the taskbar should be: a full screen app, or nothing while the taskbar
// hides itself. A menu or tooltip covers only a part, so one free place is enough. `b` and `n` are turned.
static bool taskbar_covered(HWND bar, RECT b, RECT n, bool tall) {
    if (!IsWindowVisible(bar)) return true;
    LONG y = (b.top + b.bottom) / 2, places[] = { b.left + 4, n.left + 4, (n.left + n.right) / 2, n.right - 4 };
    for (int i = 0; i < 4; i++) {
        POINT p = { tall ? y : places[i], tall ? places[i] : y };
        HWND top = GetAncestor(WindowFromPoint(p), GA_ROOT);
        if (top == bar) return false;
        // The first start lies over the taskbar and shows this strip through a hole.
        wchar_t title[32];
        DWORD process = 0;
        if (top && GetWindowThreadProcessId(top, &process) && process == GetCurrentProcessId() && GetWindowTextW(top, title, ARRAYSIZE(title)) && !lstrcmpW(title, L"GearApp intro")) return false;
    }
    return true;
}

// Keeps the strip directly above the taskbar. Windows lowers the taskbar under full screen apps, and everything above it
// must stay above the strip as well.
static void lie_on(HWND bar) {
    HWND over = GetWindow(bar, GW_HWNDPREV);
    for (; over; over = GetWindow(over, GW_HWNDPREV)) {
        if (over == g_now.hwnd) return;
        if (over != g_now.tips && IsWindowVisible(over)) break;
    }
    SetWindowPos(g_now.hwnd, over ? over : HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER);
}

// The devices with a known battery that have room, and at the outer end the "more" button if any has not.
static int choose_items(const StripItem *all, int count, const StripText *text, int room, bool left, StripItem *out) {
    HDC dc = CreateCompatibleDC(NULL);
    make_fonts();
    int n = 0, total = 0, fit = 0, used = 0;
    bool behind = false, low = false;
    ZeroMemory(out, (STRIP_MAX + 1) * sizeof *out);
    for (int i = 0; i < count; i++) {
        if (all[i].battery < 0) continue;
        if (all[i].hidden) {
            behind = true;
            low |= all[i].battery <= 20 && !all[i].charging;
            continue;
        }
        out[n] = all[i];
        total += item_width(dc, &out[n++]);
    }
    if (behind || (room >= 0 && total > room)) {
        StripItem more = { .more = true, .online = true, .battery = 100 };
        lstrcpynW(more.name, text->more, ARRAYSIZE(more.name));
        for (used = item_width(dc, &more); fit < n && ((used += item_width(dc, &out[fit])) <= room || room < 0);) fit++;
        // It warns for a device it stands for.
        for (int i = fit; i < n; i++) low |= out[i].battery <= 20 && !out[i].charging;
        if (low) more.battery = 0;
        ZeroMemory(out + fit, (size_t)(STRIP_MAX + 1 - fit) * sizeof *out);
        if (left) MoveMemory(out + 1, out, (size_t)fit * sizeof *out);
        out[left ? 0 : fit] = more;
        n = fit + 1;
    }
    DeleteDC(dc);
    return n;
}

// Brings the targets in line with the devices, the taskbar and the theme.
static void refresh(void) {
    StripItem all[STRIP_MAX], items[STRIP_MAX + 1];
    AcquireSRWLockShared(&g_strip.lock);
    int given = g_strip.count, count = 0;
    CopyMemory(all, g_strip.items, sizeof all);
    StripText text = g_strip.text;
    StripSide side = g_strip.side;
    Room room = g_strip.room;
    bool measured = g_strip.measured;
    ReleaseSRWLockShared(&g_strip.lock);
    HWND bar = FindWindowW(L"Shell_TrayWnd", NULL), notify = bar ? FindWindowExW(bar, NULL, L"TrayNotifyWnd", NULL) : NULL;
    RECT b, n;
    if (!notify || !GetWindowRect(bar, &b) || !GetWindowRect(notify, &n)) {
        drop();
        return;
    }
    bool tall = is_tall(b);
    b = turned(b, tall);
    n = turned(n, tall);
    // The taskbar went to another side of the screen, or the screen changed.
    if (room.known && (room.tall != tall || room.from != b.left || room.to != b.right)) {
        drop();
        SetEvent(g_strip.measure);
        return;
    }
    if (tall) {
        if (room.tray) n.left = room.tray;
        n.right = b.right;
        n.top = b.top;
        n.bottom = b.bottom;
    }
    if (g_now.bar && (g_now.bar != bar || g_now.notify != notify || !IsWindow(g_now.hwnd))) drop();
    for (int i = 0; i < given; i++) if (all[i].battery >= 0) count++;
    // Its place must be known first.
    if (!g_now.hwnd && (count == 0 || !measured || !make(bar, notify))) return;
    g_now.tall = tall;
    if (count == 0 && g_now.count == 0) {
        drop();
        return;
    }
    bool first = g_now.h == 0;
    BOOL moving = TRUE;
    SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, &moving, 0);
    g_now.calm = !moving;

    int dpi = (int)GetDpiForWindow(bar), y = n.top, h = n.bottom - n.top;
    bool light = light_taskbar(), scaled = dpi != g_now.dpi;
    if (scaled) drop_fonts();
    g_now.dpi = dpi;
    int gap = room.known ? (int)room.gap_to - (int)room.gap_from - px(12) : 0;
    // Without room for one device there, it stays beside the clock.
    // A drag, or the order it left, was about the devices of before.
    static int before;
    if (given != before) {
        before = given;
        if (g_now.dragging) {
            let_go(false);
            if (g_now.hwnd && GetCapture() == g_now.hwnd) ReleaseCapture();
        }
        g_now.settle = 0;
    }
    bool left = side == STRIP_LEFT && gap >= px(72), turned = !first && left != g_now.left;
    LONG end = n.left - room.weather;
    float anchor = left ? (float)(room.gap_from + px(6)) : (float)end;
    count = choose_items(all, given, &text, left ? gap : room.known ? max((int)end - (int)room.apps_end - px(6), 0) : -1, left, items);
    lie_on(bar);
    int live = 0;
    bool same = true;
    for (int i = 0; i < g_now.count; i++) {
        if (g_now.slots[i].leaving) continue;
        same = same && live < count && memcmp(&items[live], &g_now.slots[i].item, sizeof *items) == 0;
        live++;
    }
    // While one is dragged, and until the app has the new order, the order here counts.
    same = (same && live == count) || g_now.dragging || GetTickCount64() < g_now.settle;
    panel_show(all, given, &text, light, g_now.calm, dpi);
    bool covered = taskbar_covered(bar, b, n, tall), uncovered = g_now.covered && !covered;
    if (covered != g_now.covered) {
        g_now.covered = covered;
        if (covered) {
            ShowWindow(g_now.hwnd, SW_HIDE);
            panel_drop();
        }
    }
    if (first || light != g_now.light) SetWindowTheme(g_now.tips, light ? L"Explorer" : L"DarkMode_Explorer", NULL);
    if (same && !scaled && !first && !uncovered && light == g_now.light && !turned && anchor == g_now.anchor && y == g_now.y && h == g_now.h) {
        return;
    }
    g_now.light = light;
    g_now.y = y;
    g_now.h = h;
    g_now.anchor = anchor;
    g_now.left = left;
    if (scaled || turned) g_now.placed = false;
    if (!same) take_items(items, count);
    if (turned) {
        // It does not cross the app buttons: it goes here and comes in there.
        let_go(false);
        for (int i = 0; i < g_now.count; i++) g_now.slots[i].wide.at = g_now.slots[i].seen.at = 0;
    }
    arrange();
    g_now.moved = true;
}

static bool charging(void) {
    for (int i = 0; i < g_now.count; i++) if (g_now.slots[i].item.charging) return !g_now.calm;
    return false;
}

// Where the taskbar has buttons. Windows 11 draws them itself, so only its accessibility tree tells. The answer can take
// a while, hence the extra thread.
static Room find_room(IUIAutomation *ui, IUIAutomationCondition *buttons, IUIAutomationCacheRequest *wanted) {
    HWND bar = FindWindowW(L"Shell_TrayWnd", NULL), notify = bar ? FindWindowExW(bar, NULL, L"TrayNotifyWnd", NULL) : NULL;
    RECT b, n, taken[64];
    IUIAutomationElement *root = NULL;
    IUIAutomationElementArray *found = NULL;
    Room room = { 0 };
    int kept = 0;
    if (!notify || !GetWindowRect(bar, &b) || !GetWindowRect(notify, &n) || FAILED(IUIAutomation_ElementFromHandle(ui, bar, &root)) || !root) return room;
    room.tall = is_tall(b);
    b = turned(b, room.tall);
    n = turned(n, room.tall);
    room.from = b.left;
    room.to = b.right;
    RECT weather = { 0 };
    LONG tray = b.right;
    if (SUCCEEDED(IUIAutomationElement_FindAllBuildCache(root, TreeScope_Descendants, buttons, wanted, &found)) && found) {
        int count = 0;
        IUIAutomationElementArray_get_Length(found, &count);
        for (int i = 0; i < count && kept < (int)ARRAYSIZE(taken); i++) {
            IUIAutomationElement *e = NULL;
            RECT r = { 0 };
            if (FAILED(IUIAutomationElementArray_GetElement(found, i, &e)) || !e) continue;
            if (SUCCEEDED(IUIAutomationElement_get_CachedBoundingRectangle(e, &r)) && r.right > r.left && r.bottom > r.top) {
                BSTR class = NULL, id = NULL;
                IUIAutomationElement_get_CachedClassName(e, &class);
                IUIAutomationElement_get_CachedAutomationId(e, &id);
                r = turned(r, room.tall);
                if (class && !wcsncmp(class, L"SystemTray.", 11)) tray = min(tray, r.left);
                else if (id && !lstrcmpW(id, L"WidgetsButton")) weather = r;
                else taken[kept++] = r;
                SysFreeString(class);
                SysFreeString(id);
            }
            IUIAutomationElement_Release(e);
        }
        IUIAutomationElementArray_Release(found);
    }
    IUIAutomationElement_Release(root);
    if (!kept) return room;
    // At the side the window of the notification area does not tell where Windows 11 draws it.
    if (room.tall && tray < b.right) n.left = tray;
    room.tray = n.left;
    int buttons_kept = 0;
    for (int i = 0; i < kept; i++) if (taken[i].left < n.left) taken[buttons_kept++] = taken[i];
    kept = buttons_kept;
    room.known = true;
    room.apps_end = b.left;
    int close = MulDiv(24, (int)GetDpiForWindow(bar), 96);
    bool in_front = weather.right > weather.left && weather.left < n.left && weather.right >= n.left - close;
    if (in_front) room.weather = n.left - weather.left;
    for (int i = 0; i < kept; i++) room.apps_end = max(room.apps_end, min(taken[i].right, n.left));
    // From the left edge over every button that follows closely, to the first one that does not.
    if (weather.right > weather.left && weather.left < n.left && kept < (int)ARRAYSIZE(taken)) taken[kept++] = weather;
    if (!in_front && weather.right > weather.left) room.apps_end = max(room.apps_end, min(weather.right, n.left));
    room.gap_from = b.left;
    for (bool more = true; more;) {
        more = false;
        for (int i = 0; i < kept; i++) {
            if (taken[i].left > room.gap_from + close || taken[i].right <= room.gap_from) continue;
            room.gap_from = min(taken[i].right, n.left);
            more = room.gap_from < n.left;
        }
    }
    room.gap_to = n.left;
    for (int i = 0; i < kept; i++) if (taken[i].left >= room.gap_from) room.gap_to = min(room.gap_to, taken[i].left);
    return room;
}

static DWORD WINAPI room_thread(void *unused) {
    (void)unused;
    SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    if (FAILED(CoInitializeEx(NULL, COINIT_MULTITHREADED))) return 0;
    IUIAutomation *ui = NULL;
    IUIAutomationCondition *buttons = NULL;
    IUIAutomationCacheRequest *wanted = NULL;
    VARIANT kind = { .vt = VT_I4, .lVal = UIA_ButtonControlTypeId };
    if (SUCCEEDED(CoCreateInstance(&CLSID_CUIAutomation, NULL, CLSCTX_INPROC_SERVER, &IID_IUIAutomation, (void **)&ui)) &&
        SUCCEEDED(IUIAutomation_CreatePropertyCondition(ui, UIA_ControlTypePropertyId, kind, &buttons)) && SUCCEEDED(IUIAutomation_CreateCacheRequest(ui, &wanted))) {
        IUIAutomationCacheRequest_AddProperty(wanted, UIA_BoundingRectanglePropertyId);
        IUIAutomationCacheRequest_AddProperty(wanted, UIA_ClassNamePropertyId);
        IUIAutomationCacheRequest_AddProperty(wanted, UIA_AutomationIdPropertyId);
        int tries = 0;
        do {
            Room room = find_room(ui, buttons, wanted);
            AcquireSRWLockExclusive(&g_strip.lock);
            // Now and then the taskbar does not answer: then the last answer holds, and it is asked again soon.
            bool known = room.known;
            if (!known) room = g_strip.room;
            bool elsewhere = room.tall != g_strip.room.tall || room.tray != g_strip.room.tray || room.weather != g_strip.room.weather || room.from != g_strip.room.from || room.to != g_strip.room.to;
            tries++;
            bool enough = known || tries >= 4, news = (enough && !g_strip.measured) || elsewhere || room.known != g_strip.room.known || room.apps_end != g_strip.room.apps_end || room.gap_from != g_strip.room.gap_from || room.gap_to != g_strip.room.gap_to;
            g_strip.room = room;
            g_strip.measured |= enough;
            ReleaseSRWLockExclusive(&g_strip.lock);
            if (news) SetEvent(g_strip.wake);
            HANDLE any[] = { g_strip.done, g_strip.measure };
            // The taskbar moves its buttons for a moment first.
            if (WaitForMultipleObjects(2, any, FALSE, known ? ROOM_MS : 800) == WAIT_OBJECT_0 + 1) WaitForSingleObject(g_strip.done, 500);
        } while (WaitForSingleObject(g_strip.done, 0) == WAIT_TIMEOUT);
    }
    if (wanted) IUIAutomationCacheRequest_Release(wanted);
    if (buttons) IUIAutomationCondition_Release(buttons);
    if (ui) IUIAutomation_Release(ui);
    CoUninitialize();
    return 0;
}

static DWORD WINAPI strip_thread(void *unused) {
    (void)unused;
    SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    INITCOMMONCONTROLSEX all = { sizeof all, ICC_WIN95_CLASSES };
    InitCommonControlsEx(&all);
    LARGE_INTEGER last;
    QueryPerformanceCounter(&last);
    g_now.hover = -1;
    for (;;) {
        AcquireSRWLockShared(&g_strip.lock);
        bool stop = g_strip.stop;
        ReleaseSRWLockShared(&g_strip.lock);
        if (stop) break;
        refresh();
        ULONGLONG until = GetTickCount64() + LOOK_MS;
        while (GetTickCount64() < until) {
            MSG m;
            while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) {
                TranslateMessage(&m);
                DispatchMessageW(&m);
            }
            LARGE_INTEGER now, rate;
            QueryPerformanceCounter(&now);
            QueryPerformanceFrequency(&rate);
            float dt = (float)(now.QuadPart - last.QuadPart) / (float)rate.QuadPart;
            last = now;
            bool panel = panel_moving();
            if (g_now.hwnd && (g_now.moved || panel)) {
                if (g_now.moved) {
                    g_now.moved = advance(fminf(dt, 0.033f));
                    draw();
                    if (!g_now.moved) tooltips();
                }
                if (panel) panel_step(fminf(dt, 0.033f));
                // Waits for the next frame of the screen.
                if (FAILED(DwmFlush())) Sleep(15);
                if (WaitForSingleObject(g_strip.wake, 0) == WAIT_OBJECT_0) break;
                continue;
            }
            // The bolt of a charging device beats slowly, so a few frames a second do.
            bool beating = g_now.hwnd && !g_now.covered && charging();
            ULONGLONG t = GetTickCount64();
            DWORD left = t < until ? (DWORD)(until - t) : 0, wait = MsgWaitForMultipleObjects(1, &g_strip.wake, FALSE, beating ? min(left, 60) : left, QS_ALLINPUT);
            if (wait == WAIT_OBJECT_0) break;
            if (beating && wait == WAIT_TIMEOUT) draw();
        }
    }
    drop();
    return 0;
}

void strip_show(const StripItem *items, int count, const StripText *text, StripSide side, HWND owner, UINT message) {
    if (count > STRIP_MAX) count = STRIP_MAX;
    StripItem next[STRIP_MAX];
    ZeroMemory(next, sizeof next);
    if (count) CopyMemory(next, items, (size_t)count * sizeof *items);
    AcquireSRWLockExclusive(&g_strip.lock);
    bool changed = side != g_strip.side || count != g_strip.count || memcmp(next, g_strip.items, sizeof next) != 0;
    CopyMemory(g_strip.items, next, sizeof next);
    g_strip.count = count;
    g_strip.text = *text;
    g_strip.side = side;
    g_strip.owner = owner;
    g_strip.message = message;
    ReleaseSRWLockExclusive(&g_strip.lock);
    if (!g_strip.thread && count) {
        g_strip.stop = false;
        g_strip.wake = CreateEventW(NULL, FALSE, FALSE, NULL);
        g_strip.done = CreateEventW(NULL, TRUE, FALSE, NULL);
        g_strip.measure = CreateEventW(NULL, FALSE, FALSE, NULL);
        if (!g_strip.wake || !g_strip.done || !g_strip.measure) return;
        g_strip.room_thread = CreateThread(NULL, 0, room_thread, NULL, 0, NULL);
        g_strip.thread = CreateThread(NULL, 0, strip_thread, NULL, 0, NULL);
    } else if (changed && g_strip.wake) {
        SetEvent(g_strip.wake);
    }
}

bool strip_place(int wide, RECT *out) {
    AcquireSRWLockShared(&g_strip.lock);
    StripSide side = g_strip.side;
    Room room = g_strip.room;
    ReleaseSRWLockShared(&g_strip.lock);
    HWND bar = FindWindowW(L"Shell_TrayWnd", NULL), notify = bar ? FindWindowExW(bar, NULL, L"TrayNotifyWnd", NULL) : NULL;
    RECT b, n;
    if (!notify || !GetWindowRect(bar, &b) || !GetWindowRect(notify, &n)) return false;
    bool tall = is_tall(b);
    b = turned(b, tall);
    n = turned(n, tall);
    if (room.tall != tall) room = (Room){ 0 };
    LONG end = (tall && room.tray ? room.tray : n.left) - room.weather, from = side == STRIP_LEFT && room.known ? room.gap_from : side == STRIP_LEFT ? b.left : end - wide;
    *out = turned((RECT){ from, b.top, from + wide, b.bottom }, tall);
    return true;
}

void strip_close(void) {
    if (!g_strip.thread) return;
    AcquireSRWLockExclusive(&g_strip.lock);
    g_strip.stop = true;
    g_strip.count = 0;
    g_strip.owner = NULL;
    ReleaseSRWLockExclusive(&g_strip.lock);
    SetEvent(g_strip.done);
    SetEvent(g_strip.wake);
    // A stuck Explorer must not keep the app from ending; the window goes with the process.
    HANDLE both[] = { g_strip.thread, g_strip.room_thread };
    if (WaitForMultipleObjects(g_strip.room_thread ? 2 : 1, both, TRUE, 1000) == WAIT_TIMEOUT) return;
    CloseHandle(g_strip.thread);
    if (g_strip.room_thread) CloseHandle(g_strip.room_thread);
    CloseHandle(g_strip.wake);
    CloseHandle(g_strip.done);
    CloseHandle(g_strip.measure);
    g_strip.thread = g_strip.room_thread = g_strip.wake = g_strip.done = g_strip.measure = NULL;
    g_strip.room = (Room){ 0 };
    g_strip.measured = false;
}
