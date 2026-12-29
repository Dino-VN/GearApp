// The stage of the first start: a small window in the middle of the screen that grows over all of it, what lies behind it,
// and where on the taskbar the things are that it explains.
#include <windows.h>
#include <shellapi.h>
#include <stdbool.h>
#include <stdint.h>
#include "strip.h"

#define TITLE L"GearApp intro"

static HWND g_front;  // The window in front when the stage opened.
static bool g_had;    // Whether the stage was in front since.

static BOOL CALLBACK find_stage(HWND h, LPARAM out) {
    wchar_t title[32];
    if (GetWindowTextW(h, title, ARRAYSIZE(title)) && lstrcmpW(title, TITLE) == 0) {
        *(HWND *)out = h;
        return FALSE;
    }
    return TRUE;
}

static MONITORINFO main_screen(void) {
    MONITORINFO m = { .cbSize = sizeof m };
    GetMonitorInfoW(MonitorFromPoint((POINT){ 0, 0 }, MONITOR_DEFAULTTOPRIMARY), &m);
    return m;
}

// Three box blurs are close to a round one.
static void blur(float *a, float *b, int w, int h, int reach) {
    for (int pass = 0; pass < 6; pass++) {
        for (int y = 0; y < h; y++) {
            for (int x = 0; x < w; x++) {
                float sum[3] = { 0 };
                for (int k = -reach; k <= reach; k++) {
                    int sx = pass & 1 ? x : min(max(x + k, 0), w - 1), sy = pass & 1 ? min(max(y + k, 0), h - 1) : y;
                    for (int c = 0; c < 3; c++) sum[c] += a[(sy * w + sx) * 3 + c];
                }
                for (int c = 0; c < 3; c++) b[(y * w + x) * 3 + c] = sum[c] / (float)(2 * reach + 1);
            }
        }
        float *t = a;
        a = b;
        b = t;
    }
}

// Fills `out` with a blurred picture of what the stage will cover, w x h pixels of red, green, blue, alpha; it stays in
// memory. `info` gets the size of the stage, the scale in percent and whether Windows shows animations. Returns 1,
// 2 without a picture, or 0 when nothing is known.
int32_t gearapp_intro_desk(uint8_t *out, uint64_t len, int32_t *info, uint64_t info_len, uint64_t w, uint64_t h) {
    if (len < w * h * 4 || info_len < 4) return 0;
    RECT s = main_screen().rcMonitor;
    int wide = s.right - s.left, high = s.bottom - s.top;
    if (wide <= 0 || high <= 0) return 0;
    BOOL moving = TRUE;
    SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, &moving, 0);
    HDC screen = GetDC(NULL), dc = CreateCompatibleDC(screen);
    int32_t got[] = { wide, high, MulDiv(GetDpiForSystem(), 100, 96), moving != 0 };
    CopyMemory(info, got, sizeof got);
    BITMAPINFO b = { .bmiHeader = { .biSize = sizeof b.bmiHeader, .biWidth = (LONG)w, .biHeight = -(LONG)h, .biPlanes = 1, .biBitCount = 32 } };
    uint8_t *px = NULL;
    HBITMAP map = CreateDIBSection(NULL, &b, DIB_RGB_COLORS, (void **)&px, NULL, 0);
    size_t count = (size_t)(w * h);
    float *a = HeapAlloc(GetProcessHeap(), 0, count * 6 * sizeof *a);
    int32_t ok = 2;
    if (map && a) {
        HGDIOBJ old = SelectObject(dc, map);
        SetStretchBltMode(dc, HALFTONE);
        SetBrushOrgEx(dc, 0, 0, NULL);
        if (StretchBlt(dc, 0, 0, (int)w, (int)h, screen, s.left, s.top, wide, high, SRCCOPY)) {
            GdiFlush();
            for (size_t i = 0; i < count; i++) for (int c = 0; c < 3; c++) a[i * 3 + c] = px[i * 4 + 2 - c];
            blur(a, a + count * 3, (int)w, (int)h, 4);
            for (size_t i = 0; i < count; i++) {
                for (int c = 0; c < 3; c++) out[i * 4 + c] = (uint8_t)a[i * 3 + c];
                out[i * 4 + 3] = 255;
            }
            ok = 1;
        }
        SelectObject(dc, old);
    }
    if (a) HeapFree(GetProcessHeap(), 0, a);
    if (map) DeleteObject(map);
    DeleteDC(dc);
    ReleaseDC(NULL, screen);
    return ok;
}

// Puts the window in the middle of the screen, w x h pixels, or over all of it when these are 0, and gives it the keyboard.
// Returns 1 when it is there.
int32_t gearapp_intro_place(int32_t w, int32_t h0) {
    HWND h = NULL;
    EnumThreadWindows(GetCurrentThreadId(), find_stage, (LPARAM)&h);
    if (!h) return 0;
    // Blood makes such windows ignore the keyboard; here a click must be able to bring it.
    SetWindowLongPtrW(h, GWL_EXSTYLE, GetWindowLongPtrW(h, GWL_EXSTYLE) & ~(LONG_PTR)WS_EX_NOACTIVATE);
    // Else the taskbar takes it for a full screen app and goes below all other windows.
    SetPropW(h, L"NonRudeHWND", (HANDLE)TRUE);
    MONITORINFO m = main_screen();
    RECT s = m.rcMonitor;
    if (w > 0 && h0 > 0) {
        s.left = (m.rcWork.left + m.rcWork.right - w) / 2;
        s.top = (m.rcWork.top + m.rcWork.bottom - h0) / 2;
        s.right = s.left + w;
        s.bottom = s.top + h0;
    }
    SetWindowPos(h, HWND_TOPMOST, s.left, s.top, s.right - s.left, s.bottom - s.top, SWP_SHOWWINDOW | SWP_NOACTIVATE);
    g_front = GetForegroundWindow();
    g_had = false;
    SetForegroundWindow(h);
    return 1;
}

static HWND own_window(const wchar_t *name) {
    DWORD process = 0;
    for (HWND h = NULL; (h = FindWindowExW(NULL, h, name, NULL));) {
        GetWindowThreadProcessId(h, &process);
        if (process == GetCurrentProcessId()) return h;
    }
    return NULL;
}

// Where something is on the main screen, in pixels from its upper left corner: 1 the battery strip, or its place while there
// is none, 2 the icon in the notification area, or the arrow that hides it, 3 the screen without the taskbar. Returns
// 0 when it is not there.
int32_t gearapp_intro_spot(int32_t what, int32_t *out, uint64_t len) {
    if (len < 4) return 0;
    MONITORINFO m = main_screen();
    RECT r = m.rcWork;
    if (what == 1) {
        HWND strip = own_window(L"GearAppStrip");
        if (!strip || !IsWindowVisible(strip) || !GetWindowRect(strip, &r) || max(r.right - r.left, r.bottom - r.top) < 8) {
            if (!strip_place(MulDiv(200, (int)GetDpiForSystem(), 96), &r)) return 0;
        }
    } else if (what == 2) {
        NOTIFYICONIDENTIFIER id = { .cbSize = sizeof id, .hWnd = own_window(L"GearAppTray"), .uID = 1 };
        if (!id.hWnd || FAILED(Shell_NotifyIconGetRect(&id, &r)) || r.right <= r.left) return 0;
    }
    int32_t got[] = { r.left - m.rcMonitor.left, r.top - m.rcMonitor.top, r.right - r.left, r.bottom - r.top };
    CopyMemory(out, got, sizeof got);
    return 1;
}

// Whether the user went on to another app. The stage lies over everything and must not stand in the way.
int32_t gearapp_intro_left(void) {
    HWND now = GetForegroundWindow();
    DWORD process = 0;
    GetWindowThreadProcessId(now, &process);
    if (process == GetCurrentProcessId()) {
        g_had = true;
        return 0;
    }
    return now && (g_had || now != g_front);
}

// The keys held down while the stage is in front, a bit per HID code. Nothing is kept.
void gearapp_intro_keys(uint8_t *down, uint64_t len) {
    // Set 1 scan codes from 0 to 0x58, and those with the prefix 0xe0.
    static const uint8_t PLAIN[] = {
        0, 0x29, 0x1e, 0x1f, 0x20, 0x21, 0x22, 0x23, 0x24, 0x25, 0x26, 0x27, 0x2d, 0x2e, 0x2a, 0x2b, 0x14, 0x1a, 0x08, 0x15, 0x17, 0x1c, 0x18, 0x0c, 0x12, 0x13,
        0x2f, 0x30, 0x28, 0xe0, 0x04, 0x16, 0x07, 0x09, 0x0a, 0x0b, 0x0d, 0x0e, 0x0f, 0x33, 0x34, 0x35, 0xe1, 0x31, 0x1d, 0x1b, 0x06, 0x19, 0x05, 0x11, 0x10, 0x36,
        0x37, 0x38, 0xe5, 0x55, 0xe2, 0x2c, 0x39, 0x3a, 0x3b, 0x3c, 0x3d, 0x3e, 0x3f, 0x40, 0x41, 0x42, 0x43, 0x53, 0x47, 0x5f, 0x60, 0x61, 0x56, 0x5c, 0x5d, 0x5e,
        0x57, 0x59, 0x5a, 0x5b, 0x62, 0x63, 0, 0, 0x64, 0x44, 0x45,
    };
    static const uint8_t EXTENDED[][2] = {
        { 0x1c, 0x58 }, { 0x1d, 0xe4 }, { 0x35, 0x54 }, { 0x38, 0xe6 }, { 0x47, 0x4a }, { 0x48, 0x52 }, { 0x49, 0x4b }, { 0x4b, 0x50 }, { 0x4d, 0x4f },
        { 0x4f, 0x4d }, { 0x50, 0x51 }, { 0x51, 0x4e }, { 0x52, 0x49 }, { 0x53, 0x4c }, { 0x5b, 0xe3 }, { 0x5c, 0xe7 }, { 0x5d, 0x65 },
    };
    DWORD process = 0;
    GetWindowThreadProcessId(GetForegroundWindow(), &process);
    if (len < 32 || process != GetCurrentProcessId()) return;
    for (UINT vk = 8; vk < 255; vk++) {
        // Shift, Ctrl and Alt come again with their side.
        if ((vk >= VK_SHIFT && vk <= VK_MENU) || !(GetAsyncKeyState((int)vk) & 0x8000)) continue;
        UINT scan = MapVirtualKeyW(vk, MAPVK_VK_TO_VSC_EX), code = 0;
        if (scan >> 8 == 0xe0) {
            for (size_t i = 0; i < ARRAYSIZE(EXTENDED); i++) if (EXTENDED[i][0] == (scan & 0xff)) code = EXTENDED[i][1];
        } else if (scan < ARRAYSIZE(PLAIN)) {
            code = PLAIN[scan];
        }
        if (code) down[code / 8] |= (uint8_t)(1 << code % 8);
    }
}
