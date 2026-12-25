// A local window-state probe. Never reads screen pixels or requests permissions.
// Build from rust/ with clang -fobjc-arc -framework AppKit crates/platform/examples/probe_appkit.m -o /tmp/commit-bird-appkit
#import "../src/macos/windows.m"
#include <assert.h>
#include <stdio.h>

int main(void) {
    @autoreleasepool {
        [NSApplication sharedApplication];
        [NSApp finishLaunching];
        MCRect display, work;
        if (!mc_display(0, &display, &work)) {
            fputs("No AppKit display available. Run from a desktop session.\n", stderr);
            return 2;
        }
        bool accessory = mc_accessory(true);
        if (!accessory) fprintf(stderr, "Activation policy request rejected (policy %ld).\n", (long)NSApp.activationPolicy);
        assert(display.width >= work.width && display.height >= work.height);
        NSPanel *panel = [[NSPanel alloc] initWithContentRect:NSMakeRect(0, 0, 100, 60)
            styleMask:NSWindowStyleMaskBorderless | NSWindowStyleMaskNonactivatingPanel
            backing:NSBackingStoreBuffered defer:NO];
        panel.releasedWhenClosed = NO;
        NSInteger number = mc_window_number((__bridge void *)panel.contentView);
        assert(number > 0 && mc_popup(number));
        assert(mc_set_bounds(number, true, (MCRect){ work.x + 10, work.y + 10, 120, 80 }));
        MCRect bounds;
        assert(mc_bounds(number, true, &bounds));
        assert(bounds.x == work.x + 10 && bounds.y == work.y + 10);
        assert(bounds.width == 120 && bounds.height == 80);
        assert(mc_tool(number, true) && mc_tool_enabled(number));
        assert(mc_click_through(number, true) && mc_click_through_enabled(number));
        assert(mc_no_activate(number, true));
        assert(mc_protection(number, true) && mc_protection_requested(number));
        assert(mc_show(number, false) && mc_visible(number));
        NSWindow *key = NSApp.keyWindow;
        panel.contentView.needsDisplay = NO;
        assert(mc_request_display((__bridge void *)panel.contentView));
        assert(panel.contentView.needsDisplay && NSApp.keyWindow == key);
        assert(mc_hide(number) && !mc_visible(number));
        assert(!mc_request_display((__bridge void *)panel.contentView) && !mc_visible(number));
        assert(!mc_request_display(NULL));
        assert(mc_protection(number, false) && !mc_protection_requested(number));
        assert(mc_no_activate(number, false));
        assert(mc_click_through(number, false) && !mc_click_through_enabled(number));
        assert(mc_tool(number, false) && !mc_tool_enabled(number));
        assert(!mc_protection(0, true));
        [panel close];
        if (!accessory) {
            fputs("Other window checks passed. Activation policy failed.\n", stderr);
            return 1;
        }
        puts("PASS AppKit window state and restore. Capture exclusion was not measured.");
    }
    return 0;
}
