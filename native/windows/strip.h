// The battery strip on the taskbar, next to the notification area or at the other end of it, and the panel its "more" button opens.
#pragma once
#include <windows.h>
#include <stdbool.h>

#define STRIP_MAX 8
#define STRIP_PIN 0xff
#define STRIP_AFTER WM_EXITSIZEMOVE

typedef struct {
    bool    keyboard, online, charging;
    bool    hidden;   // The user put it behind the "more" button.
    bool    more;     // Not a device: the button that stands for those without room.
    int     battery;  // Percent, -1 when unknown.
    int     device;   // The number the app gave it.
    wchar_t name[128], detail[128];
} StripItem;

typedef struct { wchar_t open[64], rescan[64], settings[64], more[64]; } StripText;
typedef enum { STRIP_RIGHT, STRIP_LEFT } StripSide;

// Shows the devices with a known battery, or takes the strip away when there are none. `owner` then receives `message`
// with the place on the screen in wparam and the event in the low word of lparam: WM_LBUTTONUP with the device
// in the high word, WM_CONTEXTMENU with the device counted from 1 there or 0 beside them, WM_COMMAND with a PanelAction in the high word, or WM_MOVE: the device in the
// low byte of the high word was dragged in front of the one in its high byte, STRIP_AFTER the same behind it, or with STRIP_PIN there it goes behind
// the "more" button or comes back from it.
void strip_show(const StripItem *items, int count, const StripText *text, StripSide side, HWND owner, UINT message);
// Where the strip would be while there is none, `wide` pixels of it.
bool strip_place(int wide, RECT *out);
void strip_close(void);

typedef enum { PANEL_OPEN, PANEL_RESCAN, PANEL_SETTINGS } PanelAction;

// The panel lives on the thread of the strip, which calls all of these.
void panel_toggle(RECT from, RECT bar);
void panel_show(const StripItem *items, int count, const StripText *text, bool light, bool calm, int dpi);
bool panel_step(float dt);  // Draws one frame. Returns whether there is more to come.
bool panel_moving(void);
void panel_drop(void);
void strip_tell(POINT at, WORD event, int value);
void strip_invite(bool on);  // Lights the place where a device from the panel can be dropped.
