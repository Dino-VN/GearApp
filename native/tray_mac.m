// The item in the menu bar of macOS, and the glass panel that grows out of it.
//
// The item shows a symbol and the level of every device. A click turns it into the panel: a ring per device and three
// buttons, on the liquid glass of macOS 26 or the blurred material of older versions. A right click opens a menu. Rings
// can be dragged into another order.
//
// Same interface as tray_win.c. Everything runs on the main thread: Blood's event loop delivers the events and timers.
#import <Cocoa/Cocoa.h>
#include <malloc/malloc.h>
#include <math.h>
#include <stdbool.h>
#include <stdint.h>
#include "tray_icon_mac.h"

enum { ACT_OPEN = 1, ACT_RESCAN = 2, ACT_QUIT = 4, ACT_SETTINGS = 8 };
#define ACT_DEVICE 256ull       // Times the place of a device, counted from 1.
#define ACT_PIN    (1ull << 33) // The device in the byte at bit 16 leaves the menu bar or comes back.
#define ACT_MOVE   (1ull << 32) // From the place in the byte at bit 16 to before the one in the byte at bit 24.
enum { LABEL_THEME, LABEL_TIP, LABEL_OPEN, LABEL_RESCAN, LABEL_SETTINGS, LABEL_QUIT, LABEL_EMPTY, LABEL_STRIP, LABEL_RESCAN_SHORT, LABEL_MORE, LABEL_UNPIN, LABELS };

static const CGFloat PAD = 18, RING = 92, CELL = 142, FOOT = 34;
static const NSUInteger COLUMNS = 3, MOST = 8, IN_BAR = 4;

typedef struct { CGFloat at, to, speed; } Spring;

static BOOL calm(void) { return NSWorkspace.sharedWorkspace.accessibilityDisplayShouldReduceMotion; }

// Returns whether it still moves.
static bool step(Spring *s, CGFloat dt, CGFloat near, CGFloat drag) {
    if (calm()) *s = (Spring){ s->to, s->to, 0 };
    for (int i = 0; i < 4; i++) {
        s->speed += ((s->to - s->at) * 220 - s->speed * drag) * dt / 4;
        s->at += s->speed * dt / 4;
    }
    if (fabs(s->to - s->at) < near && fabs(s->speed) < near * 12) *s = (Spring){ s->to, s->to, 0 };
    return s->at != s->to;
}

static CGFloat unit(CGFloat v) { return fmin(fmax(v, 0), 1); }

@interface GearDevice : NSObject
@property BOOL keyboard, selected, online, charging, hidden;
@property NSInteger battery;  // Percent, -1 when unknown.
@property(copy) NSString *name, *detail;
- (NSString *)symbol;
- (BOOL)low;
@end
@implementation GearDevice
- (NSString *)symbol { return self.keyboard ? @"keyboard" : @"computermouse"; }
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
- (void)pinned:(NSView *)ring;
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
static void draw_symbol(NSString *name, CGFloat size, NSPoint middle, NSColor *color) {
    NSImage *image = symbol(name, size, NSFontWeightMedium);
    if (!image) return;
    NSSize s = image.size;
    NSImage *tinted = [NSImage imageWithSize:s flipped:NO drawingHandler:^BOOL(NSRect r) {
        [image drawInRect:r];
        [color set];
        NSRectFillUsingOperation(r, NSCompositingOperationSourceAtop);
        return YES;
    }];
    [tinted drawInRect:NSMakeRect(middle.x - s.width / 2, middle.y - s.height / 2, s.width, s.height) fromRect:NSZeroRect operation:NSCompositingOperationSourceOver fraction:1 respectFlipped:YES hints:nil];
}

static void draw_text(NSString *text, NSFont *font, NSColor *color, NSRect r) {
    NSMutableParagraphStyle *p = [NSMutableParagraphStyle new];
    p.alignment = NSTextAlignmentCenter;
    p.lineBreakMode = NSLineBreakByTruncatingTail;
    [text drawInRect:r withAttributes:@{ NSFontAttributeName: font, NSForegroundColorAttributeName: color, NSParagraphStyleAttributeName: p }];
}

// ---- What the panel holds

@interface GearRing : NSButton
@property(strong) GearDevice *device;
@property Spring level, x, y;
@property BOOL hovered, held;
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
// A click opens the device, a longer way moves it.
- (void)mouseDown:(NSEvent *)event {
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
- (void)rightMouseDown:(NSEvent *)event { (void)event; [g_tray pinned:self]; }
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
    BOOL known = d.battery >= 0;
    draw_symbol(d.symbol, known ? 19 : 24, NSMakePoint(c.x, c.y - (known ? 13 : 0)), ink);
    if (known) {
        NSString *level = [NSString stringWithFormat:@"%ld%%", lround(unit(self.level.at / 100) * 100)];
        draw_text(level, [NSFont monospacedDigitSystemFontOfSize:18 weight:NSFontWeightSemibold], tint, NSMakeRect(c.x - 40, c.y - 1, 80, 23));
    }
    if (d.hidden) draw_symbol(@"pin.slash", 10, NSMakePoint(NSMaxX(b) - 16, 14), ink);
    if (d.charging) draw_symbol(@"bolt.fill", 9, NSMakePoint(c.x, c.y + 27), tint);
    draw_text(d.name, [NSFont systemFontOfSize:12.5 weight:NSFontWeightMedium], ink, NSMakeRect(4, 8 + RING + 6, b.size.width - 8, 17));
    draw_text(d.detail, [NSFont systemFontOfSize:11.5], [NSColor.labelColor colorWithAlphaComponent:0.7 * dim], NSMakeRect(4, 8 + RING + 22, b.size.width - 8, 16));
}
@end

@interface GearPill : NSButton
@property BOOL hovered;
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
- (void)drawFocusRingMask { [[NSBezierPath bezierPathWithRoundedRect:self.bounds xRadius:FOOT / 2 yRadius:FOOT / 2] fill]; }
- (NSRect)focusRingMaskBounds { return self.bounds; }
- (void)drawRect:(NSRect)dirty {
    (void)dirty;
    [[NSColor.labelColor colorWithAlphaComponent:self.highlighted ? 0.24 : self.hovered ? 0.18 : 0.11] set];
    [[NSBezierPath bezierPathWithRoundedRect:self.bounds xRadius:FOOT / 2 yRadius:FOOT / 2] fill];
    draw_text(self.title, [NSFont systemFontOfSize:12.5 weight:NSFontWeightSemibold], NSColor.labelColor, NSMakeRect(6, (FOOT - 17) / 2, self.bounds.size.width - 12, 17));
}
- (BOOL)isFlipped { return YES; }
@end

@interface GearHolder : NSView
@end
@implementation GearHolder
- (BOOL)isFlipped { return YES; }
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
    NSTimer *_timer;
    id _outside;
    Spring _grow, _wide;
    NSTimeInterval _last, _closed, _settle;
    NSUInteger _from;  // Where the dragged ring was in `devices`.
    BOOL _dragging;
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
    NSBitmapImageRep *rep = [[NSBitmapImageRep alloc] initWithBitmapDataPlanes:NULL pixelsWide:44 pixelsHigh:44 bitsPerSample:8 samplesPerPixel:4 hasAlpha:YES isPlanar:NO colorSpaceName:NSDeviceRGBColorSpace bytesPerRow:176 bitsPerPixel:32];
    unsigned char *to = rep.bitmapData;
    for (int i = 0; i < 44 * 44; i++) {
        to[i * 4] = to[i * 4 + 1] = to[i * 4 + 2] = 0;
        to[i * 4 + 3] = TRAY_COVER[i];
    }
    NSImage *image = [[NSImage alloc] initWithSize:NSMakeSize(18, 18)];
    [image addRepresentation:rep];
    image.template = YES;
    return image;
}

// A symbol and a number per device, as one image that takes the colour of the menu bar.
- (NSImage *)levels {
    NSFont *font = [NSFont monospacedDigitSystemFontOfSize:12.5 weight:NSFontWeightMedium];
    NSDictionary *how = @{ NSFontAttributeName: font, NSForegroundColorAttributeName: NSColor.blackColor };
    NSMutableArray<GearDevice *> *shown = [NSMutableArray array];
    if ([[self label:LABEL_STRIP] isEqualToString:@"1"]) {
        for (GearDevice *d in self.devices) if (d.battery >= 0 && !d.hidden && shown.count < IN_BAR) [shown addObject:d];
    }
    if (shown.count == 0) return app_icon();
    CGFloat width = 0;
    for (GearDevice *d in shown) {
        NSImage *sign = symbol(d.symbol, 12.5, NSFontWeightMedium);
        width += sign.size.width + 3 + (d.charging ? 9 : 0) + ceil([[NSString stringWithFormat:@"%ld", (long)d.battery] sizeWithAttributes:how].width) + 9;
    }
    width -= 9;
    NSImage *image = [NSImage imageWithSize:NSMakeSize(width, 18) flipped:NO drawingHandler:^BOOL(NSRect r) {
        (void)r;
        CGFloat x = 0;
        for (GearDevice *d in shown) {
            CGFloat dim = d.online ? 1 : 0.5;
            NSImage *sign = symbol(d.symbol, 12.5, NSFontWeightMedium);
            NSSize s = sign.size;
            [sign drawInRect:NSMakeRect(x, (18 - s.height) / 2, s.width, s.height) fromRect:NSZeroRect operation:NSCompositingOperationSourceOver fraction:dim];
            x += s.width + 3;
            if (d.charging) {
                NSImage *bolt = symbol(@"bolt.fill", 8, NSFontWeightMedium);
                [bolt drawInRect:NSMakeRect(x, (18 - bolt.size.height) / 2, bolt.size.width, bolt.size.height)];
                x += 9;
            }
            NSString *level = [NSString stringWithFormat:@"%ld", (long)d.battery];
            NSDictionary *ink = @{ NSFontAttributeName: font, NSForegroundColorAttributeName: [NSColor.blackColor colorWithAlphaComponent:dim] };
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
    NSImage *image = [self levels];
    b.image = image;
    b.toolTip = [[self label:LABEL_TIP] stringByReplacingOccurrencesOfString:@"\r" withString:@"\n"];
    b.accessibilityLabel = b.toolTip;
    _wide.to = ceil(image.size.width) + 14;
    if (_wide.at == 0) _wide = (Spring){ _wide.to, _wide.to, 0 };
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

- (NSUInteger)columns { return MAX(1, MIN(self.devices.count, COLUMNS)); }

- (NSSize)size {
    NSUInteger rows = (self.devices.count + COLUMNS - 1) / COLUMNS;
    return NSMakeSize([self columns] == 3 ? 392 : 312, 14 + (rows ? rows * CELL : 48) + 10 + FOOT + PAD);
}

- (NSRect)placeOf:(NSUInteger)i {
    CGFloat cell = ([self size].width - 2 * PAD) / [self columns];
    NSUInteger row = i / COLUMNS, in_row = MIN(self.devices.count - row * COLUMNS, COLUMNS);
    CGFloat shift = ([self columns] - in_row) * cell / 2;
    return NSMakeRect(PAD + shift + cell * (i % COLUMNS), 14 + row * CELL, cell, CELL);
}

- (void)makePanel {
    _panel = [[GearPanel alloc] initWithContentRect:NSMakeRect(0, 0, 10, 10) styleMask:NSWindowStyleMaskBorderless | NSWindowStyleMaskNonactivatingPanel backing:NSBackingStoreBuffered defer:YES];
    _panel.title = @"GearApp";
    _panel.level = NSPopUpMenuWindowLevel;
    _panel.opaque = NO;
    _panel.backgroundColor = NSColor.clearColor;
    _panel.hasShadow = YES;
    _panel.releasedWhenClosed = NO;
    _panel.hidesOnDeactivate = NO;
    _panel.collectionBehavior = NSWindowCollectionBehaviorCanJoinAllSpaces | NSWindowCollectionBehaviorFullScreenAuxiliary | NSWindowCollectionBehaviorTransient;
    _panel.delegate = self;
    _holder = [GearHolder new];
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
    _panel.contentView = _glass;
    _rings = [NSMutableArray array];
    _pills = [NSMutableArray array];
}

- (void)roundTo:(CGFloat)radius {
    if ([_glass isKindOfClass:NSVisualEffectView.class]) _glass.layer.cornerRadius = radius;
    else [_glass setValue:@(radius) forKey:@"cornerRadius"];
}

// Gives the panel the devices and labels of now. Rings that stay keep their level and place.
- (void)fill {
    NSSize size = [self size];
    _inside.frame = NSMakeRect(_inside.frame.origin.x, 0, size.width, size.height);
    while (_rings.count > self.devices.count) {
        [_rings.lastObject removeFromSuperview];
        [_rings removeLastObject];
    }
    for (NSUInteger i = 0; i < self.devices.count; i++) {
        NSRect at = [self placeOf:i];
        GearDevice *d = self.devices[i];
        if (i == _rings.count) {
            GearRing *ring = [[GearRing alloc] initWithFrame:at];
            ring.bordered = NO;
            ring.target = self;
            ring.action = @selector(ringChosen:);
            ring.x = (Spring){ at.origin.x, at.origin.x, 0 };
            ring.y = (Spring){ at.origin.y, at.origin.y, 0 };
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
        ring.needsDisplay = YES;
    }
    [self aim];
    NSUInteger labels[] = { LABEL_OPEN, LABEL_RESCAN_SHORT, LABEL_SETTINGS };
    NSInteger actions[] = { ACT_OPEN, ACT_RESCAN, ACT_SETTINGS };
    CGFloat each = (size.width - 2 * PAD - 16) / 3;
    for (NSUInteger i = 0; i < 3; i++) {
        if (i == _pills.count) {
            GearPill *pill = [[GearPill alloc] initWithFrame:NSZeroRect];
            pill.bordered = NO;
            pill.target = self;
            pill.action = @selector(pillChosen:);
            pill.tag = actions[i];
            [_inside addSubview:pill];
            [_pills addObject:pill];
        }
        _pills[i].title = [self label:labels[i]];
        _pills[i].frame = NSMakeRect(PAD + (each + 8) * i, size.height - PAD - FOOT, each, FOOT);
        _pills[i].needsDisplay = YES;
    }
}

// Rings glide to their places.
- (void)aim {
    for (NSUInteger i = 0; i < _rings.count; i++) {
        GearRing *ring = _rings[i];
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
        // The app sends the new order in a moment; what it sent before that is old.
        _settle = NSProcessInfo.processInfo.systemUptime + 0.6;
        if (i != _from) [self choose:ACT_MOVE | (uint64_t)_from << 16 | (uint64_t)(i > _from ? i + 1 : i) << 24];
    } else {
        ring.x = (Spring){ x, x, 0 };
        ring.y = (Spring){ y, y, 0 };
        NSPoint middle = { x + ring.frame.size.width / 2, y + CELL / 2 };
        for (NSUInteger k = 0; k < _rings.count; k++) {
            if (k == i || !NSPointInRect(middle, [self placeOf:k])) continue;
            [_rings removeObjectAtIndex:i];
            [_rings insertObject:ring atIndex:k];
            break;
        }
    }
    [self aim];
    [self run];
}

// A right click on a ring takes the device out of the menu bar or puts it back.
- (void)pinned:(NSView *)ring {
    NSUInteger i = [_rings indexOfObject:(GearRing *)ring];
    if (i != NSNotFound) [self choose:ACT_PIN | (uint64_t)i << 16];
}

- (void)ringChosen:(GearRing *)ring {
    NSUInteger i = [_rings indexOfObject:ring];
    if (i != NSNotFound) [self choose:ACT_DEVICE * (i + 1)];
    [self close];
}

- (void)pillChosen:(GearPill *)pill {
    [self choose:(uint64_t)pill.tag];
    if (pill.tag != ACT_RESCAN) [self close];
}

- (void)open {
    if (!_panel) [self makePanel];
    if (_grow.at <= 0) {
        for (GearRing *ring in _rings) ring.level = (Spring){ 0, 0, 0 };
    }
    [self fill];
    _grow.to = 1;
    [self place];
    [_panel makeKeyAndOrderFront:nil];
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

// Between the item in the menu bar and the open panel below it.
- (void)place {
    NSStatusBarButton *b = self.item.button;
    if (!b.window || !_panel) return;
    NSRect from = [b.window convertRectToScreen:[b convertRect:b.bounds toView:nil]];
    NSRect screen = (b.window.screen ?: NSScreen.mainScreen).visibleFrame;
    NSSize size = [self size];
    CGFloat x = fmin(fmax(NSMidX(from) - size.width / 2, NSMinX(screen) + 10), NSMaxX(screen) - 10 - size.width), top = fmin(NSMinY(from), NSMaxY(screen)) - 8;
    CGFloat t = fmax(_grow.at, 0), w = fmax(from.size.width + (size.width - from.size.width) * t, 8), h = fmax(from.size.height + (size.height - from.size.height) * t, 8);
    CGFloat left = from.origin.x + (x - from.origin.x) * t, upper = NSMaxY(from) + (top - NSMaxY(from)) * t;
    [_panel setFrame:NSMakeRect(left, upper - h, w, h) display:NO];
    [self roundTo:fmin(11 + 17 * unit(t), fmin(w, h) / 2)];
    _inside.frame = NSMakeRect((w - size.width) / 2, 0, size.width, size.height);
    _inside.alphaValue = unit((t - 0.35) / 0.5);
    _panel.alphaValue = _grow.to > 0 ? unit(t * 6) : unit(t * 3);
    [_panel invalidateShadow];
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
    CGFloat dt = fmin(now - _last, 0.033);
    _last = now;
    bool more = step(&_wide, dt, 0.3, 23);
    CGFloat length = fmax(round(_wide.at), 24);
    if (self.item.length != length) self.item.length = length;
    if (_panel && (_grow.to > 0 || _grow.at > 0)) {
        more |= step(&_grow, dt, 0.002, _grow.to > 0 ? 21 : 30);
        for (GearRing *ring in _rings) {
            Spring level = ring.level, x = ring.x, y = ring.y;
            CGFloat was = level.at;
            more |= step(&level, dt * 0.6, 0.3, 30);
            more |= step(&x, dt, 0.3, 23);
            more |= step(&y, dt, 0.3, 23);
            ring.level = level;
            ring.x = x;
            ring.y = y;
            [ring setFrameOrigin:NSMakePoint(x.at, y.at)];
            if (level.at != was) ring.needsDisplay = YES;
        }
        if (_grow.to == 0 && _grow.at <= 0.02) {
            _grow = (Spring){ 0, 0, 0 };
            [_panel orderOut:nil];
        } else {
            [self place];
        }
    }
    if (!more) {
        [_timer invalidate];
        _timer = nil;
    }
}

- (void)take:(NSString *)text {
    // While one is dragged, and until the app has the new order, the order here counts.
    if ([text isEqualToString:self.text] || _dragging || NSProcessInfo.processInfo.systemUptime < _settle) return;
    self.text = text;
    NSArray<NSString *> *lines = [text componentsSeparatedByString:@"\n"];
    NSMutableArray<GearDevice *> *devices = [NSMutableArray array];
    for (NSUInteger i = LABELS; i < lines.count && devices.count < MOST; i++) {
        NSArray<NSString *> *part = [lines[i] componentsSeparatedByString:@"\t"];
        if (part.count < 5) continue;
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
        [devices addObject:d];
    }
    self.labels = lines;
    self.devices = devices;
    [self showItem];
    if (_panel && _grow.to > 0) {
        [self fill];
        [self place];
    }
}

- (void)remove {
    [_timer invalidate];
    _timer = nil;
    if (_outside) [NSEvent removeMonitor:_outside];
    _outside = nil;
    _panel.delegate = nil;
    [_panel orderOut:nil];
    [NSAppleEventManager.sharedAppleEventManager removeEventHandlerForEventClass:kCoreEventClass andEventID:kAEReopenApplication];
    [NSStatusBar.systemStatusBar removeStatusItem:self.item];
}

- (BOOL)owns:(NSWindow *)w { return w == _panel || w == self.item.button.window; }
@end

// ---- The red, yellow and green button

static const CGFloat HEADER = 55, LIGHTS = 16;  // The height of ui/shell/header.blood, and the space before the buttons.

// macOS keeps the buttons in a bar of its own height, lower than the header of the app.
static void centre_lights(NSWindow *w) {
    NSButton *close = [w standardWindowButton:NSWindowCloseButton];
    NSView *bar = close.superview.superview;
    if (!bar || !(w.styleMask & NSWindowStyleMaskFullSizeContentView) || (w.styleMask & NSWindowStyleMaskFullScreen) || [g_tray owns:w]) return;
    NSRect r = bar.frame;
    r.size.height = HEADER;
    r.origin.y = w.frame.size.height - HEADER;
    if (!NSEqualRects(r, bar.frame)) bar.frame = r;
    NSWindowButton kinds[] = { NSWindowCloseButton, NSWindowMiniaturizeButton, NSWindowZoomButton };
    for (int i = 0; i < 3; i++) {
        NSButton *b = [w standardWindowButton:kinds[i]];
        NSPoint to = { LIGHTS + 20 * i, round((HEADER - 1 - b.frame.size.height) / 2) };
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

// `text` as tray_win.c takes it. Returns 1 when the item is there.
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

// ---- The stage of the first start, see intro_win.c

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
