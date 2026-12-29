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
