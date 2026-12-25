// Springs and drawing with transparency, shared by the strip and its panel.
#pragma once
#include <windows.h>
#include <math.h>
#include <stdbool.h>
#include <stdint.h>

#define BOUNCY 23.0f
#define SMOOTH 30.0f
#define FINE   4

typedef struct { float at, to, speed; } Spring;

static inline void jump(Spring *s, float to) { *s = (Spring){ to, to, 0 }; }

// One step of a spring, slightly bouncy with a `drag` below 30. Returns whether it still moves.
static inline bool step(Spring *s, float dt, float near_to, float drag, bool calm) {
    if (calm) jump(s, s->to);
    for (int i = 0; i < 4; i++) {
        s->speed += ((s->to - s->at) * 220.0f - s->speed * drag) * dt / 4;
        s->at += s->speed * dt / 4;
    }
    if (fabsf(s->to - s->at) < near_to && fabsf(s->speed) < near_to * 12) jump(s, s->to);
    return s->at != s->to;
}

// The light under the pointer: on at once, off a little slower, as Windows does. Returns whether it still changes.
static inline bool fade(float *v, bool on, float dt, bool calm) {
    float to = on ? 1.0f : 0.0f;
    if (calm) *v = to;
    else *v = on ? fminf(*v + dt / 0.083f, 1) : fmaxf(*v - dt / 0.167f, 0);
    return *v != to;
}

static inline float unit(float v) { return fminf(fmaxf(v, 0), 1); }

// GDI knows no transparency: text is drawn white on black into `ink` and its brightness becomes the cover of a colour
// in `out`, which holds premultiplied pixels.
typedef struct {
    HDC       dc, front;
    HBITMAP   ink_map, out_map;
    HGDIOBJ   old_ink, old_out;
    uint32_t *ink, *out;
    int       w, h, ink_h;
} Canvas;

static inline bool canvas_open(Canvas *c, int w, int h) {
    *c = (Canvas){ .w = w, .h = h, .ink_h = min(h, 128) };
    BITMAPINFO info = { .bmiHeader = { .biSize = sizeof info.bmiHeader, .biWidth = w, .biHeight = -h, .biPlanes = 1, .biBitCount = 32 } };
    c->dc = CreateCompatibleDC(NULL);
    c->front = CreateCompatibleDC(NULL);
    BITMAPINFO fine = info;
    fine.bmiHeader.biWidth = w * FINE;
    fine.bmiHeader.biHeight = -c->ink_h * FINE;
    c->ink_map = CreateDIBSection(NULL, &fine, DIB_RGB_COLORS, (void **)&c->ink, NULL, 0);
    c->out_map = CreateDIBSection(NULL, &info, DIB_RGB_COLORS, (void **)&c->out, NULL, 0);
    if (!c->ink_map || !c->out_map) return false;
    c->old_ink = SelectObject(c->dc, c->ink_map);
    c->old_out = SelectObject(c->front, c->out_map);
    SetTextColor(c->dc, RGB(255, 255, 255));
    SetBkMode(c->dc, TRANSPARENT);
    return true;
}

static inline void canvas_close(Canvas *c) {
    if (c->old_ink) SelectObject(c->dc, c->old_ink);
    if (c->old_out) SelectObject(c->front, c->old_out);
    if (c->ink_map) DeleteObject(c->ink_map);
    if (c->out_map) DeleteObject(c->out_map);
    DeleteDC(c->dc);
    DeleteDC(c->front);
}

// Lays `color` over a pixel; `a` from 0 to 255.
static inline void lay(const Canvas *c, int x, int y, COLORREF color, uint32_t a) {
    if (!a || x < 0 || y < 0 || x >= c->w || y >= c->h) return;
    uint32_t *p = &c->out[y * c->w + x], rest = 255 - a, q = *p;
    *p = (a + (q >> 24) * rest / 255) << 24 | (GetRValue(color) * a / 255 + (q >> 16 & 0xff) * rest / 255) << 16 |
         (GetGValue(color) * a / 255 + (q >> 8 & 0xff) * rest / 255) << 8 | (GetBValue(color) * a / 255 + (q & 0xff) * rest / 255);
}

// Fonts have FINE times their size. Letters are drawn that large and averaged, which keeps the true shapes that GDI bends
// to whole pixels at small sizes; only the baseline sits on a whole pixel.
static inline void write_text(const Canvas *c, HFONT f, const wchar_t *s, RECT r, COLORREF color, int alpha, UINT how) {
    RECT all = { 0, 0, c->w, c->h }, box;
    if (alpha <= 0 || !*s || !IntersectRect(&box, &r, &all)) return;
    int w = (box.right - box.left) * FINE, h = min(box.bottom - box.top, c->ink_h) * FINE, line = c->w * FINE;
    for (int y = 0; y < h; y++) ZeroMemory(c->ink + y * line, (size_t)w * sizeof *c->ink);
    HGDIOBJ old = SelectObject(c->dc, f);
    TEXTMETRICW m;
    GetTextMetricsW(c->dc, &m);
    RECT big = { (r.left - box.left) * FINE, 0, (r.right - box.left) * FINE, 0 };
    int base = (r.top - box.top) * FINE + ((r.bottom - r.top) * FINE - m.tmHeight) / 2 + m.tmAscent;
    big.top = (base + FINE / 2) / FINE * FINE - m.tmAscent;
    big.bottom = big.top + m.tmHeight;
    DrawTextW(c->dc, s, -1, &big, how | DT_SINGLELINE | DT_TOP | DT_NOPREFIX | DT_NOCLIP);
    SelectObject(c->dc, old);
    GdiFlush();
    for (int y = 0; y < h / FINE; y++) {
        for (int x = 0; x < w / FINE; x++) {
            uint32_t sum = 0;
            for (int k = 0; k < FINE; k++) for (int n = 0; n < FINE; n++) sum += c->ink[(y * FINE + k) * line + x * FINE + n] >> 8 & 0xff;
            lay(c, box.left + x, box.top + y, color, sum * (uint32_t)alpha / (255 * FINE * FINE));
        }
    }
}

// A box with round corners, `alpha` from 0 to 255.
static inline void fill_box(const Canvas *c, float left, float top, float right, float bottom, float radius, COLORREF color, float alpha) {
    float cx = (left + right) / 2, cy = (top + bottom) / 2, hw = (right - left) / 2, hh = (bottom - top) / 2;
    radius = fminf(radius, fminf(hw, hh));
    for (int y = max((int)top - 1, 0); y < min((int)bottom + 2, c->h); y++) {
        for (int x = max((int)left - 1, 0); x < min((int)right + 2, c->w); x++) {
            float dx = fabsf((float)x + 0.5f - cx) - hw + radius, dy = fabsf((float)y + 0.5f - cy) - hh + radius;
            float gap = hypotf(fmaxf(dx, 0), fmaxf(dy, 0)) + fminf(fmaxf(dx, dy), 0) - radius;
            lay(c, x, y, color, (uint32_t)(alpha * unit(0.5f - gap)));
        }
    }
}

// The light of a button on the taskbar: a faint fill and a thin edge, weaker while it is held down.
static inline void light_box(const Canvas *c, float left, float top, float right, float bottom, float radius, bool light, bool down, float on) {
    if (on <= 0) return;
    COLORREF edge = light ? RGB(0, 0, 0) : RGB(255, 255, 255);
    fill_box(c, left, top, right, bottom, radius, RGB(255, 255, 255), on * (light ? (down ? 90 : 160) : (down ? 10 : 18)));
    float cx = (left + right) / 2, cy = (top + bottom) / 2, hw = (right - left) / 2 - 0.5f - radius, hh = (bottom - top) / 2 - 0.5f - radius;
    for (int y = max((int)top - 1, 0); y < min((int)bottom + 2, c->h); y++) {
        for (int x = max((int)left - 1, 0); x < min((int)right + 2, c->w); x++) {
            float dx = fabsf((float)x + 0.5f - cx) - hw, dy = fabsf((float)y + 0.5f - cy) - hh;
            float gap = hypotf(fmaxf(dx, 0), fmaxf(dy, 0)) + fminf(fmaxf(dx, dy), 0) - radius;
            lay(c, x, y, edge, (uint32_t)(on * (light ? 15 : 18) * unit(1 - fabsf(gap))));
        }
    }
}

// An arc from the top, clockwise, over `part` of the circle, with round ends.
static inline void ring(const Canvas *c, float cx, float cy, float radius, float width, float part, COLORREF color, float alpha) {
    if (part <= 0) return;
    float turn = fminf(part, 1) * 6.2831853f, ex = cx + radius * sinf(turn), ey = cy - radius * cosf(turn), out = radius + width;
    for (int y = max((int)(cy - out), 0); y < min((int)(cy + out) + 1, c->h); y++) {
        for (int x = max((int)(cx - out), 0); x < min((int)(cx + out) + 1, c->w); x++) {
            float dx = (float)x + 0.5f - cx, dy = (float)y + 0.5f - cy, angle = atan2f(dx, -dy);
            if (angle < 0) angle += 6.2831853f;
            float gap = part >= 1 || angle <= turn ? fabsf(hypotf(dx, dy) - radius)
                                                   : fminf(hypotf(dx, dy + radius), hypotf(dx + cx - ex, dy + cy - ey));
            lay(c, x, y, color, (uint32_t)(alpha * unit(width / 2 - gap + 0.5f)));
        }
    }
}

// Whether to look like Windows 10: flat and square. GEARAPP_WINDOWS=10 shows that on Windows 11 too.
static inline bool flat_windows(void) {
    static int known;
    if (!known) {
        typedef LONG(WINAPI * GetVersionFn)(OSVERSIONINFOW *);
        GetVersionFn get = (GetVersionFn)(void *)GetProcAddress(GetModuleHandleW(L"ntdll.dll"), "RtlGetVersion");
        OSVERSIONINFOW v = { .dwOSVersionInfoSize = sizeof v };
        wchar_t asked[8] = L"";
        GetEnvironmentVariableW(L"GEARAPP_WINDOWS", asked, 8);
        known = lstrcmpW(asked, L"10") == 0 || (get && get(&v) == 0 && v.dwBuildNumber < 22000) ? 1 : 2;
    }
    return known == 1;
}

// Fonts for `out`: grey smoothing, because the coloured kind needs a known background.
static inline HFONT soft_font(int height, int weight, const wchar_t *face) {
    return CreateFontW(-height * FINE, 0, 0, 0, weight, 0, 0, 0, DEFAULT_CHARSET, 0, 0, ANTIALIASED_QUALITY, 0, face);
}

static inline bool has_face(const wchar_t *face) {
    wchar_t got[LF_FACESIZE] = { 0 };
    HDC dc = CreateCompatibleDC(NULL);
    HFONT f = soft_font(12, FW_NORMAL, face);
    HGDIOBJ old = SelectObject(dc, f);
    GetTextFaceW(dc, LF_FACESIZE, got);
    SelectObject(dc, old);
    DeleteObject(f);
    DeleteDC(dc);
    return lstrcmpiW(got, face) == 0;
}

// Windows 11 has Fluent icons, Windows 10 the older set with the same codes.
static inline const wchar_t *sign_face(void) { return !flat_windows() && has_face(L"Segoe Fluent Icons") ? L"Segoe Fluent Icons" : L"Segoe MDL2 Assets"; }

static inline const wchar_t *word_face(void) { return !flat_windows() && has_face(L"Segoe UI Variable Text") ? L"Segoe UI Variable Text" : L"Segoe UI"; }

// The real half bold letters. Asking the normal face for them makes GDI smear it.
static inline const wchar_t *strong_face(void) { return !flat_windows() && has_face(L"Segoe UI Variable Text Semibold") ? L"Segoe UI Variable Text Semibold" : L"Segoe UI Semibold"; }

#define SIGN_KEYBOARD L"\xe765"
#define SIGN_MOUSE    L"\xe962"
#define SIGN_BOLT     L"\xe945"
#define SIGN_MORE     L"\xe712"
