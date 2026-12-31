// Linux lets only root talk to a HID device until a rule of udev says otherwise: src/devices/access.blood.
#include <errno.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <unistd.h>

// 1 when the system keeps this account from the device at `path`, like /dev/hidraw3.
int32_t gearapp_usb_barred(const uint8_t *path, uint64_t len) {
    char name[256];
    if (len == 0 || len >= sizeof name) return 0;
    memcpy(name, path, len);
    name[len] = 0;
    return access(name, R_OK | W_OK) != 0 && (errno == EACCES || errno == EPERM);
}
