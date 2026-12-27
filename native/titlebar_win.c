// Custom title bar for Windows: the app's own header replaces the native caption.
//
// Blood's ui package always opens a WS_OVERLAPPEDWINDOW window. This subclass gives the caption's
// strip to the client area and leaves the rest of the frame alone, so the shadow, rounded corners,
// resize borders, Aero Snap and the Windows 11 snap layouts keep working.
#include <windows.h>
#include <commctrl.h>
#include <windowsx.h>
#include <stdbool.h>
#include <stdint.h>

// Without this Windows opens a console next to the window, also at every login.
#pragma comment(linker, "/SUBSYSTEM:WINDOWS /ENTRY:mainCRTStartup")

#define SUBCLASS_ID 0x47454152u

typedef struct {
    HWND  hwnd;
    int   max_left, max_right, header_h; // the maximise button, in 96 dpi units from the right and top
    bool  over_max;
} TitleBar;

static TitleBar g_bar;

// The two side buttons, which the ui package leaves out. The window and its reader share one thread.
#define SIDE_ROOM 64u
static uint64_t g_side[SIDE_ROOM];
static uint32_t g_side_in, g_side_out;

static void side_event(WPARAM wp, bool down) {
    LARGE_INTEGER now, per;
    QueryPerformanceCounter(&now);
    QueryPerformanceFrequency(&per);
    uint64_t t = (uint64_t)now.QuadPart, f = (uint64_t)per.QuadPart;
    uint64_t ns = t / f * 1000000000u + t % f * 1000000000u / f;
    if (g_side_in - g_side_out == SIDE_ROOM) g_side_out++;
    g_side[g_side_in++ % SIDE_ROOM] = ns << 3 | (down ? 4u : 0u) | (GET_XBUTTON_WPARAM(wp) == XBUTTON2 ? 2u : 1u);
}

// The oldest press or release not taken yet, 0 for none: 1 back or 2 forward, 4 for a press, then the time in ns.
uint64_t gearapp_side_take(void) { return g_side_in == g_side_out ? 0 : g_side[g_side_out++ % SIDE_ROOM]; }

static int scaled(HWND h, int v) { return MulDiv(v, (int)GetDpiForWindow(h), 96); }

static int frame_y(HWND h) {
    UINT dpi = GetDpiForWindow(h);
    return GetSystemMetricsForDpi(SM_CYSIZEFRAME, dpi) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi);
}

// Full screen drops the caption style; the window then has no frame to change.
static bool framed(HWND h) { return (GetWindowLongPtrW(h, GWL_STYLE) & WS_CAPTION) == WS_CAPTION; }

// Height of the native caption, without the resize border above it.
static int caption_h(HWND h) {
    RECT r = { 0, 0, 0, 0 };
    AdjustWindowRectExForDpi(&r, (DWORD)GetWindowLongPtrW(h, GWL_STYLE), FALSE,
                             (DWORD)GetWindowLongPtrW(h, GWL_EXSTYLE), GetDpiForWindow(h));
    return -r.top;
}

static bool on_max_button(HWND h, POINT screen) {
    POINT p = screen;
    RECT c;
    if (!ScreenToClient(h, &p) || !GetClientRect(h, &c)) return false;
    return p.y >= 0 && p.y < scaled(h, g_bar.header_h) &&
           p.x >= c.right - scaled(h, g_bar.max_left) && p.x < c.right - scaled(h, g_bar.max_right);
}

static LPARAM to_client(HWND h, LPARAM screen) {
    POINT p = { GET_X_LPARAM(screen), GET_Y_LPARAM(screen) };
    ScreenToClient(h, &p);
    return MAKELPARAM(p.x, p.y);
}

static LRESULT CALLBACK title_proc(HWND h, UINT msg, WPARAM wp, LPARAM lp, UINT_PTR id, DWORD_PTR ref) {
    (void)ref;
    switch (msg) {
        case WM_NCCALCSIZE: {
            if (!wp || !framed(h)) break;
            NCCALCSIZE_PARAMS *n = (NCCALCSIZE_PARAMS *)lp;
            LONG top = n->rgrc[0].top;
            LRESULT r = DefSubclassProc(h, msg, wp, lp);
            // A maximised window hangs over the screen edge by its frame.
            n->rgrc[0].top = top + (IsZoomed(h) ? frame_y(h) : 0);
            return r;
        }
        case WM_GETMINMAXINFO: {
            LRESULT r = DefSubclassProc(h, msg, wp, lp);
            MINMAXINFO *m = (MINMAXINFO *)lp;
            // The ui package adds the native caption to the minimum height.
            if (framed(h) && m->ptMinTrackSize.y > caption_h(h) * 2) m->ptMinTrackSize.y -= caption_h(h);
            return r;
        }
        case WM_NCHITTEST: {
            if (!framed(h)) break;
            LRESULT hit = DefSubclassProc(h, msg, wp, lp);
            if (hit != HTCLIENT && hit != HTCAPTION && hit != HTMINBUTTON && hit != HTMAXBUTTON &&
                hit != HTCLOSE && hit != HTSYSMENU && hit != HTTOP) return hit;
            POINT s = { GET_X_LPARAM(lp), GET_Y_LPARAM(lp) };
            RECT w;
            GetWindowRect(h, &w);
            if (!IsZoomed(h) && s.y < w.top + frame_y(h) / 2 + 1) {
                int corner = frame_y(h) * 2;
                if (s.x < w.left + corner) return HTTOPLEFT;
                if (s.x >= w.right - corner) return HTTOPRIGHT;
                return HTTOP;
            }
            // Windows shows the snap layouts over this area only.
            return on_max_button(h, s) ? HTMAXBUTTON : HTCLIENT;
        }
        // The app draws the maximise button itself: hand it the pointer as ordinary client input.
        case WM_NCMOUSEMOVE:
            if (wp == HTMAXBUTTON) {
                g_bar.over_max = true;
                TRACKMOUSEEVENT t = { sizeof t, TME_LEAVE | TME_NONCLIENT, h, 0 };
                TrackMouseEvent(&t);
                (void)DefSubclassProc(h, WM_MOUSEMOVE, 0, to_client(h, lp));
                return 0;
            }
            break;
        case WM_NCMOUSELEAVE:
            if (g_bar.over_max) {
                g_bar.over_max = false;
                POINT s;
                GetCursorPos(&s);
                if (WindowFromPoint(s) != h || !on_max_button(h, s)) (void)DefSubclassProc(h, WM_MOUSELEAVE, 0, 0);
            }
            break;
        case WM_MOUSELEAVE:
            if (g_bar.over_max) return 0;
            break;
        case WM_NCLBUTTONDOWN:
        case WM_NCLBUTTONDBLCLK:
            if (wp == HTMAXBUTTON) return DefSubclassProc(h, WM_LBUTTONDOWN, MK_LBUTTON, to_client(h, lp));
            break;
        case WM_NCLBUTTONUP:
            if (wp == HTMAXBUTTON) return DefSubclassProc(h, WM_LBUTTONUP, 0, to_client(h, lp));
            break;
        // Answered here, or Windows would also send "back" to the shell.
        case WM_XBUTTONDOWN:
        case WM_XBUTTONDBLCLK:
            side_event(wp, true);
            return TRUE;
        case WM_XBUTTONUP:
            side_event(wp, false);
            return TRUE;
        case WM_NCDESTROY:
            RemoveWindowSubclass(h, title_proc, id);
            g_bar.hwnd = NULL;
            break;
        default: break;
    }
    return DefSubclassProc(h, msg, wp, lp);
}

static BOOL CALLBACK find_app_window(HWND h, LPARAM out) {
    wchar_t name[64];
    if (GetClassNameW(h, name, 64) > 0 && lstrcmpW(name, L"BloodUiWindowClass") == 0) {
        *(HWND *)out = h;
        return FALSE;
    }
    return TRUE;
}

// Takes over the calling thread's app window. Returns 1 once done, 0 while there is no window yet.
// Safe to call every turn: it notices when the ui package has opened a new window.
int32_t gearapp_titlebar_install(int32_t max_left, int32_t max_right, int32_t header_h) {
    if (g_bar.hwnd && IsWindow(g_bar.hwnd)) return 1;
    HWND h = NULL;
    EnumThreadWindows(GetCurrentThreadId(), find_app_window, (LPARAM)&h);
    if (!h) return 0;
    g_bar = (TitleBar){ .hwnd = h, .max_left = max_left, .max_right = max_right, .header_h = header_h };
    if (!SetWindowSubclass(h, title_proc, SUBCLASS_ID, 0)) { g_bar.hwnd = NULL; return 0; }
    // The content area was sized for a native caption: give that height back, centred on the monitor.
    RECT w;
    MONITORINFO m = { .cbSize = sizeof m };
    GetWindowRect(h, &w);
    GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &m);
    int cx = w.right - w.left, cy = w.bottom - w.top - caption_h(h);
    int x = m.rcWork.left + (m.rcWork.right - m.rcWork.left - cx) / 2;
    int y = m.rcWork.top + (m.rcWork.bottom - m.rcWork.top - cy) / 2;
    if (y < m.rcWork.top) y = m.rcWork.top;
    SetWindowPos(h, NULL, x, y, cx, cy, SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED);
    // The icon packaging puts into the program (packaging/windows/brand.ps1), for the taskbar and Alt+Tab.
    UINT dpi = GetDpiForWindow(h);
    for (int big = 0; big < 2; big++) {
        int side = GetSystemMetricsForDpi(big ? SM_CXICON : SM_CXSMICON, dpi);
        HANDLE icon = LoadImageW(GetModuleHandleW(NULL), MAKEINTRESOURCEW(1), IMAGE_ICON, side, side, LR_SHARED);
        if (icon) SendMessageW(h, WM_SETICON, big ? ICON_BIG : ICON_SMALL, (LPARAM)icon);
    }
    return 1;
}

int32_t gearapp_titlebar_maximized(void) { return g_bar.hwnd && IsZoomed(g_bar.hwnd) ? 1 : 0; }

// 0 minimise, 1 maximise or restore, 3 move with the pointer, 4 show in front of other windows.
void gearapp_titlebar_op(uint64_t op) {
    HWND h = g_bar.hwnd;
    if (!h) return;
    if (op == 4) {
        ShowWindow(h, IsIconic(h) ? SW_RESTORE : SW_SHOW);
        // Windows refuses this while another program is in use, unless that one allowed it (see
        // gearapp_instance_yield). The window then still goes on top of the others.
        if (!SetForegroundWindow(h) || GetForegroundWindow() != h) {
            SetWindowPos(h, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE);
            SetWindowPos(h, HWND_NOTOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE);
            SetForegroundWindow(h);
        }
        return;
    }
    if (!framed(h)) return;
    if (op == 0) {
        ShowWindow(h, SW_MINIMIZE);
    } else if (op == 1) {
        ShowWindow(h, IsZoomed(h) ? SW_RESTORE : SW_MAXIMIZE);
    } else if (op == 3 && (GetAsyncKeyState(GetSystemMetrics(SM_SWAPBUTTON) ? VK_RBUTTON : VK_LBUTTON) & 0x8000)) {
        POINT s;
        GetCursorPos(&s);
        ReleaseCapture();
        SendMessageW(h, WM_NCLBUTTONDOWN, HTCAPTION, MAKELPARAM(s.x, s.y));
        // The move loop swallowed the button release the ui package is waiting for.
        PostMessageW(h, WM_LBUTTONUP, 0, to_client(h, MAKELPARAM(s.x, s.y)));
    }
}
