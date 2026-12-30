// What an error report needs from the system: a file that takes the last words of a crash, and the clipboard.
// Blood writes the reason and the line of a trap to stderr; an app without a terminal has none, so it goes to a file.
#if !defined(_GNU_SOURCE)
#define _GNU_SOURCE
#endif
#include <stdint.h>
#include <stdio.h>
#include <string.h>

// The main loop counts up here. Silent for this many seconds it hangs; one that goes on later takes that back.
#define HANG_S 30
static volatile int beats, watched;

#if defined(_WIN32)
#include <windows.h>

static HANDLE log_file = INVALID_HANDLE_VALUE;

static void say(const char *s) {
    DWORD n;
    WriteFile(log_file, s, (DWORD)strlen(s), &n, NULL);
}

// The offset in its module: the place in memory changes with every start.
static void say_place(const char *what, void *at) {
    HMODULE m = NULL;
    char name[MAX_PATH] = "", line[MAX_PATH + 64];
    GetModuleHandleExA(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT, (const char *)at, &m);
    if (m) GetModuleFileNameA(m, name, sizeof name);
    const char *base = strrchr(name, '\\');
    snprintf(line, sizeof line, "%s%s+0x%llx\n", what, base ? base + 1 : "?", (unsigned long long)((uintptr_t)at - (uintptr_t)m));
    say(line);
}

static DWORD main_id;
static ULONGLONG begun;

// What the reason leaves out: the address a fault is about, whose thread it was, and how long the app ran.
static void say_detail(const EXCEPTION_RECORD *r) {
    char what[64] = "", line[160];
    if ((r->ExceptionCode == EXCEPTION_ACCESS_VIOLATION || r->ExceptionCode == EXCEPTION_IN_PAGE_ERROR) && r->NumberParameters >= 2)
        snprintf(what, sizeof what, "%s 0x%llx, ", r->ExceptionInformation[0] == 0 ? "read of" : r->ExceptionInformation[0] == 1 ? "write to" : "run of", (unsigned long long)r->ExceptionInformation[1]);
    snprintf(line, sizeof line, "gearapp detail: %s%s thread, after %llu s\n", what, GetCurrentThreadId() == main_id ? "main" : "another", (unsigned long long)((GetTickCount64() - begun) / 1000));
    say(line);
}

// Seconds since 1970: the report is only written at the next start.
static void say_time(void) {
    FILETIME f;
    char line[64];
    GetSystemTimeAsFileTime(&f);
    snprintf(line, sizeof line, "gearapp time: %llu\n", ((unsigned long long)f.dwHighDateTime << 32 | f.dwLowDateTime) / 10000000 - 11644473600ull);
    say(line);
}

static LONG WINAPI on_crash(EXCEPTION_POINTERS *e) {
    static volatile LONG once;
    if (InterlockedExchange(&once, 1)) return EXCEPTION_CONTINUE_SEARCH;
    char head[64];
    snprintf(head, sizeof head, "gearapp crash: 0x%08lx at ", e->ExceptionRecord->ExceptionCode);
    say_place(head, e->ExceptionRecord->ExceptionAddress);
    say_detail(e->ExceptionRecord);
    say_time();
    void *frames[62];
    USHORT n = CaptureStackBackTrace(0, 62, frames, NULL);
    for (USHORT i = 0; i < n; i++) say_place("  ", frames[i]);
    return EXCEPTION_CONTINUE_SEARCH;
}

static ULONG_PTR stack_top;

// Where the main thread is. Taking a stack apart needs locks it may hold, so with it stopped the stack is only
// copied; what lies there and points into the code of the app are the calls it came through, and some older ones.
static void say_main(void) {
    static ULONG_PTR copy[8192];
    SIZE_T n = 0;
    CONTEXT c;
    memset(&c, 0, sizeof c);
    c.ContextFlags = CONTEXT_CONTROL;
    HANDLE t = OpenThread(THREAD_SUSPEND_RESUME | THREAD_GET_CONTEXT, FALSE, main_id);
    if (!t) return;
    if (SuspendThread(t) != (DWORD)-1) {
        if (GetThreadContext(t, &c)) {
#if defined(_M_ARM64)
            ULONG_PTR sp = c.Sp;
#else
            ULONG_PTR sp = c.Rsp;
#endif
            if (sp < stack_top) n = (stack_top - sp) / sizeof *copy;
            if (n > 8192) n = 8192;
            for (SIZE_T i = 0; i < n; i++) copy[i] = ((volatile ULONG_PTR *)sp)[i];
        }
        ResumeThread(t);
    }
    CloseHandle(t);
    const char *base = (const char *)GetModuleHandleW(NULL);
    const IMAGE_NT_HEADERS *head = (const IMAGE_NT_HEADERS *)(base + ((const IMAGE_DOS_HEADER *)base)->e_lfanew);
    ULONG_PTR from = (ULONG_PTR)base + head->OptionalHeader.BaseOfCode, to = from + head->OptionalHeader.SizeOfCode;
    int told = 0;
    for (SIZE_T i = 0; i < n && told < 24; i++) if (copy[i] >= from && copy[i] < to) { say_place("  ", (void *)copy[i]); told++; }
}

static DWORD WINAPI watch(void *unused) {
    int last = 0, quiet = 0;
    for (;;) {
        // The seconds a computer sleeps do not count, as this sleeps with it.
        Sleep(1000);
        int now = beats;
        if (now != last || !watched) {
            if (quiet >= HANG_S) say("gearapp hang over\n");
            last = now;
            quiet = 0;
        } else if (++quiet == HANG_S) {
            say("gearapp hang: the main loop is silent\n");
            say_time();
            say_main();
        }
    }
    return 0;
}

void gearapp_report_beat(int32_t on) {
    static int started;
    beats++;
    watched = on;
    if (started || !on || log_file == INVALID_HANDLE_VALUE) return;
    started = 1;
    ULONG_PTR low;
    GetCurrentThreadStackLimits(&low, &stack_top);
    HANDLE t = CreateThread(NULL, 0, watch, NULL, 0, NULL);
    if (t) CloseHandle(t);
}

int32_t gearapp_report_log(const uint8_t *path, uint64_t len) {
    static wchar_t wide[32768];
    int n = len && len < 32000 ? MultiByteToWideChar(CP_UTF8, 0, (const char *)path, (int)len, wide, 32767) : 0;
    if (n <= 0) return 0;
    wide[n] = 0;
    log_file = CreateFileW(wide, GENERIC_WRITE, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, NULL, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, NULL);
    if (log_file == INVALID_HANDLE_VALUE) return 0;
    main_id = GetCurrentThreadId();
    begun = GetTickCount64();
    SetStdHandle(STD_ERROR_HANDLE, log_file);
    // A stack that overflowed has no room for the handler.
    ULONG room = 65536;
    SetThreadStackGuarantee(&room);
    SetUnhandledExceptionFilter(on_crash);
    return 1;
}

// A line for the next run, should this one crash.
void gearapp_report_note(const uint8_t *text, uint64_t len) {
    DWORD n;
    if (log_file != INVALID_HANDLE_VALUE && len < 65536) WriteFile(log_file, text, (DWORD)len, &n, NULL);
}

// Empties the file; what it had to say is written again by the caller.
int32_t gearapp_report_fresh(void) {
    if (log_file == INVALID_HANDLE_VALUE) return 0;
    LARGE_INTEGER start = { .QuadPart = 0 };
    return SetFilePointerEx(log_file, start, NULL, FILE_BEGIN) && SetEndOfFile(log_file);
}

// A value of the registry of the computer, a text or a number: "key\nname". Returns the length.
int32_t gearapp_report_fact(const uint8_t *what, uint64_t len, uint8_t *to, uint64_t room) {
    char key[256];
    wchar_t wide[256], text[256];
    if (!len || len >= sizeof key) return 0;
    memcpy(key, what, len);
    key[len] = 0;
    int n = MultiByteToWideChar(CP_UTF8, 0, key, -1, wide, 256);
    wchar_t *name = n > 0 ? wcschr(wide, L'\n') : NULL;
    if (!name) return 0;
    *name++ = 0;
    DWORD number, size = sizeof number;
    if (RegGetValueW(HKEY_LOCAL_MACHINE, wide, name, RRF_RT_REG_DWORD, NULL, &number, &size) == ERROR_SUCCESS)
        return snprintf((char *)to, (size_t)room, "%lu", number);
    size = sizeof text;
    if (RegGetValueW(HKEY_LOCAL_MACHINE, wide, name, RRF_RT_REG_SZ, NULL, text, &size) != ERROR_SUCCESS) return 0;
    n = WideCharToMultiByte(CP_UTF8, 0, text, -1, (char *)to, (int)room, NULL, NULL);
    return n > 0 ? n - 1 : 0;
}

// The offsets of the system's own files have no names here.
int32_t gearapp_report_name(const uint8_t *place, uint64_t len, uint8_t *to, uint64_t room) {
    (void)place; (void)len; (void)to; (void)room;
    return 0;
}

int32_t gearapp_report_copy(const uint8_t *text, uint64_t len) {
    if (!len || len > 4096 || !OpenClipboard(GetActiveWindow())) return 0;
    int n = MultiByteToWideChar(CP_UTF8, 0, (const char *)text, (int)len, NULL, 0), ok = 0;
    HGLOBAL mem = GlobalAlloc(GMEM_MOVEABLE, (SIZE_T)(n + 1) * sizeof(wchar_t));
    if (mem) {
        wchar_t *to = GlobalLock(mem);
        MultiByteToWideChar(CP_UTF8, 0, (const char *)text, (int)len, to, n);
        to[n] = 0;
        GlobalUnlock(mem);
        EmptyClipboard();
        ok = SetClipboardData(CF_UNICODETEXT, mem) != NULL;
        if (!ok) GlobalFree(mem);
    }
    CloseClipboard();
    return ok;
}
#else
#include <dlfcn.h>
#include <execinfo.h>
#include <fcntl.h>
#include <pthread.h>
#include <signal.h>
#include <stdlib.h>
#include <time.h>
#include <unistd.h>
#if defined(__APPLE__)
#include <mach-o/dyld.h>
#include <mach-o/loader.h>
#include <sys/sysctl.h>
#else
#include <link.h>
#endif

static int logs;

// Where each file of code lies. A handler may not ask the system, as the lock for that may be held by what it interrupted,
// so this is written down before. The list in use is never changed, only replaced.
struct image { uintptr_t base, from, to; char name[40]; };
enum { IMAGES = 1024 };
static struct image lists[2][IMAGES];
static struct { struct image *all; int count; } images[2];
static volatile int listed;

static void add_image(int to, const char *path, uintptr_t base, uintptr_t from, uintptr_t end) {
    if (images[to].count == IMAGES) return;
    struct image *m = &lists[to][images[to].count++];
    const char *name = strrchr(path, '/');
    name = name ? name + 1 : path;
    size_t n = strlen(name);
    if (n >= sizeof m->name) n = sizeof m->name - 1;
    // A space or a plus would end the name when the line is read again.
    for (size_t i = 0; i < n; i++) m->name[i] = name[i] == ' ' || name[i] == '+' ? '_' : name[i];
    m->name[n] = 0;
    m->base = base;
    m->from = from;
    m->to = end;
}

#if defined(__APPLE__)
static void find_images(int to) {
    for (uint32_t i = 0; i < _dyld_image_count(); i++) {
        const struct mach_header_64 *head = (const struct mach_header_64 *)_dyld_get_image_header(i);
        const char *path = _dyld_get_image_name(i);
        if (!head || !path || head->magic != MH_MAGIC_64) continue;
        const struct load_command *c = (const struct load_command *)(head + 1);
        for (uint32_t k = 0; k < head->ncmds; k++, c = (const struct load_command *)((const char *)c + c->cmdsize)) {
            const struct segment_command_64 *part = (const struct segment_command_64 *)c;
            if (c->cmd == LC_SEGMENT_64 && !strcmp(part->segname, "__TEXT")) add_image(to, path, (uintptr_t)head, (uintptr_t)head, (uintptr_t)head + part->vmsize);
        }
    }
}
#else
static int one_image(struct dl_phdr_info *info, size_t size, void *to) {
    (void)size;
    static char own[1024];
    const char *path = info->dlpi_name;
    if (!path || !*path) {
        // The app itself, or what the kernel lends each program.
        ssize_t n = info->dlpi_addr == 0 || !*own ? readlink("/proc/self/exe", own, sizeof own - 1) : 0;
        if (n > 0) own[n] = 0;
        path = own;
    }
    for (int i = 0; i < info->dlpi_phnum; i++) {
        const ElfW(Phdr) *p = &info->dlpi_phdr[i];
        if (p->p_type == PT_LOAD && p->p_flags & PF_X) add_image(*(int *)to, path, info->dlpi_addr, info->dlpi_addr + p->p_vaddr, info->dlpi_addr + p->p_vaddr + p->p_memsz);
    }
    return 0;
}

static void find_images(int to) { dl_iterate_phdr(one_image, &to); }
#endif

static void list_images(void) {
    int to = !listed;
    images[to].all = lists[to];
    images[to].count = 0;
    find_images(to);
    listed = to;
}

// Put together by hand: a handler must not call printf.
static size_t put(char *line, size_t n, const char *text) {
    size_t k = strlen(text);
    memcpy(line + n, text, k);
    return n + k;
}

static size_t put_number(char *line, size_t n, unsigned long long value, unsigned base) {
    char digits[24];
    size_t k = 0;
    do digits[k++] = "0123456789abcdef"[value % base]; while (value /= base);
    while (k) line[n++] = digits[--k];
    return n;
}

// The same lines as on Windows, with names only at the next start, see `gearapp_report_name`.
static void say_calls(void **frames, int count) {
    for (int i = 0; i < count; i++) {
        uintptr_t at = (uintptr_t)frames[i], off = at;
        const char *name = "?";
        const struct image *all = images[listed].all;
        for (int k = 0; k < images[listed].count; k++) if (at >= all[k].from && at < all[k].to) { name = all[k].name; off = at - all[k].base; break; }
        char line[96];
        size_t n = put(line, 0, "  ");
        n = put(line, n, name);
        n = put(line, n, "+0x");
        n = put_number(line, n, off, 16);
        line[n++] = '\n';
        if (write(2, line, n) < 0) return;
    }
}

static void say_time(void) {
    char line[64];
    size_t n = put(line, 0, "gearapp time: ");
    n = put_number(line, n, (unsigned long long)time(NULL), 10);
    line[n++] = '\n';
    if (write(2, line, n) < 0) return;
}

static pthread_t main_thread;
static time_t begun;

static void say_detail(int sig, const siginfo_t *info) {
    char line[128];
    size_t n = put(line, 0, "gearapp detail: ");
    if (sig == SIGSEGV || sig == SIGBUS) {
        n = put(line, n, "at 0x");
        n = put_number(line, n, (uintptr_t)info->si_addr, 16);
        n = put(line, n, ", ");
    }
    n = put(line, n, pthread_equal(pthread_self(), main_thread) ? "main thread, after " : "another thread, after ");
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    n = put_number(line, n, (unsigned long long)(t.tv_sec - begun), 10);
    n = put(line, n, " s\n");
    if (write(2, line, n) < 0) return;
}

static void on_crash(int sig, siginfo_t *info, void *unused) {
    (void)unused;
    char head[] = "gearapp crash: signal 00\n";
    head[22] = (char)('0' + sig / 10 % 10);
    head[23] = (char)('0' + sig % 10);
    // Should this get stuck after all, the app still ends.
    signal(SIGALRM, SIG_DFL);
    alarm(10);
    if (write(2, head, sizeof head - 1) > 0) {
        say_detail(sig, info);
        say_time();
        void *frames[64];
        say_calls(frames, backtrace(frames, 64));
    }
    // The handler is gone by now (SA_RESETHAND), so the system does what it does without it.
    raise(sig);
}

static void on_hang(int sig) {
    (void)sig;
    void *frames[32];
    say_calls(frames, backtrace(frames, 32));
}

static void say(const char *s) {
    if (write(2, s, strlen(s)) < 0) logs = 0;
}

static void *watch(void *unused) {
    int last = 0, quiet = 0;
    for (;;) {
        // The seconds a computer sleeps do not count, as this sleeps with it.
        sleep(1);
        int now = beats;
        if (now != last || !watched) {
            if (quiet >= HANG_S) say("gearapp hang over\n");
            last = now;
            quiet = 0;
        } else if (++quiet == HANG_S) {
            say("gearapp hang: the main loop is silent\n");
            say_time();
            pthread_kill(main_thread, SIGUSR2);
        }
    }
    return unused;
}

void gearapp_report_beat(int32_t on) {
    static int started;
    beats++;
    watched = on;
    if (started || !on || !logs) return;
    started = 1;
    // By now what the window needs is loaded too.
    list_images();
    struct sigaction act = { .sa_handler = on_hang, .sa_flags = SA_RESTART };
    sigemptyset(&act.sa_mask);
    sigaction(SIGUSR2, &act, NULL);
    pthread_t t;
    if (pthread_create(&t, NULL, watch, NULL) == 0) pthread_detach(t);
}

int32_t gearapp_report_log(const uint8_t *path, uint64_t len) {
    char name[4096];
    if (!len || len >= sizeof name) return 0;
    memcpy(name, path, len);
    name[len] = 0;
    int fd = open(name, O_WRONLY | O_CREAT | O_TRUNC | O_APPEND | O_CLOEXEC, 0600);
    if (fd < 0) return 0;
    // Somebody who started it from a terminal keeps reading there.
    if (!isatty(2)) logs = dup2(fd, 2) == 2;
    close(fd);
    main_thread = pthread_self();
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    begun = t.tv_sec;
    // The first call loads a library, which a handler must not do.
    void *warm[1];
    backtrace(warm, 1);
    list_images();
    // A stack that overflowed has no room for the handler.
    static char room[65536];
    stack_t stack = { .ss_sp = room, .ss_size = sizeof room };
    sigaltstack(&stack, NULL);
    struct sigaction act = { .sa_sigaction = on_crash, .sa_flags = SA_SIGINFO | SA_RESETHAND | SA_NODEFER | SA_ONSTACK };
    sigemptyset(&act.sa_mask);
    for (int i = 0; i < 5; i++) sigaction((int[]){ SIGSEGV, SIGBUS, SIGILL, SIGFPE, SIGABRT }[i], &act, NULL);
    return 1;
}

void gearapp_report_note(const uint8_t *text, uint64_t len) {
    if (logs && write(2, text, len) < 0) logs = 0;
}

// Empties the file; what it had to say is written again by the caller.
int32_t gearapp_report_fresh(void) { return logs && ftruncate(2, 0) == 0; }

// What macOS knows by this name, as "hw.model". Returns the length.
int32_t gearapp_report_fact(const uint8_t *what, uint64_t len, uint8_t *to, uint64_t room) {
#if defined(__APPLE__)
    char name[128];
    size_t n = (size_t)room;
    if (!len || len >= sizeof name) return 0;
    memcpy(name, what, len);
    name[len] = 0;
    if (sysctlbyname(name, to, &n, NULL, 0) != 0 || !n) return 0;
    return (int32_t)(to[n - 1] ? n : n - 1);
#else
    (void)what; (void)len; (void)to; (void)room;
    return 0;
#endif
}

// The function at "gearapp+0x12" of an earlier run, which had the same files of code: "draw_page + 120". 0 without a name.
int32_t gearapp_report_name(const uint8_t *place, uint64_t len, uint8_t *to, uint64_t room) {
    char text[96];
    if (!len || len >= sizeof text) return 0;
    memcpy(text, place, len);
    text[len] = 0;
    char *cut = strstr(text, "+0x");
    if (!cut) return 0;
    *cut = 0;
    uintptr_t off = (uintptr_t)strtoull(cut + 3, NULL, 16);
    const struct image *all = images[listed].all;
    for (int i = 0; i < images[listed].count; i++) {
        if (strcmp(all[i].name, text)) continue;
        uintptr_t at = all[i].base + off;
        Dl_info info;
        if (at < all[i].from || at >= all[i].to || !dladdr((void *)at, &info) || !info.dli_sname) return 0;
        int n = snprintf((char *)to, (size_t)room, "%s + %llu", info.dli_sname, (unsigned long long)(at - (uintptr_t)info.dli_saddr));
        return n > 0 && (uint64_t)n < room ? n : 0;
    }
    return 0;
}

int32_t gearapp_report_copy(const uint8_t *text, uint64_t len) {
#if defined(__APPLE__)
    FILE *to = popen("/usr/bin/pbcopy", "w");
#else
    FILE *to = popen("wl-copy 2>/dev/null || xclip -selection clipboard 2>/dev/null", "w");
#endif
    if (!to) return 0;
    int all = fwrite(text, 1, len, to) == len;
    return pclose(to) == 0 && all;
}
#endif

// Stops the main loop, to try that as well.
void gearapp_report_hang(void) { for (;;) { volatile int i = 0; (void)i; } }

// Ends the app like a real fault, to try all of this.
void gearapp_report_crash(void) { *(volatile int *)(uintptr_t)16 = 1; }
