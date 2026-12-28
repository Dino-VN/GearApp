// The dialogs of Windows to open and to save one file.
#include <windows.h>
#include <commdlg.h>
#include <limits.h>
#include <stdint.h>

static void widen(const uint8_t *s, uint64_t n, wchar_t *out, int room) {
    int got = n && n < 4096 ? MultiByteToWideChar(CP_UTF8, 0, (const char *)s, (int)n, out, room - 1) : 0;
    out[got > 0 ? got : 0] = 0;
}

// The length of the chosen path in `out`, 0 when the dialog was closed, -1 when there was none.
int64_t gearapp_file_dialog(int32_t save, const uint8_t *title, uint64_t title_len, const uint8_t *name, uint64_t name_len, uint8_t *out, uint64_t room) {
    static wchar_t path[32768];
    wchar_t head[128];
    widen(title, title_len, head, ARRAYSIZE(head));
    widen(name, name_len, path, 260);
    OPENFILENAMEW o = { .lStructSize = sizeof o, .hwndOwner = GetActiveWindow(), .lpstrFilter = L"JSON (*.json)\0*.json\0", .lpstrFile = path,
                        .nMaxFile = ARRAYSIZE(path), .lpstrTitle = head, .lpstrDefExt = L"json",
                        .Flags = OFN_EXPLORER | OFN_NOCHANGEDIR | OFN_HIDEREADONLY | OFN_PATHMUSTEXIST | (save ? OFN_OVERWRITEPROMPT : OFN_FILEMUSTEXIST) };
    if (!(save ? GetSaveFileNameW(&o) : GetOpenFileNameW(&o))) return CommDlgExtendedError() ? -1 : 0;
    int n = WideCharToMultiByte(CP_UTF8, 0, path, -1, (char *)out, room > INT_MAX ? INT_MAX : (int)room, NULL, NULL);
    return n > 1 ? n - 1 : -1;
}
