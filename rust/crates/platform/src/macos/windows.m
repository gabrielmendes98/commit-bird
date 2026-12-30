// Minimal AppKit boundary. Rust stores a window number, never a borrowed pointer.
// AppKit coordinates start at the bottom left. Keep the desktop in logical points.
#import <AppKit/AppKit.h>
#import <QuartzCore/CALayer.h>

typedef struct { int32_t x, y, width, height; } MCRect;

static CGFloat mainHeight(void) {
    return NSScreen.screens.firstObject.frame.size.height;
}

static MCRect fromAppKit(NSRect frame) {
    return (MCRect){ lround(NSMinX(frame)), lround(mainHeight() - NSMaxY(frame)),
                     lround(NSWidth(frame)), lround(NSHeight(frame)) };
}

static NSWindow *lookup(NSInteger number) {
    if (!NSThread.isMainThread || number <= 0) return nil;
    return [NSApp windowWithWindowNumber:number];
}

// AppKit asks for the application icon when GPUI queries a new window's tab
// group. Avoid a synchronous IconServices lookup on the main thread. Named
// images can be evicted unless the application also holds a strong reference.
void mc_register_app_icon(void) {
    static NSImage *icon;
    if (!NSThread.isMainThread || icon) return;
    NSURL *url = [NSBundle.mainBundle URLForResource:@"AppIcon" withExtension:@"icns"];
    if (!url) return; // An unpackaged development build has no bundle resources.
    NSImage *image = [[NSImage alloc] initWithContentsOfURL:url];
    if (image.isValid && [image setName:NSImageNameApplicationIcon]) icon = image;
}

NSInteger mc_window_number(void *view) {
    if (!NSThread.isMainThread || !view) return 0;
    return ((__bridge NSView *)view).window.windowNumber;
}

// Request one AppKit display pass for GPUI's actual layer-backed view.
// AppKit decides when to draw. Never order a window forward or change focus.
bool mc_request_display(void *view) {
    if (!NSThread.isMainThread || !view) return false;
    NSView *native = (__bridge NSView *)view;
    if (!native.window.isVisible || native.window.isMiniaturized) return false;
    native.needsDisplay = YES;
    [native.layer setNeedsDisplay];
    return true;
}

NSInteger mc_foreground(void) {
    return NSThread.isMainThread && NSApp.isActive ? NSApp.keyWindow.windowNumber : 0;
}

bool mc_hide(NSInteger number) {
    NSWindow *window = lookup(number);
    [window orderOut:nil];
    return window != nil;
}

bool mc_show(NSInteger number, bool focus) {
    NSWindow *window = lookup(number);
    if (!window) return false;
    if (focus) {
        if (window.isMiniaturized) [window deminiaturize:nil];
        // Version checks via @available pull in compiler-rt symbols that
        // rustc does not link when embedding this Objective-C archive.
        if ([NSApp respondsToSelector:@selector(activate)]) [NSApp performSelector:@selector(activate)];
        else [NSApp activateIgnoringOtherApps:YES];
        [window makeKeyAndOrderFront:nil];
    } else {
        [window orderFrontRegardless];
    }
    return true;
}

bool mc_visible(NSInteger number) { return lookup(number).isVisible; }
bool mc_minimized(NSInteger number) { return lookup(number).isMiniaturized; }

void mc_zoom(NSInteger number, bool maximize) {
    NSWindow *window = lookup(number);
    if (window.isMiniaturized) [window deminiaturize:nil];
    if (window.isZoomed != maximize) [window zoom:nil];
}

bool mc_bounds(NSInteger number, bool client, MCRect *output) {
    NSWindow *window = lookup(number);
    if (!window) return false;
    NSRect frame = window.frame;
    *output = fromAppKit(client ? [window contentRectForFrameRect:frame] : frame);
    return true;
}

bool mc_set_bounds(NSInteger number, bool client, MCRect rect) {
    NSWindow *window = lookup(number);
    if (!window || rect.width <= 0 || rect.height <= 0) return false;
    NSRect frame = NSMakeRect(rect.x, mainHeight() - rect.y - rect.height, rect.width, rect.height);
    [window setFrame:client ? [window frameRectForContentRect:frame] : frame display:YES animate:NO];
    return true;
}

bool mc_topmost(NSInteger number, bool on) {
    NSWindow *window = lookup(number);
    window.level = on ? NSFloatingWindowLevel : NSNormalWindowLevel;
    return window != nil;
}

bool mc_click_through(NSInteger number, bool on) {
    NSWindow *window = lookup(number);
    window.ignoresMouseEvents = on;
    return window && window.ignoresMouseEvents == on;
}

bool mc_click_through_enabled(NSInteger number) { return lookup(number).ignoresMouseEvents; }

// Legacy sharingType is only a request. ScreenCaptureKit may still capture this window.
bool mc_protection(NSInteger number, bool on) {
    NSWindow *window = lookup(number);
    if (!window) return false;
    window.sharingType = on ? NSWindowSharingNone : NSWindowSharingReadOnly;
    return (window.sharingType == NSWindowSharingNone) == on;
}

bool mc_protection_requested(NSInteger number) {
    NSWindow *window = lookup(number);
    return window && window.sharingType == NSWindowSharingNone;
}

bool mc_tool(NSInteger number, bool on) {
    NSWindow *window = lookup(number);
    if (!window) return false;
    NSWindowCollectionBehavior behavior = window.collectionBehavior;
    behavior &= ~(NSWindowCollectionBehaviorManaged | NSWindowCollectionBehaviorTransient |
                  NSWindowCollectionBehaviorStationary | NSWindowCollectionBehaviorIgnoresCycle |
                  NSWindowCollectionBehaviorParticipatesInCycle);
    if (on) behavior |= NSWindowCollectionBehaviorTransient | NSWindowCollectionBehaviorIgnoresCycle;
    window.collectionBehavior = behavior;
    window.excludedFromWindowsMenu = on;
    return true;
}

bool mc_tool_enabled(NSInteger number) { return lookup(number).isExcludedFromWindowsMenu; }

bool mc_accessory(bool on) {
    if (!NSThread.isMainThread) return false;
    NSApplicationActivationPolicy policy = on ? NSApplicationActivationPolicyAccessory : NSApplicationActivationPolicyRegular;
    if (NSApp.activationPolicy == policy) return true;
    return [NSApp setActivationPolicy:policy];
}

bool mc_no_activate(NSInteger number, bool on) {
    NSWindow *window = lookup(number);
    if (!window) return false;
    // GPUI popups may be plain windows. orderFrontRegardless + ignored mouse
    // events avoid activation on either class without changing its style mask.
    if ([window isKindOfClass:NSPanel.class]) ((NSPanel *)window).becomesKeyOnlyIfNeeded = on;
    if (on && window.isKeyWindow) [window resignKeyWindow];
    return true;
}

bool mc_popup(NSInteger number) {
    NSWindow *window = lookup(number);
    if (!window) return false;
    window.animationBehavior = NSWindowAnimationBehaviorNone;
    window.hidesOnDeactivate = NO;
    window.hasShadow = NO;
    window.collectionBehavior = NSWindowCollectionBehaviorCanJoinAllSpaces |
        NSWindowCollectionBehaviorFullScreenAuxiliary | NSWindowCollectionBehaviorTransient |
        NSWindowCollectionBehaviorIgnoresCycle;
    return mc_topmost(number, true);
}

bool mc_display(uint32_t index, MCRect *bounds, MCRect *work) {
    if (!NSThread.isMainThread) return false;
    NSArray<NSScreen *> *screens = NSScreen.screens;
    if (index >= screens.count) return false;
    *bounds = fromAppKit(screens[index].frame);
    *work = fromAppKit(screens[index].visibleFrame);
    return true;
}

bool mc_cursor(int32_t *x, int32_t *y) {
    if (!NSThread.isMainThread) return false;
    NSPoint point = NSEvent.mouseLocation;
    *x = floor(point.x);
    *y = floor(mainHeight() - point.y);
    return true;
}

void mc_flush(void) {
    if (NSThread.isMainThread) [NSApp updateWindows];
}
