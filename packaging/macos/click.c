// Clicks in the window of a process, on its item in the menu bar or in the panel of that. For smoke.sh.
// Usage: click <pid> <x> <y>, click <pid> item, or click <pid> panel <x> <y>
#include <ApplicationServices/ApplicationServices.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

int main(int argc, char **argv) {
    if (argc < 3) return 2;
    int pid = atoi(argv[1]), item = !strcmp(argv[2], "item"), panel = !strcmp(argv[2], "panel");
    if (argc < 3 + !item + panel) return 2;
    if (panel) argv++;
    CGRect best = CGRectZero;
    CFArrayRef all = CGWindowListCopyWindowInfo(kCGWindowListOptionOnScreenOnly, kCGNullWindowID);
    for (CFIndex i = 0; all && i < CFArrayGetCount(all); i++) {
        CFDictionaryRef w = CFArrayGetValueAtIndex(all, i);
        int owner = 0;
        CGRect r;
        CFNumberGetValue(CFDictionaryGetValue(w, kCGWindowOwnerPID), kCFNumberIntType, &owner);
        if (owner != pid || !CGRectMakeWithDictionaryRepresentation(CFDictionaryGetValue(w, kCGWindowBounds), &r)) continue;
        printf("window %.0f,%.0f %.0fx%.0f\n", r.origin.x, r.origin.y, r.size.width, r.size.height);
        int bar = r.origin.y < 5 && r.size.height < 45;
        if (bar == item && (!panel || r.size.width < 400) && r.size.width * r.size.height > best.size.width * best.size.height) best = r;
    }
    // From macOS 26 on the item belongs to a process of the system: there it is taken to be where the demo has it.
    if (item && CGRectIsEmpty(best)) best = CGRectMake(CGDisplayBounds(CGMainDisplayID()).size.width - 420, 0, 213, 24);
    if (CGRectIsEmpty(best)) return 1;
    CGPoint at = item ? CGPointMake(CGRectGetMidX(best), CGRectGetMidY(best)) : CGPointMake(best.origin.x + atof(argv[2]), best.origin.y + atof(argv[3]));
    CGEventType steps[] = { kCGEventMouseMoved, kCGEventLeftMouseDown, kCGEventLeftMouseUp };
    for (int i = 0; i < 3; i++) {
        CGEventRef e = CGEventCreateMouseEvent(NULL, steps[i], at, kCGMouseButtonLeft);
        CGEventPost(kCGHIDEventTap, e);
        CFRelease(e);
        usleep(120000);
    }
    return 0;
}
