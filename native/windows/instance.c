// The lock behind "one GearApp per user". The port file alone leaves a gap: two launches in the same
// moment both find no running app. Windows drops the lock when its process ends, however it ends.
#include <windows.h>
#include <stdint.h>

static HANDLE   g_lock;
static uint64_t g_name;
static SRWLOCK  g_guard = SRWLOCK_INIT;

static int32_t claim(const uint8_t *path, uint64_t len) {
    uint64_t hash = 14695981039346656037u;
    for (uint64_t i = 0; i < len; i++) hash = (hash ^ path[i]) * 1099511628211u;
    if (g_lock && g_name == hash) return 1;
    wchar_t name[64];
    wsprintfW(name, L"Local\\GearApp-%08x%08x", (unsigned)(hash >> 32), (unsigned)hash);
    HANDLE lock = CreateMutexW(NULL, FALSE, name);
    // Without a lock the port file still does its part.
    if (!lock) return GetLastError() == ERROR_ACCESS_DENIED ? 0 : 1;
    if (GetLastError() == ERROR_ALREADY_EXISTS) {
        CloseHandle(lock);
        return 0;
    }
    if (g_lock) CloseHandle(g_lock);
    g_lock = lock;
    g_name = hash;
    return 1;
}

// Claims the lock named after `path`. Returns 1 when this process has it, 0 when another one does.
int32_t gearapp_instance_claim(const uint8_t *path, uint64_t len) {
    AcquireSRWLockExclusive(&g_guard);
    int32_t got = claim(path, len);
    ReleaseSRWLockExclusive(&g_guard);
    return got;
}

void gearapp_instance_release(void) {
    AcquireSRWLockExclusive(&g_guard);
    if (g_lock) CloseHandle(g_lock);
    g_lock = NULL;
    ReleaseSRWLockExclusive(&g_guard);
}

// Lets the running app `pid` come to the front. Only the program the user just started may allow that.
void gearapp_instance_yield(uint64_t pid) { AllowSetForegroundWindow((DWORD)pid); }

// Whether no process has the id `pid`. 0 when Windows does not tell.
int32_t gearapp_instance_gone(uint64_t pid) {
    HANDLE process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, FALSE, (DWORD)pid);
    if (!process) return GetLastError() == ERROR_INVALID_PARAMETER;
    // One that ended stays known while another program holds on to it.
    DWORD code = STILL_ACTIVE;
    GetExitCodeProcess(process, &code);
    CloseHandle(process);
    return code != STILL_ACTIVE;
}
