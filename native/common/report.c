// What an error report needs from the system: a file that takes the last words of a crash, and the clipboard.
// Blood writes the reason and the line of a trap to stderr; an app without a terminal has none, so it goes to a file.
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

static LONG WINAPI on_crash(EXCEPTION_POINTERS *e) {
    static volatile LONG once;
    if (InterlockedExchange(&once, 1)) return EXCEPTION_CONTINUE_SEARCH;
    char head[64];
    snprintf(head, sizeof head, "gearapp crash: 0x%08lx at ", e->ExceptionRecord->ExceptionCode);
    say_place(head, e->ExceptionRecord->ExceptionAddress);
    void *frames[32];
    USHORT n = CaptureStackBackTrace(0, 32, frames, NULL);
    for (USHORT i = 0; i < n; i++) say_place("  ", frames[i]);
    return EXCEPTION_CONTINUE_SEARCH;
}

static DWORD main_id;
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
    main_id = GetCurrentThreadId();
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
#include <execinfo.h>
#include <fcntl.h>
#include <pthread.h>
#include <signal.h>
#include <stdlib.h>
#include <unistd.h>

static int logs;

static void on_crash(int sig) {
    char head[] = "gearapp crash: signal 00\n";
    head[22] = (char)('0' + sig / 10 % 10);
    head[23] = (char)('0' + sig % 10);
    if (write(2, head, sizeof head - 1) > 0) {
        void *frames[32];
        backtrace_symbols_fd(frames, backtrace(frames, 32), 2);
    }
    // The handler is gone by now (SA_RESETHAND), so the system does what it does without it.
    raise(sig);
}

static pthread_t main_thread;

static void on_hang(int sig) {
    (void)sig;
    void *frames[32];
    backtrace_symbols_fd(frames, backtrace(frames, 32), 2);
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
    main_thread = pthread_self();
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
    int fd = open(name, O_WRONLY | O_CREAT | O_TRUNC | O_CLOEXEC, 0600);
    if (fd < 0) return 0;
    // Somebody who started it from a terminal keeps reading there.
    if (!isatty(2)) logs = dup2(fd, 2) == 2;
    close(fd);
    // The first call loads a library, which a handler must not do.
    void *warm[1];
    backtrace(warm, 1);
    // A stack that overflowed has no room for the handler.
    static char room[65536];
    stack_t stack = { .ss_sp = room, .ss_size = sizeof room };
    sigaltstack(&stack, NULL);
    struct sigaction act = { .sa_handler = on_crash, .sa_flags = SA_RESETHAND | SA_NODEFER | SA_ONSTACK };
    sigemptyset(&act.sa_mask);
    for (int i = 0; i < 5; i++) sigaction((int[]){ SIGSEGV, SIGBUS, SIGILL, SIGFPE, SIGABRT }[i], &act, NULL);
    return 1;
}

void gearapp_report_note(const uint8_t *text, uint64_t len) {
    if (logs && write(2, text, len) < 0) logs = 0;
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
