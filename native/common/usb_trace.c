// Keeps how the talk with a device went during one command, for the report when it goes wrong: each call, how it ended and
// how long it took. The bytes themselves are never looked at here, as they may be a key, a macro or what somebody types;
// what a packet was about is only what the driver says of it, a number of a command or a state.
// Only the HID task calls this, like hidapi itself.
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <wchar.h>
#if __has_include(<hidapi/hidapi.h>)
#include <hidapi/hidapi.h>
#elif __has_include(<hidapi.h>)
#include <hidapi.h>
#endif
#if defined(_WIN32)
#include <windows.h>
static uint64_t now_us(void) {
    static LARGE_INTEGER f;
    LARGE_INTEGER t;
    if (!f.QuadPart) QueryPerformanceFrequency(&f);
    QueryPerformanceCounter(&t);
    return (uint64_t)(t.QuadPart / f.QuadPart) * 1000000 + (uint64_t)(t.QuadPart % f.QuadPart) * 1000000 / (uint64_t)f.QuadPart;
}
static uint64_t wall_ms(void) {
    FILETIME f;
    GetSystemTimeAsFileTime(&f);
    return (((uint64_t)f.dwHighDateTime << 32 | f.dwLowDateTime) - 116444736000000000ull) / 10000;
}
#else
#include <time.h>
static uint64_t wall_ms(void) {
    struct timespec t;
    clock_gettime(CLOCK_REALTIME, &t);
    return (uint64_t)t.tv_sec * 1000 + (uint64_t)t.tv_nsec / 1000000;
}
static uint64_t now_us(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return (uint64_t)t.tv_sec * 1000000 + (uint64_t)t.tv_nsec / 1000;
}
#endif

#if !defined(HID_API_VERSION)
void *hid_open_path(const char *path);
int hid_write(void *h, const unsigned char *b, size_t n);
int hid_read_timeout(void *h, unsigned char *b, size_t n, int ms);
int hid_send_feature_report(void *h, const unsigned char *b, size_t n);
int hid_get_feature_report(void *h, unsigned char *b, size_t n);
const wchar_t *hid_error(void *h);
#endif

// Since 0.15 reading has an error of its own, and `hid_error` would tell of an older call. Without the header the version
// is not known, and no reason is better than a wrong one.
static const wchar_t *read_error(void *h) {
#if defined(HID_API_VERSION)
#if HID_API_VERSION >= HID_API_MAKE_VERSION(0, 15, 0)
    return hid_read_error(h);
#else
    return hid_error(h);
#endif
#else
    (void)h;
    return NULL;
#endif
}

enum { FIRST = 8, LAST = 40 };
// `command` and `state`: what the driver said, below 0 for nothing.
struct line {
    char what[12], text[160];
    uint64_t at;
    int result, asked, command, state;
    uint32_t ms, times;
};
static struct line lines[FIRST + LAST];
static uint64_t count;
static int on, command;

static struct line *slot(uint64_t i) { return &lines[i < FIRST ? i : FIRST + (i - FIRST) % LAST]; }

static void put_utf8(char *to, size_t room, const wchar_t *from) {
    size_t n = 0;
    for (; from && *from; from++) {
        uint32_t c = (uint32_t)*from;
        if (sizeof(wchar_t) == 2 && c >= 0xd800 && c < 0xe000) c = '?';
        if (c < 32) c = ' ';
        size_t need = c < 0x80 ? 1 : c < 0x800 ? 2 : c < 0x10000 ? 3 : 4;
        if (n + need >= room) break;
        if (need == 1) to[n++] = (char)c;
        else {
            static const uint8_t lead[] = {0, 0, 0xc0, 0xe0, 0xf0};
            for (size_t i = need; i-- > 0; c >>= 6) to[n + i] = (char)(i ? 0x80 | (c & 63) : lead[need] | c);
            n += need;
        }
    }
    to[n] = 0;
}

static void keep(struct line l) {
    if (count) {
        struct line *last = slot(count - 1);
        // Waiting for an answer in small steps is one wait.
        if (!strcmp(last->what, l.what) && !strcmp(last->text, l.text) && last->result == l.result && last->asked == l.asked && last->command == l.command && last->state < 0) {
            last->times++;
            last->ms += l.ms;
            return;
        }
    }
    l.times = 1;
    l.at = wall_ms();
    *slot(count++) = l;
}

static void record(const char *what, size_t asked, int result, uint64_t since, const wchar_t *why) {
    struct line l;
    memset(&l, 0, sizeof l);
    snprintf(l.what, sizeof l.what, "%s", what);
    l.result = result;
    l.asked = (int)asked;
    l.command = !strcmp(what, "write") || !strcmp(what, "set") ? command : -1;
    l.state = -1;
    l.ms = (uint32_t)((now_us() - since + 500) / 1000);
    if (result < 0) put_utf8(l.text, sizeof l.text, why);
    keep(l);
}

void gearapp_usb_begin(void) {
    on = 1;
    count = 0;
    command = -1;
}

// The packets sent from here on are of this command.
void gearapp_usb_command(int32_t number) { command = number; }

// What the driver read out of the last answer, once it knew that it was one.
void gearapp_usb_state(int32_t number) {
    if (on && count) slot(count - 1)->state = number;
}

// `what`: "note", or "fault" for the reason that a command failed.
static void say(const char *what, const uint8_t *text, uint64_t len) {
    if (!on) return;
    struct line l;
    memset(&l, 0, sizeof l);
    snprintf(l.what, sizeof l.what, "%s", what);
    l.command = l.state = -1;
    if (len >= sizeof l.text) len = sizeof l.text - 1;
    memcpy(l.text, text, len);
    keep(l);
}

void gearapp_usb_say(const uint8_t *text, uint64_t len) { say("note", text, len); }

void gearapp_usb_fault(const uint8_t *text, uint64_t len) { say("fault", text, len); }

// Ends the recording and writes it down for `usb_calls` of app/usb_log.blood: one line for each call, with tabs between
// when it ended (ms since 1970), what, bytes asked for, result, ms it took, times, command, state and text. Returns the length.
int32_t gearapp_usb_story(uint8_t *to, uint64_t room) {
    on = 0;
    uint64_t n = 0;
    for (uint64_t i = 0; i < count; i++) {
        char out[400];
        int k;
        if (count > FIRST + LAST && i == FIRST) {
            k = snprintf(out, sizeof out, "%llu\tnote\t0\t0\t0\t1\t-1\t-1\t%llu more calls\n", (unsigned long long)slot(FIRST - 1)->at, (unsigned long long)(count - FIRST - LAST));
            i = count - LAST - 1;
        } else {
            struct line *l = slot(i);
            k = snprintf(out, sizeof out, "%llu\t%s\t%d\t%d\t%u\t%u\t%d\t%d\t%s\n", (unsigned long long)l->at, l->what, l->asked, l->result, l->ms, l->times, l->command, l->state, l->text);
        }
        if (n + (uint64_t)k > room) break;
        memcpy(to + n, out, (size_t)k);
        n += (uint64_t)k;
    }
    return (int32_t)n;
}

void *gearapp_usb_open(const char *path) {
    uint64_t t = now_us();
    void *h = hid_open_path(path);
    if (on) record("open", 0, h ? 0 : -1, t, h ? NULL : hid_error(NULL));
    return h;
}

int32_t gearapp_usb_write(void *h, const uint8_t *b, uint64_t n) {
    uint64_t t = now_us();
    int r = hid_write(h, b, n);
    if (on) record("write", n, r, t, r < 0 ? hid_error(h) : NULL);
    return r;
}

int32_t gearapp_usb_send_feature(void *h, const uint8_t *b, uint64_t n) {
    uint64_t t = now_us();
    int r = hid_send_feature_report(h, b, n);
    if (on) record("set", n, r, t, r < 0 ? hid_error(h) : NULL);
    return r;
}

int32_t gearapp_usb_get_feature(void *h, uint8_t *b, uint64_t n) {
    uint64_t t = now_us();
    int r = hid_get_feature_report(h, b, n);
    if (on) record("get", n, r, t, r < 0 ? hid_error(h) : NULL);
    return r;
}

int32_t gearapp_usb_read(void *h, uint8_t *b, uint64_t n, int32_t ms) {
    uint64_t t = now_us();
    int r = hid_read_timeout(h, b, n, ms);
    // Without a wait it only clears away what is old.
    if (on && (ms != 0 || r < 0)) record("read", n, r, t, r < 0 ? read_error(h) : NULL);
    return r;
}
