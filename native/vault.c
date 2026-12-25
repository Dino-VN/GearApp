// The key of the 3D models inside a packaged app. scripts/vault-key.py writes vault_shares.inc before
// a release build: the key split into shares, new ones each time, so the file never holds it in one
// piece. Without that file the app reads the key from the environment, as during development.
#include <stdint.h>
#include <string.h>

#if __has_include("vault_shares.inc")
#include "vault_shares.inc"

int32_t gearapp_vault_key(uint8_t *out) {
    const volatile uint8_t *a = SHARE_A, *b = SHARE_B, *c = SHARE_C, *turn = TURNS, *add = ADDS, *slot = SLOTS;
    for (int i = 0; i < 32; i++) {
        uint8_t v = c[i] ^ a[i], r = turn[i] & 7;
        v = (uint8_t)(v >> r | v << (8 - r));
        out[slot[i]] = (uint8_t)(v - add[i]) ^ b[i];
    }
    return 1;
}
#else
int32_t gearapp_vault_key(uint8_t *out) {
    (void)out;
    return 0;
}
#endif

// A model `slug` inside the program, or NULL. On Windows packaging/windows/brand.ps1 puts them there,
// because the updater replaces only gearapp.exe; a macOS bundle holds them as files.
#ifdef _WIN32
#include <windows.h>
int64_t gearapp_vault_model(const char *slug, uint64_t slug_len, uint8_t *out, uint64_t room) {
    wchar_t name[64];
    if (slug_len >= 64) return 0;
    for (uint64_t i = 0; i < slug_len; i++) name[i] = slug[i] >= 'a' && slug[i] <= 'z' ? slug[i] - 32 : slug[i];
    name[slug_len] = 0;
    HRSRC at = FindResourceW(NULL, name, MAKEINTRESOURCEW(10));
    HGLOBAL data = at ? LoadResource(NULL, at) : NULL;
    const uint8_t *from = data ? LockResource(data) : NULL;
    uint64_t size = from ? SizeofResource(NULL, at) : 0;
    if (size == 0 || size > room) return 0;
    memcpy(out, from, size);
    return (int64_t)size;
}
#else
int64_t gearapp_vault_model(const char *slug, uint64_t slug_len, uint8_t *out, uint64_t room) {
    (void)slug; (void)slug_len; (void)out; (void)room;
    return 0;
}
#endif
