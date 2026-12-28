// What an error report needs from the system: a file that takes the last words of a crash, and the clipboard.
// Blood writes the reason and the line of a trap to stderr; an app without a terminal has none, so it goes to a file.
#include <stdint.h>
#include <stdio.h>
#include <string.h>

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

int32_t gearapp_report_log(const uint8_t *path, uint64_t len) {
    static wchar_t wide[32768];
    int n = len && len < 32000 ? MultiByteToWideChar(CP_UTF8, 0, (const char *)path, (int)len, wide, 32767) : 0;
    if (n <= 0) return 0;
    wide[n] = 0;
    log_file = CreateFileW(wide, GENERIC_WRITE, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, NULL, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, NULL);
    if (log_file == INVALID_HANDLE_VALUE) return 0;
    SetStdHandle(STD_ERROR_HANDLE, log_file);
    SetUnhandledExceptionFilter(on_crash);
    return 1;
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
#include <signal.h>
#include <stdlib.h>
#include <unistd.h>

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

int32_t gearapp_report_log(const uint8_t *path, uint64_t len) {
    char name[4096];
    if (!len || len >= sizeof name) return 0;
    memcpy(name, path, len);
    name[len] = 0;
    int fd = open(name, O_WRONLY | O_CREAT | O_TRUNC | O_CLOEXEC, 0600);
    if (fd < 0) return 0;
    // Somebody who started it from a terminal keeps reading there.
    if (!isatty(2)) dup2(fd, 2);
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

// Ends the app like a real fault, to try all of this.
void gearapp_report_crash(void) { *(volatile int *)(uintptr_t)16 = 1; }
