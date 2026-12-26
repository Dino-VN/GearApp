// Whether a HID device came or went, asked of Windows alone. Listing them through hidapi reads the
// names of every device over USB each time, which can hold up the movements of a wireless mouse.
#include <windows.h>
#include <cfgmgr32.h>
#include <stdlib.h>

static const GUID HID_INTERFACE = {0x4d1e55b2, 0xf16f, 0x11cf, {0x88, 0xcb, 0x00, 0x11, 0x11, 0x00, 0x00, 0x30}};

// A number for the list of HID interfaces present now. 0 when Windows does not tell.
unsigned long long gearapp_usb_mark(void) {
    for (int turn = 0; turn < 4; turn++) {
        ULONG size = 0;
        if (CM_Get_Device_Interface_List_SizeW(&size, (GUID *)&HID_INTERFACE, NULL, CM_GET_DEVICE_INTERFACE_LIST_PRESENT) != CR_SUCCESS || size == 0) return 0;
        wchar_t *list = calloc(size, sizeof(wchar_t));
        if (!list) return 0;
        CONFIGRET got = CM_Get_Device_Interface_ListW((GUID *)&HID_INTERFACE, NULL, list, size, CM_GET_DEVICE_INTERFACE_LIST_PRESENT);
        unsigned long long sum = 0;
        // The order may change, so every path counts for itself.
        if (got == CR_SUCCESS) for (wchar_t *p = list; *p; p += wcslen(p) + 1) {
            unsigned long long h = 14695981039346656037ull;
            for (wchar_t *c = p; *c; c++) h = (h ^ *c) * 1099511628211ull;
            sum += h;
        }
        free(list);
        if (got == CR_SUCCESS) return sum | 1;
        // It grew in between.
        if (got != CR_BUFFER_SMALL) return 0;
    }
    return 0;
}

// Milliseconds since the last input of any mouse or keyboard.
unsigned long long gearapp_usb_idle(void) {
    LASTINPUTINFO last = {sizeof last, 0};
    return GetLastInputInfo(&last) ? GetTickCount() - last.dwTime : 0;
}
