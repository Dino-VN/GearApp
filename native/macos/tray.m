// The item in the menu bar of macOS, and the glass panel that grows out of it.
//
// The item shows a symbol and the level of every device. On a click the symbols drop out of the menu bar and land in the
// rings of the panel, which grows below them on the liquid glass of macOS 26 or the blurred material of older versions;
// closing goes the same way back. A right click opens a menu. Rings can be dragged into another order. The small button
// of a ring, a right click or dragging it below the others hides a device: it leaves the menu bar and waits in a part of
// the panel that opens with a click.
//
// Same interface as native/windows/tray.c. Everything runs on the main thread: Blood's event loop delivers the events and timers.
#import <Cocoa/Cocoa.h>
#import <CoreImage/CoreImage.h>
#import <QuartzCore/QuartzCore.h>
#include <malloc/malloc.h>
#include <math.h>
#include <stdbool.h>
#include <stdint.h>
#include "tray_icon.h"

enum { ACT_OPEN = 1, ACT_RESCAN = 2, ACT_QUIT = 4, ACT_SETTINGS = 8 };
#define ACT_DEVICE 256ull       // Times the place of a device, counted from 1.
#define ACT_PIN    (1ull << 33) // The device in the byte at bit 16 is hidden or comes back.
#define ACT_MOVE   (1ull << 32) // The device in the byte at bit 16 goes before the one in the byte at bit 24.
#define ACT_AFTER  (1ull << 34) // Behind it instead.
enum { LABEL_THEME, LABEL_TIP, LABEL_OPEN, LABEL_RESCAN, LABEL_SETTINGS, LABEL_QUIT, LABEL_EMPTY, LABEL_STRIP, LABEL_RESCAN_SHORT, LABEL_MORE, LABEL_UNPIN, LABEL_HIDDEN, LABEL_HIDE, LABEL_SHOW, LABELS };

static const CGFloat PAD = 18, RING = 92, CELL = 142, FOOT = 34, FOLD = 30, IN_ITEM = 12.5;
static const NSUInteger COLUMNS = 3, MOST = 8, IN_BAR = 4;

typedef struct { CGFloat at, to, speed; } Spring;

// How many times slower everything moves, to look at the motion in a film of the demo: GEARAPP_SLOW.
static CGFloat slower(void) {
    static CGFloat times;
    if (times == 0) times = MAX(1, getenv("GEARAPP_SLOW") ? atof(getenv("GEARAPP_SLOW")) : 1);
    return times;
}

static BOOL calm(void) { return NSWorkspace.sharedWorkspace.accessibilityDisplayShouldReduceMotion; }

// Returns whether it still moves.
static bool pull(Spring *s, CGFloat dt, CGFloat near, CGFloat force, CGFloat drag) {
    if (calm()) *s = (Spring){ s->to, s->to, 0 };
    for (int i = 0; i < 4; i++) {
        s->speed += ((s->to - s->at) * force - s->speed * drag) * dt / 4;
        s->at += s->speed * dt / 4;
    }
    if (fabs(s->to - s->at) < near && fabs(s->speed) < near * 12) *s = (Spring){ s->to, s->to, 0 };
    return s->at != s->to;
}

static bool step(Spring *s, CGFloat dt, CGFloat near, CGFloat drag) { return pull(s, dt, near, 220, drag); }

static Spring still(CGFloat at) { return (Spring){ at, at, 0 }; }

static CGFloat unit(CGFloat v) { return fmin(fmax(v, 0), 1); }
static CGFloat mix(CGFloat a, CGFloat b, CGFloat t) { return a + (b - a) * t; }

@interface GearDevice : NSObject
@property BOOL keyboard, selected, online, charging, hidden;
@property NSInteger battery;  // Percent, -1 when unknown.
@property NSInteger number;  // What the app calls it, for as long as it runs.
@property(copy) NSString *name, *detail;
@property CGFloat spot;  // The middle of its symbol in the image of the item, -1 without one.
- (NSString *)symbol;
- (CGFloat)size;  // Of the symbol in the ring.
- (CGFloat)lift;  // From the middle of the ring up to the symbol.
- (BOOL)low;
@end
@implementation GearDevice
- (NSString *)symbol { return self.keyboard ? @"keyboard" : @"computermouse"; }
- (CGFloat)size { return self.battery >= 0 ? 19 : 24; }
- (CGFloat)lift { return self.battery >= 0 ? 13 : 0; }
- (BOOL)low { return self.battery >= 0 && self.battery <= 20 && !self.charging; }
@end

@interface GearTray : NSObject <NSWindowDelegate>
@property(strong) NSStatusItem *item;
@property(strong) NSArray<GearDevice *> *devices;
@property(strong) NSArray<NSString *> *labels;
@property(copy) NSString *text;
@property uint64_t chosen;
- (void)choose:(uint64_t)action;
- (void)close;
- (void)dragged:(NSView *)ring by:(CGFloat)x and:(CGFloat)y done:(BOOL)done;
- (void)hide:(NSView *)ring;
- (void)take:(NSString *)text;
- (void)remove;
- (BOOL)owns:(NSWindow *)w;
@end
static GearTray *g_tray;

static NSImage *symbol(NSString *name, CGFloat size, NSFontWeight weight) {
    NSImage *image = [NSImage imageWithSystemSymbolName:name accessibilityDescription:nil];
    return [image imageWithSymbolConfiguration:[NSImageSymbolConfiguration configurationWithPointSize:size weight:weight]];
}

// Draws a symbol around `middle` in one colour.
static void draw_scaled(NSString *name, CGFloat size, CGFloat scale, NSPoint middle, NSColor *color) {
    NSImage *image = symbol(name, size, NSFontWeightMedium);
    if (!image) return;
    NSSize s = image.size;
    NSImage *tinted = [NSImage imageWithSize:s flipped:NO drawingHandler:^BOOL(NSRect r) {
        [image drawInRect:r];
        [color set];
        NSRectFillUsingOperation(r, NSCompositingOperationSourceAtop);
        return YES;
    }];
    NSSize to = { s.width * scale, s.height * scale };
    [tinted drawInRect:NSMakeRect(middle.x - to.width / 2, middle.y - to.height / 2, to.width, to.height) fromRect:NSZeroRect operation:NSCompositingOperationSourceOver fraction:1 respectFlipped:YES hints:nil];
}

static void draw_symbol(NSString *name, CGFloat size, NSPoint middle, NSColor *color) { draw_scaled(name, size, 1, middle, color); }

static void draw_text(NSString *text, NSFont *font, NSColor *color, NSRect r) {
    NSMutableParagraphStyle *p = [NSMutableParagraphStyle new];
    p.alignment = NSTextAlignmentCenter;
    p.lineBreakMode = NSLineBreakByTruncatingTail;
    [text drawInRect:r withAttributes:@{ NSFontAttributeName: font, NSForegroundColorAttributeName: color, NSParagraphStyleAttributeName: p }];
}

// ---- What the panel holds

@interface GearRing : NSButton
@property(strong) GearDevice *device;
@property Spring level, x, y, seen;
@property BOOL hovered, held;
@property BOOL away;  // Its symbol is on the way from or to the menu bar.
@end
@implementation GearRing
- (BOOL)isFlipped { return YES; }
- (BOOL)acceptsFirstMouse:(NSEvent *)event { (void)event; return YES; }
- (void)updateTrackingAreas {
    [super updateTrackingAreas];
    for (NSTrackingArea *a in self.trackingAreas.copy) [self removeTrackingArea:a];
    [self addTrackingArea:[[NSTrackingArea alloc] initWithRect:self.bounds options:NSTrackingMouseEnteredAndExited | NSTrackingActiveAlways owner:self userInfo:nil]];
}
- (void)mouseEntered:(NSEvent *)event { (void)event; self.hovered = YES; self.needsDisplay = YES; }
- (void)mouseExited:(NSEvent *)event { (void)event; self.hovered = NO; self.needsDisplay = YES; }
// The small button that hides the device or brings it back.
- (NSRect)eye { return NSMakeRect(self.bounds.size.width - 34, 6, 26, 26); }
// A click opens the device, a longer way moves it.
- (void)mouseDown:(NSEvent *)event {
    if (NSPointInRect([self convertPoint:event.locationInWindow fromView:nil], self.eye)) {
        NSEvent *up = [self.window nextEventMatchingMask:NSEventMaskLeftMouseUp];
        if (up && NSPointInRect([self convertPoint:up.locationInWindow fromView:nil], self.eye)) [g_tray hide:self];
        return;
    }
    NSPoint from = event.locationInWindow, origin = self.frame.origin;
    self.held = NO;
    for (;;) {
        NSEvent *e = [self.window nextEventMatchingMask:NSEventMaskLeftMouseDragged | NSEventMaskLeftMouseUp];
        if (!e) break;
        CGFloat dx = e.locationInWindow.x - from.x, dy = from.y - e.locationInWindow.y;
        if (e.type == NSEventTypeLeftMouseUp) break;
        if (!self.held && hypot(dx, dy) < 4) continue;
        self.held = YES;
        [g_tray dragged:self by:origin.x + dx and:origin.y + dy done:NO];
    }
    if (self.held) {
        self.held = NO;
        [g_tray dragged:self by:0 and:0 done:YES];
    } else {
        [self performClick:nil];
    }
}
- (void)rightMouseDown:(NSEvent *)event { (void)event; [g_tray hide:self]; }
- (void)drawFocusRingMask { NSRectFill(self.focusRingMaskBounds); }
- (NSRect)focusRingMaskBounds { return NSInsetRect(self.bounds, 4, 2); }
- (void)drawRect:(NSRect)dirty {
    (void)dirty;
    GearDevice *d = self.device;
    NSRect b = self.bounds;
    if (self.hovered || self.held || self.highlighted) {
        [[NSColor.labelColor colorWithAlphaComponent:self.highlighted ? 0.12 : 0.07] set];
        [[NSBezierPath bezierPathWithRoundedRect:NSInsetRect(b, 2, 0) xRadius:18 yRadius:18] fill];
    }
    CGFloat dim = d.online ? 1 : 0.5;
    NSColor *ink = [NSColor.labelColor colorWithAlphaComponent:dim];
    NSColor *tint = [d.low ? NSColor.systemRedColor : d.charging ? NSColor.systemGreenColor : NSColor.labelColor colorWithAlphaComponent:dim];
    NSPoint c = { NSMidX(b), 8 + RING / 2 };
    NSBezierPath *track = [NSBezierPath bezierPathWithOvalInRect:NSMakeRect(c.x - 41, c.y - 41, 82, 82)];
    track.lineWidth = 7;
    [[NSColor.labelColor colorWithAlphaComponent:0.15] set];
    [track stroke];
    CGFloat part = unit(self.level.at / 100);
    if (part > 0) {
        // The view is flipped, so growing angles run clockwise on the screen.
        NSBezierPath *arc = [NSBezierPath bezierPath];
        [arc appendBezierPathWithArcWithCenter:c radius:41 startAngle:-90 endAngle:-90 + 360 * fmin(part, 0.9999) clockwise:NO];
        arc.lineWidth = 7;
        arc.lineCapStyle = NSLineCapStyleRound;
        [tint set];
        [arc stroke];
    }
    if (!self.away) draw_symbol(d.symbol, d.size, NSMakePoint(c.x, c.y - d.lift), ink);
    if (d.battery >= 0) {
        NSString *level = [NSString stringWithFormat:@"%ld%%", lround(unit(self.level.at / 100) * 100)];
        draw_text(level, [NSFont monospacedDigitSystemFontOfSize:18 weight:NSFontWeightSemibold], tint, NSMakeRect(c.x - 40, c.y - 1, 80, 23));
    }
    if (self.hovered && !self.held) {
        [[NSColor.labelColor colorWithAlphaComponent:0.12] set];
        [[NSBezierPath bezierPathWithOvalInRect:self.eye] fill];
        draw_symbol(d.hidden ? @"eye" : @"eye.slash", 11, NSMakePoint(NSMidX(self.eye), NSMidY(self.eye)), NSColor.labelColor);
    }
    if (d.charging) draw_symbol(@"bolt.fill", 9, NSMakePoint(c.x, c.y + 27), tint);
    draw_text(d.name, [NSFont systemFontOfSize:12.5 weight:NSFontWeightMedium], ink, NSMakeRect(4, 8 + RING + 6, b.size.width - 8, 17));
    draw_text(d.detail, [NSFont systemFontOfSize:11.5], [NSColor.labelColor colorWithAlphaComponent:0.7 * dim], NSMakeRect(4, 8 + RING + 22, b.size.width - 8, 16));
}
@end

@interface GearPill : NSButton
@property BOOL hovered;
@property(copy) NSString *mark;  // A symbol behind the title; such a button has no ground of its own.
@end
@implementation GearPill
- (BOOL)acceptsFirstMouse:(NSEvent *)event { (void)event; return YES; }
- (void)updateTrackingAreas {
    [super updateTrackingAreas];
    for (NSTrackingArea *a in self.trackingAreas.copy) [self removeTrackingArea:a];
    [self addTrackingArea:[[NSTrackingArea alloc] initWithRect:self.bounds options:NSTrackingMouseEnteredAndExited | NSTrackingActiveAlways owner:self userInfo:nil]];
}
- (void)mouseEntered:(NSEvent *)event { (void)event; self.hovered = YES; self.needsDisplay = YES; }
- (void)mouseExited:(NSEvent *)event { (void)event; self.hovered = NO; self.needsDisplay = YES; }
- (void)drawFocusRingMask { [[NSBezierPath bezierPathWithRoundedRect:self.bounds xRadius:self.bounds.size.height / 2 yRadius:self.bounds.size.height / 2] fill]; }
- (NSRect)focusRingMaskBounds { return self.bounds; }
- (void)drawRect:(NSRect)dirty {
    (void)dirty;
    NSRect b = self.bounds;
    CGFloat ground = self.highlighted ? 0.24 : self.hovered ? 0.18 : 0.11, high = b.size.height;
    if (self.mark) ground -= 0.11;
    [[NSColor.labelColor colorWithAlphaComponent:ground] set];
    [[NSBezierPath bezierPathWithRoundedRect:b xRadius:high / 2 yRadius:high / 2] fill];
    NSFont *font = [NSFont systemFontOfSize:self.mark ? 11.5 : 12.5 weight:self.mark ? NSFontWeightMedium : NSFontWeightSemibold];
    NSColor *ink = self.mark ? [NSColor.labelColor colorWithAlphaComponent:0.7] : NSColor.labelColor;
    CGFloat aside = self.mark ? 14 : 0;
    draw_text(self.title, font, ink, NSMakeRect(6, floor((high - 17) / 2) + (self.mark ? 1 : 0), b.size.width - 12 - aside, 17));
    if (!self.mark) return;
    CGFloat text = [self.title sizeWithAttributes:@{ NSFontAttributeName: font }].width;
    draw_symbol(self.mark, 9, NSMakePoint((b.size.width - aside + text) / 2 + 10, high / 2), ink);
}
- (BOOL)isFlipped { return YES; }
@end

@interface GearHolder : NSView
@property(copy) NSString *note;  // Said when there is no device.
@end
@implementation GearHolder
- (BOOL)isFlipped { return YES; }
- (void)drawRect:(NSRect)dirty {
    (void)dirty;
    if (self.note) draw_text(self.note, [NSFont systemFontOfSize:12.5], [NSColor.labelColor colorWithAlphaComponent:0.7], NSMakeRect(PAD, 32, self.bounds.size.width - 2 * PAD, 17));
}
@end

// The symbols between the menu bar and their rings, over both.
@interface GearFlight : NSView
@property(copy) void (^draw)(void);
@end
@implementation GearFlight
- (void)drawRect:(NSRect)dirty { (void)dirty; if (self.draw) self.draw(); }
@end

@interface GearPanel : NSPanel
@end
@implementation GearPanel
- (BOOL)canBecomeKeyWindow { return YES; }
- (void)cancelOperation:(id)sender { (void)sender; [g_tray close]; }
@end

// ---- The item and its panel

@implementation GearTray {
    GearPanel *_panel;
    NSView *_glass;
    GearHolder *_holder, *_inside;
    NSMutableArray<GearRing *> *_rings;
    NSMutableArray<GearPill *> *_pills;
    GearPill *_fold;   // Opens the part with the hidden devices.
    NSWindow *_sky;    // Holds the symbols on their way.
    NSTimer *_timer;
    id _outside;
    Spring _grow, _wide;           // How far the panel is open, and the width of the item.
    Spring _broad, _tall, _below;  // The size of the panel, and where the hidden devices begin.
    CGFloat _face;                 // The width of the image in the item.
    BOOL _single;                  // It is the icon of the app, without levels.
    BOOL _all;                     // The hidden devices show too.
    NSTimeInterval _last, _closed, _settle;
    NSUInteger _from;  // Where the dragged ring was in `devices`.
    BOOL _dragging;
    /// The list has other devices since the drag began.
    BOOL _stale;
}

- (instancetype)init {
    if (!(self = [super init])) return nil;
    self.item = [NSStatusBar.systemStatusBar statusItemWithLength:NSVariableStatusItemLength];
    self.item.autosaveName = @"GearApp";
    NSStatusBarButton *b = self.item.button;
    b.target = self;
    b.action = @selector(clicked:);
    b.imagePosition = NSImageOnly;
    [b sendActionOn:NSEventMaskLeftMouseUp | NSEventMaskRightMouseUp];
    // Blood's delegate only brings visible windows back when the icon in the Dock is clicked.
    [NSAppleEventManager.sharedAppleEventManager setEventHandler:self andSelector:@selector(reopen:reply:) forEventClass:kCoreEventClass andEventID:kAEReopenApplication];
    return self;
}

- (void)reopen:(NSAppleEventDescriptor *)event reply:(NSAppleEventDescriptor *)reply {
    (void)event;
    (void)reply;
    [self choose:ACT_OPEN];
}

- (void)choose:(uint64_t)action { self.chosen |= action; }

- (NSString *)label:(NSUInteger)i { return i < self.labels.count ? self.labels[i] : @""; }

// ---- The item

static NSImage *app_icon(void) {
    static NSImage *kept;
    if (kept) return kept;
    NSBitmapImageRep *rep = [[NSBitmapImageRep alloc] initWithBitmapDataPlanes:NULL pixelsWide:44 pixelsHigh:44 bitsPerSample:8 samplesPerPixel:4 hasAlpha:YES isPlanar:NO colorSpaceName:NSDeviceRGBColorSpace bytesPerRow:176 bitsPerPixel:32];
    unsigned char *to = rep.bitmapData;
    for (int i = 0; i < 44 * 44; i++) {
        to[i * 4] = to[i * 4 + 1] = to[i * 4 + 2] = 0;
        to[i * 4 + 3] = TRAY_COVER[i];
    }
    NSImage *image = [[NSImage alloc] initWithSize:NSMakeSize(18, 18)];
    [image addRepresentation:rep];
    return kept = image;
}

// A symbol and a number per device, as one image that takes the colour of the menu bar. While the panel is open the
// symbols are in there, and an arrow takes their place.
- (NSImage *)face {
    NSFont *font = [NSFont monospacedDigitSystemFontOfSize:12.5 weight:NSFontWeightMedium];
    NSDictionary *how = @{ NSFontAttributeName: font, NSForegroundColorAttributeName: NSColor.blackColor };
    NSMutableArray<GearDevice *> *shown = [NSMutableArray array];
    BOOL levels = [[self label:LABEL_STRIP] isEqualToString:@"1"];
    for (GearDevice *d in self.devices) {
        d.spot = -1;
        if (levels && d.battery >= 0 && !d.hidden && shown.count < IN_BAR) [shown addObject:d];
    }
    CGFloat width = 0;
    for (GearDevice *d in shown) {
        NSImage *sign = symbol(d.symbol, IN_ITEM, NSFontWeightMedium);
        d.spot = width + sign.size.width / 2;
        width += sign.size.width + 3 + (d.charging ? 9 : 0) + ceil([[NSString stringWithFormat:@"%ld", (long)d.battery] sizeWithAttributes:how].width) + 9;
    }
    width = shown.count ? width - 9 : 18;
    // Without levels all symbols come out of the one icon.
    _single = shown.count == 0;
    if (_single) for (GearDevice *d in self.devices) if (!d.hidden) d.spot = width / 2;
    _face = width;
    CGFloat t = unit(_grow.at), rest = unit(1 - t * 4), arrow = unit((t - 0.5) / 0.4);
    BOOL home = _grow.at <= 0 && _grow.to <= 0;
    NSImage *image = [NSImage imageWithSize:NSMakeSize(width, 18) flipped:NO drawingHandler:^BOOL(NSRect r) {
        (void)r;
        if (arrow > 0) draw_symbol(@"chevron.up", 10, NSMakePoint(width / 2, 9), [NSColor.blackColor colorWithAlphaComponent:arrow]);
        if (rest <= 0) return YES;
        if (shown.count == 0) [app_icon() drawInRect:NSMakeRect(0, 0, 18, 18) fromRect:NSZeroRect operation:NSCompositingOperationSourceOver fraction:rest];
        CGFloat x = 0;
        for (GearDevice *d in shown) {
            CGFloat dim = d.online ? 1 : 0.5;
            NSImage *sign = symbol(d.symbol, IN_ITEM, NSFontWeightMedium);
            NSSize s = sign.size;
            if (home) [sign drawInRect:NSMakeRect(x, (18 - s.height) / 2, s.width, s.height) fromRect:NSZeroRect operation:NSCompositingOperationSourceOver fraction:dim];
            x += s.width + 3;
            if (d.charging) {
                NSImage *bolt = symbol(@"bolt.fill", 8, NSFontWeightMedium);
                [bolt drawInRect:NSMakeRect(x, (18 - bolt.size.height) / 2, bolt.size.width, bolt.size.height) fromRect:NSZeroRect operation:NSCompositingOperationSourceOver fraction:rest];
                x += 9;
            }
            NSString *level = [NSString stringWithFormat:@"%ld", (long)d.battery];
            NSDictionary *ink = @{ NSFontAttributeName: font, NSForegroundColorAttributeName: [NSColor.blackColor colorWithAlphaComponent:dim * rest] };
            NSSize size = [level sizeWithAttributes:ink];
            [level drawAtPoint:NSMakePoint(x, (18 - size.height) / 2) withAttributes:ink];
            x += ceil(size.width) + 9;
        }
        return YES;
    }];
    image.template = YES;
    return image;
}

- (void)showItem {
    NSStatusBarButton *b = self.item.button;
    b.image = [self face];
    b.toolTip = [[self label:LABEL_TIP] stringByReplacingOccurrencesOfString:@"\r" withString:@"\n"];
    b.accessibilityLabel = b.toolTip;
    _wide.to = ceil(_face) + 14;
    if (_wide.at == 0) _wide = still(_wide.to);
    self.item.length = fmax(_wide.at, 24);
    [self run];
}

- (void)clicked:(id)sender {
    NSEvent *e = NSApp.currentEvent;
    if (e.type == NSEventTypeRightMouseUp || (e.modifierFlags & NSEventModifierFlagControl)) {
        [self close];
        NSMenu *menu = [NSMenu new];
        struct { NSUInteger label; NSInteger action; } rows[] = { { LABEL_OPEN, ACT_OPEN }, { LABEL_RESCAN, ACT_RESCAN }, { LABEL_SETTINGS, ACT_SETTINGS }, { LABEL_QUIT, ACT_QUIT } };
        for (int i = 0; i < 4; i++) {
            if (i == 3) [menu addItem:NSMenuItem.separatorItem];
            NSMenuItem *row = [[NSMenuItem alloc] initWithTitle:[self label:rows[i].label] action:@selector(menuChosen:) keyEquivalent:@""];
            row.target = self;
            row.tag = rows[i].action;
            [menu addItem:row];
        }
        // Lent for one click: with a menu of its own the item would never report a left click.
        self.item.menu = menu;
        [self.item.button performClick:sender];
        self.item.menu = nil;
        return;
    }
    // The press that led here may just have closed the panel.
    if (_grow.to > 0) [self close];
    else if (NSProcessInfo.processInfo.systemUptime - _closed > 0.25) [self open];
}

- (void)menuChosen:(NSMenuItem *)row { [self choose:(uint64_t)row.tag]; }

// ---- The panel

- (NSUInteger)count:(BOOL)hidden {
    NSUInteger n = 0;
    for (GearDevice *d in self.devices) n += d.hidden == hidden;
    return n;
}

- (NSUInteger)columns { return MAX(1, MIN(MAX([self count:NO], _all ? [self count:YES] : 0), COLUMNS)); }

// Where the devices on show end.
- (CGFloat)below {
    if (self.devices.count == 0) return 14 + 48;
    return 14 + ([self count:NO] + COLUMNS - 1) / COLUMNS * CELL;
}

- (NSSize)size {
    NSUInteger hidden = [self count:YES];
    CGFloat more = (hidden ? FOLD : 0) + (_all ? (hidden + COLUMNS - 1) / COLUMNS * CELL : 0);
    return NSMakeSize([self columns] == 3 ? 392 : 312, [self below] + more + 10 + FOOT + PAD);
}

// The place of a ring among those on show or, below them, among the hidden ones.
- (NSRect)placeOf:(NSUInteger)i {
    BOOL hidden = _rings[i].device.hidden;
    CGFloat width = [self size].width - 2 * PAD, cell = width / [self columns];
    if (hidden && !_all) return NSMakeRect(PAD + (width - cell) / 2, [self below] + (FOLD - CELL) / 2, cell, CELL);
    NSUInteger n = 0, count = [self count:hidden];
    for (NSUInteger k = 0; k < i; k++) n += _rings[k].device.hidden == hidden;
    NSUInteger row = n / COLUMNS, in_row = MIN(count - MIN(count, row * COLUMNS), COLUMNS);
    CGFloat shift = ([self columns] - (CGFloat)in_row) * cell / 2;
    return NSMakeRect(PAD + shift + cell * (n % COLUMNS), (hidden ? [self below] + FOLD : 14) + row * CELL, cell, CELL);
}

static NSWindow *bare(Class kind, NSUInteger style, NSInteger level) {
    NSWindow *w = [[kind alloc] initWithContentRect:NSMakeRect(0, 0, 10, 10) styleMask:NSWindowStyleMaskBorderless | style backing:NSBackingStoreBuffered defer:YES];
    w.level = level;
    w.opaque = NO;
    w.backgroundColor = NSColor.clearColor;
    w.releasedWhenClosed = NO;
    w.animationBehavior = NSWindowAnimationBehaviorNone;
    w.collectionBehavior = NSWindowCollectionBehaviorCanJoinAllSpaces | NSWindowCollectionBehaviorFullScreenAuxiliary | NSWindowCollectionBehaviorTransient;
    return w;
}

- (void)makePanel {
    _panel = (GearPanel *)bare(GearPanel.class, NSWindowStyleMaskNonactivatingPanel, NSPopUpMenuWindowLevel);
    _panel.title = @"GearApp";
    _panel.hasShadow = YES;
    _panel.hidesOnDeactivate = NO;
    _panel.delegate = self;
    _sky = bare(NSWindow.class, 0, NSPopUpMenuWindowLevel + 1);
    _sky.hasShadow = NO;
    _sky.ignoresMouseEvents = YES;
    GearFlight *flight = [GearFlight new];
    flight.draw = ^{ [g_tray drawFlight]; };
    _sky.contentView = flight;
    _holder = [GearHolder new];
    _holder.wantsLayer = YES;
    _inside = [GearHolder new];
    _inside.wantsLayer = YES;
    [_holder addSubview:_inside];
    // Looked up by name: the app also starts on versions without it, and builds with older SDKs.
    Class liquid = NSClassFromString(@"NSGlassEffectView");
    if (liquid) {
        _glass = [[liquid alloc] initWithFrame:NSMakeRect(0, 0, 10, 10)];
        [_glass setValue:_holder forKey:@"contentView"];
    } else {
        NSVisualEffectView *blur = [[NSVisualEffectView alloc] initWithFrame:NSMakeRect(0, 0, 10, 10)];
        blur.material = NSVisualEffectMaterialPopover;
        blur.blendingMode = NSVisualEffectBlendingModeBehindWindow;
        blur.state = NSVisualEffectStateActive;
        blur.wantsLayer = YES;
        blur.layer.masksToBounds = YES;
        _holder.frame = blur.bounds;
        _holder.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable;
        [blur addSubview:_holder];
        _glass = blur;
    }
    if (liquid) {
        // The glass casts a shadow of its own, which fills the corners of the window. Cut off here. The system also draws
        // a dark line around the square it takes the window for, so a thin edge stands in for its shadow.
        NSView *frame = [[NSView alloc] initWithFrame:_glass.frame];
        frame.wantsLayer = YES;
        frame.layer.masksToBounds = YES;
        frame.layer.borderWidth = 0.5;
        frame.layer.borderColor = [NSColor colorWithWhite:0 alpha:0.2].CGColor;
        _glass.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable;
        [frame addSubview:_glass];
        _panel.hasShadow = NO;
        _panel.contentView = frame;
    } else {
        _panel.contentView = _glass;
    }
    _rings = [NSMutableArray array];
    _pills = [NSMutableArray array];
    _fold = [self pill:@selector(folded:)];
}

- (GearPill *)pill:(SEL)action {
    GearPill *pill = [[GearPill alloc] initWithFrame:NSZeroRect];
    pill.bordered = NO;
    pill.target = self;
    pill.action = action;
    [_inside addSubview:pill];
    return pill;
}

- (void)folded:(id)sender {
    (void)sender;
    _all = !_all;
    [self fill];
    [self run];
}

- (void)roundTo:(CGFloat)radius {
    if (![_glass isKindOfClass:NSVisualEffectView.class]) {
        [_glass setValue:@(radius) forKey:@"cornerRadius"];
        _panel.contentView.layer.cornerRadius = radius;
        return;
    }
    _glass.layer.cornerRadius = radius;
    // The shadow of the window follows this one.
    NSVisualEffectView *blur = (NSVisualEffectView *)_glass;
    CGFloat r = round(radius);
    if (blur.maskImage && blur.maskImage.capInsets.left == r) return;
    NSImage *mask = [NSImage imageWithSize:NSMakeSize(2 * r + 1, 2 * r + 1) flipped:NO drawingHandler:^BOOL(NSRect b) {
        [NSColor.blackColor set];
        [[NSBezierPath bezierPathWithRoundedRect:b xRadius:r yRadius:r] fill];
        return YES;
    }];
    mask.capInsets = NSEdgeInsetsMake(r, r, r, r);
    mask.resizingMode = NSImageResizingModeStretch;
    blur.maskImage = mask;
}

// Gives the panel the devices and labels of now. Rings that stay keep their level and place.
- (void)fill {
    NSUInteger had = _rings.count;
    while (_rings.count > self.devices.count) {
        [_rings.lastObject removeFromSuperview];
        [_rings removeLastObject];
    }
    for (NSUInteger i = 0; i < self.devices.count; i++) {
        GearDevice *d = self.devices[i];
        if (i == _rings.count) {
            GearRing *ring = [[GearRing alloc] initWithFrame:NSZeroRect];
            ring.bordered = NO;
            ring.target = self;
            ring.action = @selector(ringChosen:);
            [_inside addSubview:ring];
            [_rings addObject:ring];
        }
        GearRing *ring = _rings[i];
        Spring level = ring.level;
        level.to = MAX(d.battery, 0);
        ring.level = level;
        ring.device = d;
        ring.title = d.name;
        ring.accessibilityLabel = d.battery >= 0 ? [NSString stringWithFormat:@"%@, %ld%%, %@", d.name, (long)d.battery, d.detail] : [NSString stringWithFormat:@"%@, %@", d.name, d.detail];
        __weak GearRing *it = ring;
        ring.accessibilityCustomActions = @[ [[NSAccessibilityCustomAction alloc] initWithName:[self label:d.hidden ? LABEL_SHOW : LABEL_HIDE] handler:^BOOL {
            [g_tray hide:it];
            return YES;
        }] ];
        ring.needsDisplay = YES;
    }
    NSUInteger hidden = [self count:YES];
    if (!hidden) _all = NO;
    [self aim];
    for (NSUInteger i = had; i < _rings.count; i++) [self settle:_rings[i]];
    _inside.note = self.devices.count ? nil : [self label:LABEL_EMPTY];
    _inside.needsDisplay = YES;
    _fold.hidden = hidden == 0;
    _fold.title = [NSString stringWithFormat:@"%@ · %lu", [self label:LABEL_HIDDEN], (unsigned long)hidden];
    _fold.mark = _all ? @"chevron.up" : @"chevron.down";
    _fold.needsDisplay = YES;
    NSUInteger labels[] = { LABEL_OPEN, LABEL_RESCAN_SHORT, LABEL_SETTINGS };
    NSInteger actions[] = { ACT_OPEN, ACT_RESCAN, ACT_SETTINGS };
    for (NSUInteger i = 0; i < 3; i++) {
        if (i == _pills.count) [_pills addObject:[self pill:@selector(pillChosen:)]];
        _pills[i].tag = actions[i];
        _pills[i].title = [self label:labels[i]];
        _pills[i].needsDisplay = YES;
    }
}

// Puts a ring where it is going.
- (void)settle:(GearRing *)ring {
    ring.x = still(ring.x.to);
    ring.y = still(ring.y.to);
    ring.seen = still(ring.seen.to);
}

// Rings glide to their places, and the panel to its size.
- (void)aim {
    NSSize size = [self size];
    _broad.to = size.width;
    _tall.to = size.height;
    _below.to = [self below];
    for (NSUInteger i = 0; i < _rings.count; i++) {
        GearRing *ring = _rings[i];
        Spring seen = ring.seen;
        seen.to = !ring.device.hidden || _all;
        ring.seen = seen;
        if (ring.held) continue;
        NSRect at = [self placeOf:i];
        Spring x = ring.x, y = ring.y;
        x.to = at.origin.x;
        y.to = at.origin.y;
        ring.x = x;
        ring.y = y;
        [ring setFrameSize:at.size];
    }
}

- (void)dragged:(NSView *)view by:(CGFloat)x and:(CGFloat)y done:(BOOL)done {
    GearRing *ring = (GearRing *)view;
    NSUInteger i = [_rings indexOfObject:ring];
    if (i == NSNotFound) return;
    if (!_dragging) {
        if (done) return;
        _dragging = YES;
        _from = i;
        [_inside addSubview:ring positioned:NSWindowAbove relativeTo:nil];
    }
    if (done) {
        _dragging = NO;
        if (_stale) {
            // The next text brings the new list.
            _stale = NO;
            _settle = 0;
            self.text = nil;
            return;
        }
        // Dropped among the hidden ones or back among the others. The place in its own part no longer counts.
        if ((ring.y.at + CELL / 2 > [self below]) != ring.device.hidden) {
            [_rings removeObjectAtIndex:i];
            [_rings insertObject:ring atIndex:_from];
            [self hide:ring];
            return;
        }
        // The app sends the new order in a moment; what it sent before that is old.
        _settle = NSProcessInfo.processInfo.systemUptime + 0.6;
        if (i != _from) {
            BOOL last = i + 1 == _rings.count;
            [self choose:ACT_MOVE | (last ? ACT_AFTER : 0) | (uint64_t)ring.device.number << 16 | (uint64_t)_rings[last ? i - 1 : i + 1].device.number << 24];
        }
    } else {
        ring.x = still(x);
        ring.y = still(y);
        NSPoint middle = { x + ring.frame.size.width / 2, y + CELL / 2 };
        for (NSUInteger k = 0; k < _rings.count; k++) {
            if (k == i || _rings[k].device.hidden != ring.device.hidden || !NSPointInRect(middle, [self placeOf:k])) continue;
            [_rings removeObjectAtIndex:i];
            [_rings insertObject:ring atIndex:k];
            break;
        }
    }
    [self aim];
    [self run];
}

// Hides the device of a ring or brings it back.
- (void)hide:(NSView *)ring {
    NSUInteger i = [_rings indexOfObject:(GearRing *)ring];
    if (i == NSNotFound) return;
    GearDevice *d = _rings[i].device;
    [self choose:ACT_PIN | (uint64_t)d.number << 16];
    // The app says the same in a moment.
    d.hidden = !d.hidden;
    [self showItem];
    [self fill];
}

- (void)ringChosen:(GearRing *)ring {
    [self choose:ACT_DEVICE * (uint64_t)(ring.device.number + 1)];
    [self close];
}

- (void)pillChosen:(GearPill *)pill {
    [self choose:(uint64_t)pill.tag];
    if (pill.tag != ACT_RESCAN) [self close];
}

- (void)open {
    if (!_panel) [self makePanel];
    BOOL fresh = _grow.at <= 0;
    if (fresh) _all = NO;
    [self fill];
    if (fresh) {
        for (GearRing *ring in _rings) {
            [self settle:ring];
            ring.level = (Spring){ 0, ring.level.to, 0 };
        }
        _broad = still(_broad.to);
        _tall = still(_tall.to);
        _below = still(_below.to);
    }
    _grow.to = 1;
    [self place];
    [_panel makeKeyAndOrderFront:nil];
    [_sky orderFrontRegardless];
    if (!_outside) {
        _outside = [NSEvent addGlobalMonitorForEventsMatchingMask:NSEventMaskLeftMouseDown | NSEventMaskRightMouseDown handler:^(NSEvent *e) {
            (void)e;
            [g_tray close];
        }];
    }
    [self run];
}

- (void)close {
    if (_grow.to == 0) return;
    _grow.to = 0;
    _closed = NSProcessInfo.processInfo.systemUptime;
    if (_outside) [NSEvent removeMonitor:_outside];
    _outside = nil;
    [self run];
}

- (void)windowDidResignKey:(NSNotification *)n { (void)n; [self close]; }

// Where the item is, and the open panel below it.
- (NSRect)itemRect {
    NSStatusBarButton *b = self.item.button;
    return [b.window convertRectToScreen:[b convertRect:b.bounds toView:nil]];
}

- (NSRect)panelRect {
    NSRect from = [self itemRect], screen = (self.item.button.window.screen ?: NSScreen.mainScreen).visibleFrame;
    CGFloat w = _broad.at, h = _tall.at;
    CGFloat x = fmin(fmax(NSMidX(from) - w / 2, NSMinX(screen) + 10), NSMaxX(screen) - 10 - w);
    return NSMakeRect(x, fmin(NSMinY(from), NSMaxY(screen)) - 8 - h, w, h);
}

// The panel grows as a whole from below the item, its upper edge stays.
- (void)place {
    if (!self.item.button.window || !_panel) return;
    NSRect full = [self panelRect], from = [self itemRect];
    CGFloat t = unit(_grow.at), s = mix(0.14, 1, t), w = full.size.width, h = full.size.height;
    CGFloat middle = mix(NSMidX(from), NSMidX(full), t);
    [_panel setFrame:NSMakeRect(middle - w * s / 2, NSMaxY(full) - h * s, w * s, h * s) display:NO];
    [self roundTo:28 * s];
    // The content keeps its size and is scaled as a picture, around the middle of what holds it.
    NSSize room = _panel.frame.size;
    _holder.frame = NSMakeRect(0, 0, room.width, room.height);
    _inside.frame = NSMakeRect((room.width - w) / 2, (room.height - h) / 2, w, h);
    CGPoint pivot = _holder.layer.anchorPoint;
    _holder.layer.sublayerTransform = CATransform3DScale(CATransform3DMakeTranslation((1 - s) * (0.5 - pivot.x) * room.width, (1 - s) * (0.5 - pivot.y) * room.height, 0), s, s, 1);
    _inside.contentFilters = t < 0.97 ? @[ [CIFilter filterWithName:@"CIGaussianBlur" keysAndValues:kCIInputRadiusKey, @(8 * (1 - t)), nil] ] : @[];
    _inside.alphaValue = unit((t - 0.1) / 0.6);
    _panel.alphaValue = unit(t / 0.6);
    [_panel invalidateShadow];

    CGFloat each = (w - 2 * PAD - 16) / 3;
    for (NSUInteger i = 0; i < _pills.count; i++) _pills[i].frame = NSMakeRect(PAD + (each + 8) * i, h - PAD - FOOT, each, FOOT);
    _fold.frame = NSMakeRect((w - 150) / 2, _below.at + 3, 150, FOLD - 6);

    BOOL moves = _grow.to <= 0 || _grow.at < 1;
    for (GearRing *ring in _rings) {
        BOOL away = moves && ring.device.spot >= 0;
        if (ring.away != away) ring.needsDisplay = YES;
        ring.away = away;
    }
    if (moves) {
        [_sky setFrame:NSInsetRect(NSUnionRect(full, from), -30, 0) display:NO];
        _sky.contentView.needsDisplay = YES;
    } else {
        [_sky orderOut:nil];
    }
    NSStatusBarButton *b = self.item.button;
    BOOL lit = _grow.to > 0 || t > 0.1;
    if (b.highlighted != lit) [b highlight:lit];
}

static NSColor *seen_as(NSColor *color, NSAppearance *how) {
    __block NSColor *out = color;
    [how performAsCurrentDrawingAppearance:^{ out = [color colorUsingColorSpace:NSColorSpace.sRGBColorSpace] ?: color; }];
    return out;
}

- (void)drawFlight {
    NSRect full = [self panelRect], from = [self itemRect];
    NSPoint zero = _sky.frame.origin;
    CGFloat t = unit(_grow.at);
    NSColor *bar = seen_as(NSColor.labelColor, self.item.button.effectiveAppearance), *panel = seen_as(NSColor.labelColor, _panel.effectiveAppearance);
    NSColor *ink = [bar blendedColorWithFraction:t ofColor:panel] ?: panel;
    for (GearRing *ring in _rings) {
        GearDevice *d = ring.device;
        if (!ring.away || d.spot < 0) continue;
        NSPoint start = { NSMidX(from) - _face / 2 + d.spot, NSMidY(from) };
        NSPoint end = { full.origin.x + ring.x.at + ring.frame.size.width / 2, NSMaxY(full) - (ring.y.at + 8 + RING / 2 - d.lift) };
        CGFloat alpha = (d.online ? 1 : 0.5) * (_single ? unit(t * 5) : 1);
        draw_scaled(d.symbol, d.size, mix(IN_ITEM / d.size, 1, t), NSMakePoint(mix(start.x, end.x, t) - zero.x, mix(start.y, end.y, t) - zero.y), [ink colorWithAlphaComponent:ink.alphaComponent * alpha]);
    }
}

// ---- Motion

- (void)run {
    if (_timer) return;
    _last = NSProcessInfo.processInfo.systemUptime;
    _timer = [NSTimer timerWithTimeInterval:1.0 / 120 target:self selector:@selector(tick:) userInfo:nil repeats:YES];
    [NSRunLoop.mainRunLoop addTimer:_timer forMode:NSRunLoopCommonModes];
}

- (void)tick:(NSTimer *)timer {
    (void)timer;
    NSTimeInterval now = NSProcessInfo.processInfo.systemUptime;
    CGFloat dt = fmin(now - _last, 0.033) / slower();
    _last = now;
    bool more = step(&_wide, dt, 0.3, 23);
    CGFloat length = fmax(round(_wide.at), 24);
    if (self.item.length != length) self.item.length = length;
    if (_panel && (_grow.to > 0 || _grow.at > 0)) {
        // Quick from the first moment, then easing out without swinging over: 12 and 16 per second.
        CGFloat was = _grow.at;
        more |= _grow.to > 0 ? pull(&_grow, dt, 0.002, 720, 72) : pull(&_grow, dt, 0.002, 960, 76);
        more |= step(&_broad, dt, 0.3, 26);
        more |= step(&_tall, dt, 0.3, 26);
        more |= step(&_below, dt, 0.3, 26);
        for (GearRing *ring in _rings) {
            Spring level = ring.level, x = ring.x, y = ring.y, seen = ring.seen;
            CGFloat before = level.at;
            more |= step(&level, dt * 0.6, 0.3, 30);
            more |= step(&x, dt, 0.3, 23);
            more |= step(&y, dt, 0.3, 23);
            more |= step(&seen, dt, 0.01, 30);
            ring.level = level;
            ring.x = x;
            ring.y = y;
            ring.seen = seen;
            [ring setFrameOrigin:NSMakePoint(x.at, y.at)];
            ring.alphaValue = unit(seen.at);
            ring.hidden = seen.at <= 0.01;
            if (level.at != before) ring.needsDisplay = YES;
        }
        if (_grow.to == 0 && _grow.at <= 0.004) {
            _grow = still(0);
            [_panel orderOut:nil];
            [_sky orderOut:nil];
            [self.item.button highlight:NO];
        } else {
            [self place];
        }
        if (_grow.at != was) self.item.button.image = [self face];
    }
    if (!more) {
        [_timer invalidate];
        _timer = nil;
    }
}

- (void)take:(NSString *)text {
    // A device came or went while one is dragged: the places here are not those of the app any more.
    if (_dragging && [text componentsSeparatedByString:@"\n"].count != [self.text componentsSeparatedByString:@"\n"].count) _stale = YES;
    // While one is dragged, and until the app has the new order, the order here counts.
    if ([text isEqualToString:self.text] || _dragging || NSProcessInfo.processInfo.systemUptime < _settle) return;
    self.text = text;
    NSArray<NSString *> *lines = [text componentsSeparatedByString:@"\n"];
    NSMutableArray<GearDevice *> *devices = [NSMutableArray array];
    for (NSUInteger i = LABELS; i < lines.count && devices.count < MOST; i++) {
        NSArray<NSString *> *part = [lines[i] componentsSeparatedByString:@"\t"];
        if (part.count < 6) continue;
        GearDevice *d = [GearDevice new];
        NSInteger flags = part[1].integerValue;
        d.keyboard = [part[0] isEqualToString:@"k"];
        d.selected = (flags & 1) != 0;
        d.online = (flags & 2) != 0;
        d.charging = (flags & 4) != 0;
        d.hidden = (flags & 8) != 0;
        d.battery = part[2].length ? MIN(MAX(part[2].integerValue, 0), 100) : -1;
        d.name = part[3];
        d.detail = part[4];
        d.number = part[5].integerValue;
        [devices addObject:d];
    }
    self.labels = lines;
    self.devices = devices;
    [self showItem];
    if (_panel && _grow.to > 0) {
        [self fill];
        [self place];
        [self run];
    }
}

- (void)remove {
    [_timer invalidate];
    _timer = nil;
    if (_outside) [NSEvent removeMonitor:_outside];
    _outside = nil;
    _panel.delegate = nil;
    [_panel orderOut:nil];
    [_sky orderOut:nil];
    [NSAppleEventManager.sharedAppleEventManager removeEventHandlerForEventClass:kCoreEventClass andEventID:kAEReopenApplication];
    [NSStatusBar.systemStatusBar removeStatusItem:self.item];
}

- (BOOL)owns:(NSWindow *)w { return w == _panel || w == _sky || w == self.item.button.window; }
@end

// ---- The red, yellow and green button

static const CGFloat HEADER = 55, LIGHTS = 15;  // The height of ui/shell/header.blood, and the space before the buttons.

// macOS keeps the buttons in a bar of its own height, lower than the header of the app.
static void centre_lights(NSWindow *w) {
    NSButton *close = [w standardWindowButton:NSWindowCloseButton];
    NSView *bar = close.superview.superview;
    if (!bar || !(w.styleMask & NSWindowStyleMaskFullSizeContentView) || (w.styleMask & NSWindowStyleMaskFullScreen) || [g_tray owns:w]) return;
    // The buttons of macOS 26 and later are wider apart. Read before they are moved for the first time.
    static CGFloat step;
    if (step <= 0) step = [w standardWindowButton:NSWindowMiniaturizeButton].frame.origin.x - close.frame.origin.x;
    if (step <= 0) return;
    NSRect r = bar.frame;
    r.size.height = HEADER;
    r.origin.y = w.frame.size.height - HEADER;
    if (!NSEqualRects(r, bar.frame)) bar.frame = r;
    NSWindowButton kinds[] = { NSWindowCloseButton, NSWindowMiniaturizeButton, NSWindowZoomButton };
    for (int i = 0; i < 3; i++) {
        NSButton *b = [w standardWindowButton:kinds[i]];
        NSPoint to = { LIGHTS + step * i, round((HEADER - 1 - b.frame.size.height) / 2) };
        if (!NSEqualPoints(to, b.frame.origin)) [b setFrameOrigin:to];
    }
}

// macOS puts them back when the window changes its size, and at times of its own.
static void keep_lights(void) {
    static BOOL kept;
    if (kept) return;
    kept = YES;
    for (NSNotificationName name in @[ NSWindowDidResizeNotification, NSWindowDidUpdateNotification, NSWindowDidExitFullScreenNotification ]) {
        [NSNotificationCenter.defaultCenter addObserverForName:name object:nil queue:nil usingBlock:^(NSNotification *n) { centre_lights(n.object); }];
    }
    for (NSWindow *w in NSApp.windows) centre_lights(w);
}

// ---- The icon in the Dock

static NSTimeInterval g_seen;  // When a window was last there, or about to come.

static void in_dock(BOOL on) {
    NSApplicationActivationPolicy to = on ? NSApplicationActivationPolicyRegular : NSApplicationActivationPolicyAccessory;
    if (NSApp.activationPolicy != to) [NSApp setActivationPolicy:to];
}

// With its window closed the app is only in the menu bar. A window in the Dock or hidden with Command-H still counts.
static void keep_dock(void) {
    NSTimeInterval now = NSProcessInfo.processInfo.systemUptime;
    BOOL there = NSApp.hidden;
    for (NSWindow *w in NSApp.windows) {
        if ([w.title hasPrefix:@"GearApp"] && ![g_tray owns:w] && (w.visible || w.miniaturized)) there = YES;
    }
    if (there || g_seen == 0) g_seen = now;
    if (there) in_dock(YES);
    else if (g_tray.item && now - g_seen > 0.5) in_dock(NO);
}

// `text` as native/windows/tray.c takes it. Returns 1 when the item is there.
int32_t gearapp_tray_update(const uint8_t *text, uint64_t len) {
    @autoreleasepool {
        if (!NSApp) return 0;
        keep_lights();
        if (!g_tray) g_tray = [GearTray new];
        NSString *s = [[NSString alloc] initWithBytes:text length:(NSUInteger)len encoding:NSUTF8StringEncoding];
        if (s) [g_tray take:s];
        keep_dock();
        return g_tray.item != nil;
    }
}

uint64_t gearapp_tray_take(void) {
    uint64_t chosen = g_tray.chosen;
    g_tray.chosen = 0;
    return chosen;
}

// Notifications go another way on macOS, see app/notify.blood.
int32_t gearapp_tray_notify(const uint8_t *title, uint64_t title_len, const uint8_t *body, uint64_t body_len) {
    (void)title;
    (void)title_len;
    (void)body;
    (void)body_len;
    return 0;
}

// Hands freed memory back to the system.
void gearapp_tray_rest(void) { malloc_zone_pressure_relief(NULL, 0); }

// Brings the window of the app before those of others.
void gearapp_tray_front(void) {
    @autoreleasepool {
        g_seen = NSProcessInfo.processInfo.systemUptime;
        in_dock(YES);
        [NSApp activateIgnoringOtherApps:YES];
        for (NSWindow *w in NSApp.windows) {
            if (!w.canBecomeMainWindow || [g_tray owns:w]) continue;
            if (w.miniaturized) [w deminiaturize:nil];
            if (w.visible) [w makeKeyAndOrderFront:nil];
        }
    }
}

void gearapp_tray_remove(void) {
    @autoreleasepool {
        [g_tray remove];
        g_tray = nil;
    }
}

// ---- The stage of the first start, see native/windows/intro.c

static NSWindow *stage(void) {
    for (NSWindow *w in NSApp.windows) if ([w.title isEqualToString:@"GearApp intro"]) return w;
    return nil;
}

// Taking a picture of the screen would need the user's permission, so there is none: 2.
int32_t gearapp_intro_desk(uint8_t *out, uint64_t len, int32_t *info, uint64_t info_len, uint64_t w, uint64_t h) {
    (void)out;
    (void)len;
    (void)w;
    (void)h;
    NSScreen *screen = NSScreen.screens.firstObject;
    if (!screen || info_len < 4) return 0;
    NSSize size = screen.frame.size;
    info[0] = (int32_t)size.width;
    info[1] = (int32_t)size.height;
    info[2] = 100;
    info[3] = !calm();
    return 2;
}

int32_t gearapp_intro_place(int32_t wide, int32_t high) {
    NSWindow *w = stage();
    if (!w) return 0;
    w.level = NSStatusWindowLevel + 1;
    NSScreen *screen = NSScreen.screens.firstObject;
    NSRect to = screen.frame, work = screen.visibleFrame;
    if (wide > 0 && high > 0) to = NSMakeRect(NSMidX(work) - wide / 2.0, NSMidY(work) - high / 2.0, wide, high);
    [w setFrame:to display:YES];
    [NSApp activateIgnoringOtherApps:YES];
    [w orderFrontRegardless];
    return 1;
}

// 1 and 2: the item in the menu bar, 3 the screen without menu bar and Dock; from the upper left corner of the screen.
int32_t gearapp_intro_spot(int32_t what, int32_t *out, uint64_t len) {
    NSScreen *screen = NSScreen.screens.firstObject;
    NSStatusBarButton *b = g_tray.item.button;
    if (len < 4 || !screen || (what != 3 && (!b.window || !g_tray.item.visible))) return 0;
    NSRect r = what == 3 ? screen.visibleFrame : [b.window convertRectToScreen:[b convertRect:b.bounds toView:nil]];
    out[0] = (int32_t)(NSMinX(r) - NSMinX(screen.frame));
    out[1] = (int32_t)(NSMaxY(screen.frame) - NSMaxY(r));
    out[2] = (int32_t)r.size.width;
    out[3] = (int32_t)r.size.height;
    return 1;
}

int32_t gearapp_intro_left(void) {
    static BOOL had;
    if (NSApp.active) had = YES;
    return had && !NSApp.active;
}

// Keys of other windows would need the user's permission, so the drawn keyboard stays still.
void gearapp_intro_keys(uint8_t *down, uint64_t len) {
    (void)down;
    (void)len;
}

// Recording of a macro: every key while the window is in front, see `desk_turn`. ms << 9 | 256 for a press | HID usage.
static NSMutableArray<NSNumber *> *g_keys;
static id g_key_monitor, g_key_blur;

static uint8_t hid_of_mac(unsigned short code) {
    static const uint8_t table[128] = {
        4, 22, 7, 9, 11, 10, 29, 27, 6, 25, 100, 5, 20, 26, 8, 21,
        28, 23, 30, 31, 32, 33, 35, 34, 46, 38, 36, 45, 37, 39, 48, 18,
        24, 47, 12, 19, 40, 15, 13, 52, 14, 51, 49, 54, 56, 17, 16, 55,
        43, 44, 53, 42, 0, 41, 231, 227, 225, 57, 226, 224, 229, 230, 228, 0,
        108, 99, 0, 85, 0, 87, 0, 83, 0, 0, 0, 84, 88, 0, 86, 109,
        110, 103, 98, 89, 90, 91, 92, 93, 94, 95, 111, 96, 97, 137, 135, 133,
        62, 63, 64, 60, 65, 66, 145, 68, 144, 104, 107, 105, 0, 67, 101, 69,
        0, 106, 73, 74, 75, 76, 61, 77, 59, 78, 58, 80, 79, 81, 82, 0,
    };
    return code < 128 ? table[code] : 0;
}

static void key_event(uint8_t hid, BOOL down, NSTimeInterval at) {
    if (g_keys.count == 256) [g_keys removeObjectAtIndex:0];
    [g_keys addObject:@((uint64_t)(at * 1000) << 9 | (down ? 256u : 0u) | hid)];
}

void gearapp_keys_listen(int32_t on) {
    if ((on != 0) == (g_key_monitor != nil)) return;
    if (!on) {
        [NSEvent removeMonitor:g_key_monitor];
        [NSNotificationCenter.defaultCenter removeObserver:g_key_blur];
        g_key_monitor = g_key_blur = nil;
        return;
    }
    g_keys = [NSMutableArray array];
    g_key_monitor = [NSEvent addLocalMonitorForEventsMatchingMask:NSEventMaskKeyDown | NSEventMaskKeyUp | NSEventMaskFlagsChanged handler:^NSEvent *(NSEvent *e) {
        uint8_t hid = hid_of_mac(e.keyCode);
        if (!hid) return nil;
        if (e.type != NSEventTypeFlagsChanged) {
            if (e.type == NSEventTypeKeyUp || !e.isARepeat) key_event(hid, e.type == NSEventTypeKeyDown, e.timestamp);
        } else if (hid == 57) { // Caps Lock only tells that it switched.
            key_event(hid, YES, e.timestamp);
            key_event(hid, NO, e.timestamp + 0.04);
        } else {
            // One bit for each of the eight modifier keys, left and right apart.
            static const NSUInteger bits[8] = { 0x0001, 0x0002, 0x0020, 0x0008, 0x2000, 0x0004, 0x0040, 0x0010 };
            key_event(hid, (e.modifierFlags & bits[hid - 224]) != 0, e.timestamp);
        }
        return nil;
    }];
    g_key_blur = [NSNotificationCenter.defaultCenter addObserverForName:NSApplicationDidResignActiveNotification object:nil queue:NSOperationQueue.mainQueue usingBlock:^(NSNotification *n) {
        (void)n;
        key_event(1, NO, NSProcessInfo.processInfo.systemUptime);
    }];
}

uint64_t gearapp_keys_take(void) {
    if (!g_keys.count) return 0;
    uint64_t first = g_keys[0].unsignedLongLongValue;
    [g_keys removeObjectAtIndex:0];
    return first;
}

// The two side buttons, which the ui package leaves out: 1 back or 2 forward, 4 for a press, then the
// time in ns; 0 when there is nothing new. Listens from the first call on, on the main thread like it.
uint64_t gearapp_side_take(void) {
    static NSMutableArray<NSNumber *> *waiting;
    if (!waiting) {
        waiting = [NSMutableArray array];
        [NSEvent addLocalMonitorForEventsMatchingMask:NSEventMaskOtherMouseDown | NSEventMaskOtherMouseUp handler:^NSEvent *(NSEvent *e) {
            if (e.buttonNumber == 3 || e.buttonNumber == 4) {
                uint64_t ns = (uint64_t)(e.timestamp * 1e9);
                if (waiting.count == 64) [waiting removeObjectAtIndex:0];
                [waiting addObject:@(ns << 3 | (e.type == NSEventTypeOtherMouseDown ? 4u : 0u) | (uint64_t)(e.buttonNumber - 2))];
            }
            return e;
        }];
    }
    if (!waiting.count) return 0;
    uint64_t first = waiting[0].unsignedLongLongValue;
    [waiting removeObjectAtIndex:0];
    return first;
}

// The dialogs to open and to save one file. The length of the chosen path in `out`, 0 when the dialog was closed, -1 when
// the path does not fit.
int64_t gearapp_file_dialog(int32_t save, const uint8_t *title, uint64_t title_len, const uint8_t *name, uint64_t name_len, uint8_t *out, uint64_t room) {
    @autoreleasepool {
        NSString *head = [[NSString alloc] initWithBytes:title length:title_len encoding:NSUTF8StringEncoding];
        NSString *file = [[NSString alloc] initWithBytes:name length:name_len encoding:NSUTF8StringEncoding];
        NSSavePanel *panel = save ? [NSSavePanel savePanel] : [NSOpenPanel openPanel];
        // The title bar of these panels is gone since macOS 11; the message is what shows.
        panel.message = head ?: @"";
        if (save) {
            panel.nameFieldStringValue = file ?: @"";
            // The panel adds the ending itself, and asks before it replaces that file.
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wdeprecated-declarations"
            panel.allowedFileTypes = @[@"json"];
#pragma clang diagnostic pop
        }
        if ([panel runModal] != NSModalResponseOK || !panel.URL) return 0;
        NSData *path = [panel.URL.path dataUsingEncoding:NSUTF8StringEncoding];
        if (!path.length || path.length > room) return -1;
        memcpy(out, path.bytes, path.length);
        return (int64_t)path.length;
    }
}
