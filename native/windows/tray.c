// The notification area icon for background mode, its menu and its balloon notifications.
//
// Everything runs on the interface thread: its message loop also serves the hidden window here. The
// app asks for the chosen menu entries once per turn, so nothing calls back into Blood.
#include <windows.h>
#include <shellapi.h>
#include <windowsx.h>
#include <dwmapi.h>
#include <oleacc.h>
#include <stdbool.h>
#include <stdint.h>
#include "strip.h"
#include "tray_icon.h"

#define ICON_ID    1u
#define WM_TRAY    (WM_APP + 0x47)
#define WM_STRIP   (WM_APP + 0x48)
#define RETRY_MS   1000u
#define MAX_LABEL  256

#define MAX_DEVICES 12

enum { ACT_OPEN = 1, ACT_RESCAN = 2, ACT_QUIT = 4, ACT_SETTINGS = 8, ACT_UNPIN = 16, ACT_DEVICE = 0x100 };
#define ACT_MOVE (1ull << 32)
#define ACT_PIN  (1ull << 33)
#define ACT_AFTER (1ull << 34)
enum { LABEL_THEME, LABEL_TIP, LABEL_OPEN, LABEL_RESCAN, LABEL_SETTINGS, LABEL_QUIT, LABEL_EMPTY, LABEL_STRIP, LABEL_RESCAN_SHORT, LABEL_MORE, LABEL_UNPIN, LABEL_HIDDEN, LABEL_HIDE, LABEL_SHOW, LABELS };

typedef struct {
    bool    keyboard, selected, online, charging, hidden;
    int     battery;  // -1 when unknown
    int     number;   // What the app calls it, for as long as it runs.
    wchar_t name[MAX_LABEL], detail[MAX_LABEL];
} Device;

typedef struct {
    HWND      hwnd;
    HICON     icon;
    UINT      taskbar_created;
    bool      shown;
    ULONGLONG retry_at;
    uint64_t  actions;
    wchar_t   labels[LABELS][MAX_LABEL];
    Device    devices[MAX_DEVICES];
    int       device_count;
} Tray;

static Tray g_tray;

static HICON make_icon(void) {
    BITMAPV5HEADER h = { .bV5Size = sizeof h, .bV5Width = 32, .bV5Height = -32, .bV5Planes = 1, .bV5BitCount = 32,
                         .bV5Compression = BI_BITFIELDS, .bV5RedMask = 0xff0000, .bV5GreenMask = 0xff00,
                         .bV5BlueMask = 0xff, .bV5AlphaMask = 0xff000000 };
    void *bits = NULL;
    HDC dc = GetDC(NULL);
    HBITMAP color = CreateDIBSection(dc, (BITMAPINFO *)&h, DIB_RGB_COLORS, &bits, NULL, 0);
    ReleaseDC(NULL, dc);
    HBITMAP mask = CreateBitmap(32, 32, 1, 1, NULL);
    HICON icon = NULL;
    if (color && mask && bits) {
        unsigned char *out = bits;
        for (int i = 0; i < 4096; i += 4) {
            out[i] = TRAY_RGBA[i + 2];
            out[i + 1] = TRAY_RGBA[i + 1];
            out[i + 2] = TRAY_RGBA[i];
            out[i + 3] = TRAY_RGBA[i + 3];
        }
        ICONINFO info = { .fIcon = TRUE, .hbmMask = mask, .hbmColor = color };
        icon = CreateIconIndirect(&info);
    }
    if (color) DeleteObject(color);
    if (mask) DeleteObject(mask);
    return icon;
}

static NOTIFYICONDATAW icon_data(void) {
    NOTIFYICONDATAW n = { .cbSize = sizeof n, .hWnd = g_tray.hwnd, .uID = ICON_ID };
    n.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP;
    n.uCallbackMessage = WM_TRAY;
    n.hIcon = g_tray.icon;
    lstrcpynW(n.szTip, g_tray.labels[LABEL_TIP], ARRAYSIZE(n.szTip));
    return n;
}

static void add_icon(void) {
    NOTIFYICONDATAW n = icon_data();
    g_tray.shown = Shell_NotifyIconW(NIM_ADD, &n) || Shell_NotifyIconW(NIM_MODIFY, &n);
    if (g_tray.shown) {
        n.uVersion = NOTIFYICON_VERSION_4;
        Shell_NotifyIconW(NIM_SETVERSION, &n);
    }
}

// ---- The menu. Windows runs it (keyboard, clicks elsewhere, screen edges); the items draw themselves
// in the colours of the app.

typedef enum { ROW_DEVICE, ROW_ACTION, ROW_NOTE, ROW_LINE } RowKind;

typedef struct {
    MSAAMENUINFO  spoken;  // First, so screen readers find the text of an item Windows does not draw.
    RowKind       kind;
    wchar_t       glyph;
    const Device *device;
    wchar_t       text[MAX_LABEL * 2 + 16];
} Row;

typedef struct { COLORREF ink, sub, edge, soft, paper, charge, accent, pale, danger, hover; } Theme;

static const Theme LIGHT = { RGB(0x20, 0x33, 0x2f), RGB(0x53, 0x68, 0x63), RGB(0xdc, 0xe4, 0xe1), RGB(0xef, 0xf4, 0xf2), RGB(0xfc, 0xfd, 0xfc),
                             RGB(0x28, 0x70, 0x5b), RGB(0xd7, 0x4c, 0x2e), RGB(0xff, 0xed, 0xe7), RGB(0xb3, 0x31, 0x20), RGB(0xe9, 0xef, 0xec) };
static const Theme DARK = { RGB(0xed, 0xf3, 0xf1), RGB(0xb0, 0xc2, 0xbc), RGB(0x36, 0x46, 0x40), RGB(0x29, 0x39, 0x35), RGB(0x1c, 0x28, 0x26),
                            RGB(0x8c, 0xde, 0xc4), RGB(0xff, 0x88, 0x6c), RGB(0x49, 0x2e, 0x27), RGB(0xff, 0x9d, 0x91), RGB(0x2e, 0x3f, 0x3a) };

static struct {
    Theme theme;
    int   dpi;
    HFONT strong, plain, glyphs, glyphs_small;
    Row   rows[MAX_DEVICES + 8];
    int   count;
    bool  shaped;
} g_menu;

static int px(int n) { return MulDiv(n, g_menu.dpi, 96); }

static HFONT font(int size, int weight, const wchar_t *face) {
    return CreateFontW(-px(size), 0, 0, 0, weight, 0, 0, 0, DEFAULT_CHARSET, 0, 0, CLEARTYPE_QUALITY, 0, face);
}

static int CALLBACK font_seen(const LOGFONTW *f, const TEXTMETRICW *m, DWORD type, LPARAM seen) {
    (void)f; (void)m; (void)type;
    *(bool *)seen = true;
    return 0;
}

// Windows 11 has Fluent icons, Windows 10 the older set with the same codes.
static const wchar_t *glyph_face(void) {
    bool seen = false;
    LOGFONTW f = { .lfCharSet = DEFAULT_CHARSET, .lfFaceName = L"Segoe Fluent Icons" };
    HDC dc = GetDC(NULL);
    EnumFontFamiliesExW(dc, &f, font_seen, (LPARAM)&seen, 0);
    ReleaseDC(NULL, dc);
    return seen ? L"Segoe Fluent Icons" : L"Segoe MDL2 Assets";
}

static void fill(HDC dc, RECT r, COLORREF color) {
    HBRUSH b = CreateSolidBrush(color);
    FillRect(dc, &r, b);
    DeleteObject(b);
}

// A filled box with smooth corners on top of `under`.
static void fill_round(HDC dc, RECT r, int radius, COLORREF color, COLORREF under) {
    fill(dc, r, color);
    for (int y = 0; y < radius; y++) {
        for (int x = 0; x < radius; x++) {
            int in = 0;
            for (int k = 0; k < 16; k++) {
                int dx = 8 * radius - (8 * x + 1 + 2 * (k % 4)), dy = 8 * radius - (8 * y + 1 + 2 * (k / 4));
                if (dx * dx + dy * dy <= 64 * radius * radius) in++;
            }
            if (in == 16) continue;
            COLORREF c = RGB((GetRValue(color) * in + GetRValue(under) * (16 - in)) / 16, (GetGValue(color) * in + GetGValue(under) * (16 - in)) / 16,
                             (GetBValue(color) * in + GetBValue(under) * (16 - in)) / 16);
            SetPixelV(dc, r.left + x, r.top + y, c);
            SetPixelV(dc, r.right - 1 - x, r.top + y, c);
            SetPixelV(dc, r.left + x, r.bottom - 1 - y, c);
            SetPixelV(dc, r.right - 1 - x, r.bottom - 1 - y, c);
        }
    }
}

static void text(HDC dc, HFONT f, COLORREF color, const wchar_t *s, RECT r, UINT how) {
    SelectObject(dc, f);
    SetTextColor(dc, color);
    DrawTextW(dc, s, -1, &r, how | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS);
}

static int text_width(HDC dc, HFONT f, const wchar_t *s) {
    SIZE z = { 0 };
    SelectObject(dc, f);
    GetTextExtentPoint32W(dc, s, lstrlenW(s), &z);
    return z.cx;
}

static wchar_t battery_glyph(const Device *d) {
    int step = (d->battery + 5) / 10;
    if (d->charging) return step >= 10 ? 0xea93 : step == 9 ? 0xe83e : (wchar_t)(0xe85a + step);
    return step >= 10 ? 0xe83f : (wchar_t)(0xe850 + step);
}

static void measure_row(MEASUREITEMSTRUCT *m) {
    const Row *row = (const Row *)m->itemData;
    HDC dc = GetDC(NULL);
    HGDIOBJ old = SelectObject(dc, g_menu.plain);
    int wide = px(220);
    if (row->kind == ROW_DEVICE) {
        int name = text_width(dc, g_menu.strong, row->device->name), detail = text_width(dc, g_menu.plain, row->device->detail);
        wide = px(62) + max(name, detail) + px(row->device->battery >= 0 ? 84 : 20);
    } else if (row->kind != ROW_LINE) {
        wide = px(62) + text_width(dc, g_menu.plain, row->text) + px(20);
    }
    SelectObject(dc, old);
    ReleaseDC(NULL, dc);
    // Windows adds the room of a check mark.
    m->itemWidth = (UINT)max(px(250), min(wide, px(440))) - GetSystemMetrics(SM_CXMENUCHECK);
    m->itemHeight = (UINT)px(row->kind == ROW_DEVICE ? 54 : row->kind == ROW_LINE ? 9 : 34);
}

// Gives the window of the menu its shape. Found by its class: with menu animations on, Windows first draws the rows
// into memory, so their drawing surface does not tell the window until the pointer moves over them.
static BOOL CALLBACK shape_menu(HWND h, LPARAM unused) {
    (void)unused;
    if (GetClassWord(h, GCW_ATOM) != 0x8000) return TRUE;
    // Windows 11 only: round corners and an outline that fits. Older versions refuse and keep theirs.
    DWORD round = 2;
    DwmSetWindowAttribute(h, 33, &round, sizeof round);
    DwmSetWindowAttribute(h, 34, &g_menu.theme.edge, sizeof g_menu.theme.edge);
    g_menu.shaped = true;
    return FALSE;
}

static void draw_row(const DRAWITEMSTRUCT *d) {
    const Row *row = (const Row *)d->itemData;
    const Theme *t = &g_menu.theme;
    HDC dc = d->hDC;
    int saved = SaveDC(dc);
    SetBkMode(dc, TRANSPARENT);
    if (!g_menu.shaped) EnumThreadWindows(GetCurrentThreadId(), shape_menu, 0);
    RECT r = d->rcItem;
    fill(dc, r, t->paper);
    if (row->kind == ROW_LINE) {
        RECT line = { r.left + px(12), (r.top + r.bottom) / 2, r.right - px(12), (r.top + r.bottom) / 2 + 1 };
        fill(dc, line, t->edge);
        RestoreDC(dc, saved);
        return;
    }
    COLORREF under = t->paper;
    if ((d->itemState & ODS_SELECTED) && row->kind != ROW_NOTE) {
        RECT box = { r.left + px(4), r.top + px(1), r.right - px(4), r.bottom - px(1) };
        under = t->hover;
        fill_round(dc, box, px(6), under, t->paper);
    }
    wchar_t glyph[2] = { row->glyph, 0 };
    if (row->kind != ROW_DEVICE) {
        text(dc, g_menu.glyphs_small, t->sub, glyph, (RECT){ r.left + px(12), r.top, r.left + px(48), r.bottom }, DT_CENTER);
        text(dc, g_menu.plain, row->kind == ROW_NOTE ? t->sub : t->ink, row->text, (RECT){ r.left + px(58), r.top, r.right - px(12), r.bottom }, DT_LEFT);
        RestoreDC(dc, saved);
        return;
    }
    const Device *v = row->device;
    int mid = (r.top + r.bottom) / 2;
    RECT tile = { r.left + px(12), mid - px(18), r.left + px(48), mid + px(18) };
    fill_round(dc, tile, px(8), v->selected ? t->pale : under == t->hover ? t->paper : t->soft, under);
    text(dc, g_menu.glyphs, !v->online ? t->sub : v->selected ? t->accent : t->ink, glyph, tile, DT_CENTER);
    int right = r.right - px(16);
    if (v->battery >= 0) {
        COLORREF tint = !v->online ? t->sub : v->battery <= 20 && !v->charging ? t->danger : t->charge;
        wchar_t level[8];
        wsprintfW(level, L"%d%%", v->battery);
        wchar_t cell[2] = { battery_glyph(v), 0 };
        text(dc, g_menu.glyphs, tint, cell, (RECT){ right - px(20), r.top, right, r.bottom }, DT_RIGHT);
        text(dc, g_menu.plain, tint, level, (RECT){ right - px(66), r.top, right - px(25), r.bottom }, DT_RIGHT);
        right -= px(70);
    }
    text(dc, g_menu.strong, v->online ? t->ink : t->sub, v->name, (RECT){ r.left + px(58), mid - px(19), right, mid }, DT_LEFT);
    text(dc, g_menu.plain, t->sub, v->detail, (RECT){ r.left + px(58), mid, right, mid + px(18) }, DT_LEFT);
    RestoreDC(dc, saved);
}

static void add_row(HMENU menu, RowKind kind, UINT id, wchar_t glyph, const wchar_t *label, const Device *device) {
    if (g_menu.count >= (int)ARRAYSIZE(g_menu.rows)) return;
    Row *row = &g_menu.rows[g_menu.count++];
    *row = (Row){ .kind = kind, .glyph = glyph, .device = device };
    lstrcpynW(row->text, label, ARRAYSIZE(row->text));
    row->spoken = (MSAAMENUINFO){ .dwMSAASignature = MSAA_MENU_SIG, .cchWText = (DWORD)lstrlenW(row->text), .pszWText = row->text };
    bool off = kind == ROW_NOTE || kind == ROW_LINE;
    AppendMenuW(menu, MF_OWNERDRAW | (kind == ROW_LINE ? MF_SEPARATOR : 0) | (off ? MF_DISABLED : 0), id, (const wchar_t *)row);
}

// A device takes the upper bits; only the last one chosen counts.
static void choose_device(int number) { g_tray.actions = (g_tray.actions & ~0xff00ull) | ((uint64_t)(number + 1) << 8); }

static void add_device(HMENU menu, int i) {
    const Device *d = &g_tray.devices[i];
    wchar_t spoken[MAX_LABEL * 2 + 16];
    if (d->battery >= 0) wsprintfW(spoken, L"%s, %s, %d%%", d->name, d->detail, d->battery);
    else wsprintfW(spoken, L"%s, %s", d->name, d->detail);
    add_row(menu, ROW_DEVICE, ACT_DEVICE + (UINT)d->number, d->keyboard ? 0xe765 : 0xe962, spoken, d);
}

// Takes a device from the taskbar or brings it back.
static void pin_device(int number) { g_tray.actions = (g_tray.actions & 0xffff) | ACT_PIN | (uint64_t)number << 16; }

// The menu of the app, or that of the device on the taskbar with this number.
static void show_menu(POINT at, int number) {
    int device = -1;
    for (int i = 0; i < g_tray.device_count; i++) if (g_tray.devices[i].number == number) device = i;
    if (number >= 0 && device < 0) return;  // Gone since it was drawn.
    HMENU menu = CreatePopupMenu();
    if (!menu) return;
    // Moved to the screen of the icon, the window knows its scale.
    SetWindowPos(g_tray.hwnd, NULL, at.x, at.y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
    g_menu.dpi = (int)GetDpiForWindow(g_tray.hwnd);
    if (g_menu.dpi < 96) g_menu.dpi = 96;
    g_menu.theme = g_tray.labels[LABEL_THEME][0] == '1' ? DARK : LIGHT;
    g_menu.shaped = false;
    g_menu.count = 0;
    const wchar_t *face = glyph_face();
    g_menu.strong = font(14, FW_SEMIBOLD, L"Segoe UI");
    g_menu.plain = font(12, FW_NORMAL, L"Segoe UI");
    g_menu.glyphs = font(18, FW_NORMAL, face);
    g_menu.glyphs_small = font(15, FW_NORMAL, face);
    HBRUSH paper = CreateSolidBrush(g_menu.theme.paper);
    MENUINFO info = { .cbSize = sizeof info, .fMask = MIM_BACKGROUND | MIM_STYLE, .dwStyle = MNS_NOCHECK, .hbrBack = paper };
    SetMenuInfo(menu, &info);

    if (device >= 0) {
        add_device(menu, device);
        add_row(menu, ROW_LINE, 0, 0, L"", NULL);
        add_row(menu, ROW_ACTION, ACT_UNPIN, 0xe77a, g_tray.labels[LABEL_UNPIN], NULL);
    } else {
        for (int i = 0; i < g_tray.device_count; i++) add_device(menu, i);
        if (g_tray.device_count == 0) add_row(menu, ROW_NOTE, 0, 0xe88e, g_tray.labels[LABEL_EMPTY], NULL);
        add_row(menu, ROW_LINE, 0, 0, L"", NULL);
        add_row(menu, ROW_ACTION, ACT_OPEN, 0xe8a7, g_tray.labels[LABEL_OPEN], NULL);
        add_row(menu, ROW_ACTION, ACT_RESCAN, 0xe72c, g_tray.labels[LABEL_RESCAN], NULL);
        add_row(menu, ROW_ACTION, ACT_SETTINGS, 0xe713, g_tray.labels[LABEL_SETTINGS], NULL);
        add_row(menu, ROW_LINE, 0, 0, L"", NULL);
        add_row(menu, ROW_ACTION, ACT_QUIT, 0xe7e8, g_tray.labels[LABEL_QUIT], NULL);
    }

    // Without the foreground the menu would stay open after a click elsewhere.
    SetForegroundWindow(g_tray.hwnd);
    UINT side = GetSystemMetrics(SM_MENUDROPALIGNMENT) ? TPM_RIGHTALIGN : TPM_LEFTALIGN;
    int chosen = TrackPopupMenuEx(menu, side | TPM_BOTTOMALIGN | TPM_RIGHTBUTTON | TPM_RETURNCMD | TPM_NONOTIFY, at.x, at.y, g_tray.hwnd, NULL);
    PostMessageW(g_tray.hwnd, WM_NULL, 0, 0);
    DestroyMenu(menu);
    DeleteObject(paper);
    HFONT fonts[] = { g_menu.strong, g_menu.plain, g_menu.glyphs, g_menu.glyphs_small };
    for (int i = 0; i < 4; i++) DeleteObject(fonts[i]);
    if (chosen == ACT_UNPIN) pin_device(number);
    else if (chosen >= ACT_DEVICE) choose_device(chosen - ACT_DEVICE);
    else if (chosen > 0) g_tray.actions |= (uint64_t)chosen;
}

static LRESULT CALLBACK tray_proc(HWND h, UINT msg, WPARAM wp, LPARAM lp) {
    if (msg == WM_TRAY) {
        POINT at = { GET_X_LPARAM(wp), GET_Y_LPARAM(wp) };
        switch (LOWORD(lp)) {
            case NIN_SELECT:
            case NIN_KEYSELECT:
            case NIN_BALLOONUSERCLICK: g_tray.actions |= ACT_OPEN; break;
            case WM_CONTEXTMENU: show_menu(at, -1); break;
            default: break;
        }
        return 0;
    }
    if (msg == WM_STRIP) {
        if (LOWORD(lp) == WM_LBUTTONUP) choose_device(HIWORD(lp));
        else if (LOWORD(lp) == WM_MOVE || LOWORD(lp) == STRIP_AFTER) g_tray.actions = (g_tray.actions & 0xffff) | (HIBYTE(HIWORD(lp)) == STRIP_PIN ? ACT_PIN : LOWORD(lp) == STRIP_AFTER ? ACT_MOVE | ACT_AFTER : ACT_MOVE) | (uint64_t)HIWORD(lp) << 16;
        else if (LOWORD(lp) == WM_COMMAND) g_tray.actions |= HIWORD(lp) == PANEL_OPEN ? ACT_OPEN : HIWORD(lp) == PANEL_RESCAN ? ACT_RESCAN : ACT_SETTINGS;
        else show_menu((POINT){ GET_X_LPARAM(wp), GET_Y_LPARAM(wp) }, HIWORD(lp) - 1);
        return 0;
    }
    if (msg == WM_MEASUREITEM && wp == 0) {
        measure_row((MEASUREITEMSTRUCT *)lp);
        return TRUE;
    }
    if (msg == WM_DRAWITEM && wp == 0) {
        draw_row((const DRAWITEMSTRUCT *)lp);
        return TRUE;
    }
    // Explorer restarted and lost every icon.
    if (g_tray.taskbar_created && msg == g_tray.taskbar_created) {
        add_icon();
        return 0;
    }
    return DefWindowProcW(h, msg, wp, lp);
}

// UTF-8 text of `len` bytes without a terminator.
static void widen(const uint8_t *text, uint64_t len, wchar_t *out, int cap) {
    int n = len ? MultiByteToWideChar(CP_UTF8, 0, (const char *)text, (int)len, NULL, 0) : 0;
    out[0] = 0;
    if (n <= 0) return;
    wchar_t *all = HeapAlloc(GetProcessHeap(), 0, ((size_t)n + 1) * sizeof *all);
    if (!all) return;
    MultiByteToWideChar(CP_UTF8, 0, (const char *)text, (int)len, all, n);
    all[n] = 0;
    lstrcpynW(out, all, cap);
    HeapFree(GetProcessHeap(), 0, all);
}

static bool make_window(void) {
    if (g_tray.hwnd) return true;
    WNDCLASSW c = { .lpfnWndProc = tray_proc, .hInstance = GetModuleHandleW(NULL), .lpszClassName = L"GearAppTray" };
    RegisterClassW(&c);
    // A top-level window, never shown: message-only windows miss the TaskbarCreated broadcast.
    g_tray.hwnd = CreateWindowExW(WS_EX_TOOLWINDOW, c.lpszClassName, L"GearApp", WS_POPUP, 0, 0, 0, 0, NULL, NULL, c.hInstance, NULL);
    if (!g_tray.hwnd) return false;
    g_tray.taskbar_created = RegisterWindowMessageW(L"TaskbarCreated");
    ChangeWindowMessageFilterEx(g_tray.hwnd, g_tray.taskbar_created, MSGFLT_ALLOW, NULL);
    g_tray.icon = make_icon();
    return true;
}

// The part of a line up to the next tab, moving `from` behind it.
static void field(const uint8_t *text, uint64_t *from, uint64_t end, wchar_t *out) {
    uint64_t to = *from;
    while (to < end && text[to] != '\t') to++;
    widen(text + *from, to - *from, out, MAX_LABEL);
    *from = to < end ? to + 1 : end;
}

static int whole(const wchar_t *s) {
    int n = 0;
    while (*s >= '0' && *s <= '9' && n < 1000) n = n * 10 + (*s++ - '0');
    return n;
}

static void update_strip(void) {
    int shown = whole(g_tray.labels[LABEL_STRIP]);
    StripItem items[STRIP_MAX];
    ZeroMemory(items, sizeof items);
    int count = 0;
    for (int i = 0; (shown & 1) && i < g_tray.device_count && count < STRIP_MAX; i++) {
        const Device *d = &g_tray.devices[i];
        StripItem *s = &items[count++];
        s->keyboard = d->keyboard;
        s->online = d->online;
        s->charging = d->charging;
        s->hidden = d->hidden;
        s->battery = d->battery;
        s->device = d->number;
        lstrcpynW(s->name, d->name, ARRAYSIZE(s->name));
        lstrcpynW(s->detail, d->detail, ARRAYSIZE(s->detail));
    }
    StripText text;
    ZeroMemory(&text, sizeof text);
    lstrcpynW(text.open, g_tray.labels[LABEL_OPEN], ARRAYSIZE(text.open));
    lstrcpynW(text.rescan, g_tray.labels[LABEL_RESCAN_SHORT], ARRAYSIZE(text.rescan));
    lstrcpynW(text.settings, g_tray.labels[LABEL_SETTINGS], ARRAYSIZE(text.settings));
    lstrcpynW(text.more, g_tray.labels[LABEL_MORE], ARRAYSIZE(text.more));
    strip_show(items, count, &text, shown & 2 ? STRIP_LEFT : STRIP_RIGHT, g_tray.hwnd, WM_STRIP);
}

// `text` holds one entry per line: theme (0 light, 1 dark), tooltip (its lines end with a carriage
// return), the labels Open, Rescan, Settings and Quit, the note without devices, whether the taskbar
// shows the batteries (1, and 2 more on its left side), a short Rescan, the name of the "more" button and the labels Unpin, Hidden, Hide and Show, the last three for macOS. Each further line is a device: kind (m or k), flags (1 selected, 2 awake, 4 charging, 8 only in the panel), battery or nothing, name,
// details and its number, with tabs in between. Creates the icon when there is none. Returns whether it is there; at login the
// taskbar may need a moment, so call again.
int32_t gearapp_tray_update(const uint8_t *text, uint64_t len) {
    if (!make_window()) return 0;
    bool changed = false;
    uint64_t from = 0;
    int devices = 0;
    for (int i = 0; from < len || i < LABELS; i++) {
        uint64_t to = from;
        while (to < len && text[to] != '\n') to++;
        wchar_t part[MAX_LABEL];
        if (i < LABELS) {
            widen(text + from, to - from, part, MAX_LABEL);
            if (i == LABEL_TIP) for (wchar_t *c = part; *c; c++) if (*c == '\r') *c = '\n';
            if (lstrcmpW(part, g_tray.labels[i]) != 0) {
                lstrcpyW(g_tray.labels[i], part);
                if (i == LABEL_TIP) changed = true;
            }
        } else if (devices < MAX_DEVICES) {
            Device *d = &g_tray.devices[devices++];
            field(text, &from, to, part);
            d->keyboard = part[0] == 'k';
            field(text, &from, to, part);
            int flags = whole(part);
            d->selected = flags & 1;
            d->online = flags & 2;
            d->charging = flags & 4;
            d->hidden = flags & 8;
            field(text, &from, to, part);
            d->battery = part[0] ? min(whole(part), 100) : -1;
            field(text, &from, to, d->name);
            field(text, &from, to, d->detail);
            field(text, &from, to, part);
            d->number = whole(part);
        }
        from = to < len ? to + 1 : len;
    }
    g_tray.device_count = devices;
    update_strip();
    if (!g_tray.shown) {
        ULONGLONG now = GetTickCount64();
        if (now >= g_tray.retry_at) {
            g_tray.retry_at = now + RETRY_MS;
            add_icon();
        }
    } else if (changed) {
        NOTIFYICONDATAW n = icon_data();
        Shell_NotifyIconW(NIM_MODIFY, &n);
    }
    return g_tray.shown ? 1 : 0;
}

// What was chosen since the last call: 1 open, 2 rescan, 4 quit, 8 settings, added up, and 256 times
// the number of the chosen device plus 1. Bit 32 stands for a device dragged to another place: the one with the number in
// bits 16 to 23 to before that in bits 24 to 31, or with bit 34 behind it. Bit 33: the first of them is hidden or comes back.
uint64_t gearapp_tray_take(void) {
    uint64_t a = g_tray.actions;
    g_tray.actions = 0;
    return a;
}

int32_t gearapp_tray_notify(const uint8_t *title, uint64_t title_len, const uint8_t *body, uint64_t body_len) {
    if (!g_tray.shown) return 0;
    NOTIFYICONDATAW n = icon_data();
    n.uFlags |= NIF_INFO;
    // Takes away the last one, which Windows would otherwise show to the end before this one.
    Shell_NotifyIconW(NIM_MODIFY, &n);
    n.dwInfoFlags = NIIF_USER | NIIF_LARGE_ICON | NIIF_RESPECT_QUIET_TIME;
    n.hBalloonIcon = g_tray.icon;
    widen(title, title_len, n.szInfoTitle, ARRAYSIZE(n.szInfoTitle));
    widen(body, body_len, n.szInfo, ARRAYSIZE(n.szInfo));
    return Shell_NotifyIconW(NIM_MODIFY, &n) ? 1 : 0;
}

void gearapp_tray_remove(void) {
    strip_close();
    if (g_tray.shown) {
        NOTIFYICONDATAW n = icon_data();
        Shell_NotifyIconW(NIM_DELETE, &n);
    }
    if (g_tray.hwnd) DestroyWindow(g_tray.hwnd);
    if (g_tray.icon) DestroyIcon(g_tray.icon);
    g_tray = (Tray){ 0 };
}

// Windows keeps only the pages the hidden app still touches.
void gearapp_tray_rest(void) { SetProcessWorkingSetSize(GetCurrentProcess(), (SIZE_T)-1, (SIZE_T)-1); }
