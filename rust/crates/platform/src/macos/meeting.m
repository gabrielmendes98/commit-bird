// Core Audio process objects expose stream activity without starting a tap
// or opening a microphone. All properties below are read on a worker.
#import <Foundation/Foundation.h>
#import <CoreAudio/CoreAudio.h>
#import <AppKit/AppKit.h>
#import <ApplicationServices/ApplicationServices.h>
#include <unistd.h>

bool commit_bird_call_detection_available(void) {
    // Keep the bridge independent of the compiler-rt availability helper,
    // which is absent when rustc links this archive into the desktop app.
    @autoreleasepool {
        NSOperatingSystemVersion version = [[NSProcessInfo processInfo] operatingSystemVersion];
        return version.majorVersion > 14 || (version.majorVersion == 14 && version.minorVersion >= 2);
    }
}

static bool readProperty(AudioObjectID object, AudioObjectPropertySelector selector,
                         void *out, UInt32 size) {
    AudioObjectPropertyAddress address = {
        selector, kAudioObjectPropertyScopeGlobal, kAudioObjectPropertyElementMain
    };
    UInt32 bytes = size;
    return AudioObjectGetPropertyData(object, &address, 0, NULL, &bytes, out) == noErr && bytes == size;
}

typedef void (*ObserveClient)(void *, const char *, bool, bool);

typedef bool (*MatchesButton)(const char *);

static id attribute(AXUIElementRef element, CFStringRef key) {
    CFTypeRef value = NULL;
    if (AXUIElementCopyAttributeValue(element, key, &value) != kAXErrorSuccess) return nil;
    return CFBridgingRelease(value);
}

// Only inspect buttons in web content. Do not ask for window titles, field
// values, addresses or document text. Limit both work and AX messaging time.
static bool hasCallButton(AXUIElementRef node, bool inPage, MatchesButton matches,
                          unsigned depth, unsigned *remaining, NSTimeInterval deadline) {
    if (depth > 48 || !*remaining || NSProcessInfo.processInfo.systemUptime >= deadline) return false;
    --*remaining;
    AXUIElementSetMessagingTimeout(node, 0.1f);
    NSString *role = attribute(node, kAXRoleAttribute);
    if (!role) return false;
    if ([role isEqualToString:@"AXButton"]) {
        if (inPage) {
            for (NSString *key in @[@"AXDescription", @"AXTitle"]) {
                id name = attribute(node, (__bridge CFStringRef)key);
                if ([name isKindOfClass:NSString.class] && [name UTF8String] && matches([name UTF8String])) return true;
            }
        }
        return false;
    }
    if ([role isEqualToString:@"AXStaticText"] || [role isEqualToString:@"AXTextArea"] ||
        [role isEqualToString:@"AXTextField"] || [role isEqualToString:@"AXToolbar"]) return false;
    inPage |= [role isEqualToString:@"AXWebArea"];
    CFArrayRef children = NULL;
    if (AXUIElementCopyAttributeValues(node, kAXChildrenAttribute, 0, 128, &children) != kAXErrorSuccess)
        return false;
    NSArray *items = CFBridgingRelease(children);
    for (id item in items) {
        if (!*remaining || NSProcessInfo.processInfo.systemUptime >= deadline) break;
        if (CFGetTypeID((__bridge CFTypeRef)item) == AXUIElementGetTypeID() &&
            hasCallButton((__bridge AXUIElementRef)item, inPage, matches, depth + 1, remaining, deadline))
            return true;
    }
    return false;
}

bool commit_bird_browser_joined(uint32_t client, bool (*matchesClient)(uint32_t, const char *),
                                MatchesButton matchesButton) {
    @autoreleasepool {
        // Never trigger an Accessibility consent dialog from the background.
        if (!AXIsProcessTrusted()) return false;
        NSTimeInterval deadline = NSProcessInfo.processInfo.systemUptime + 0.8;
        unsigned remaining = 1000;
        for (NSRunningApplication *app in NSWorkspace.sharedWorkspace.runningApplications) {
            const char *bundle = app.bundleIdentifier.UTF8String;
            if (!bundle || app.activationPolicy != NSApplicationActivationPolicyRegular ||
                !matchesClient(client, bundle)) continue;
            AXUIElementRef browser = AXUIElementCreateApplication(app.processIdentifier);
            if (!browser) continue;
            AXUIElementSetMessagingTimeout(browser, 0.1f);
            NSArray *windows = attribute(browser, kAXWindowsAttribute);
            CFRelease(browser);
            for (id window in windows) {
                if (hasCallButton((__bridge AXUIElementRef)window, false, matchesButton, 0, &remaining, deadline))
                    return true;
            }
        }
        return false;
    }
}

bool commit_bird_scan_calls(void *state, ObserveClient observe) {
    if (commit_bird_call_detection_available()) {
        @autoreleasepool {
            AudioObjectPropertyAddress address = {
                kAudioHardwarePropertyProcessObjectList,
                kAudioObjectPropertyScopeGlobal, kAudioObjectPropertyElementMain
            };
            UInt32 bytes = 0;
            if (AudioObjectGetPropertyDataSize(kAudioObjectSystemObject, &address, 0, NULL, &bytes) != noErr)
                return false;
            if (bytes == 0) return true;
            NSMutableData *data = [NSMutableData dataWithLength:bytes];
            AudioObjectID *objects = data.mutableBytes;
            if (!objects || AudioObjectGetPropertyData(kAudioObjectSystemObject, &address, 0, NULL,
                                                        &bytes, objects) != noErr) return false;
            for (size_t i = 0; i < bytes / sizeof(AudioObjectID); ++i) {
                AudioObjectID object = objects[i];
                pid_t pid = 0;
                UInt32 input = 0, output = 0;
                if (!readProperty(object, kAudioProcessPropertyPID, &pid, sizeof(pid))
                    || pid <= 0 || pid == getpid()) continue;
                readProperty(object, kAudioProcessPropertyIsRunningInput, &input, sizeof(input));
                readProperty(object, kAudioProcessPropertyIsRunningOutput, &output, sizeof(output));
                if (!input && !output) continue;
                CFStringRef value = NULL;
                if (!readProperty(object, kAudioProcessPropertyBundleID, &value, sizeof(value)) || !value)
                    continue;
                NSString *bundle = CFBridgingRelease(value);
                const char *name = bundle.UTF8String;
                if (name) observe(state, name, input != 0, output != 0);
            }
            return true;
        }
    }
    return false;
}
