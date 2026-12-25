// Clicks in the window of a process, or on its item in the menu bar. For smoke.sh.
// Usage: click <pid> <x> <y>, or click <pid> item
#include <ApplicationServices/ApplicationServices.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

int main(int argc, char **argv) {
    if (argc < 3) return 2;
    int pid = atoi(argv[1]), item = !strcmp(argv[2], "item");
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
        if (bar == item && r.size.width * r.size.height > best.size.width * best.size.height) best = r;
    }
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
