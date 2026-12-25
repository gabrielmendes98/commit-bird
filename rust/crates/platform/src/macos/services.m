#import <AppKit/AppKit.h>
#import <AVFoundation/AVFoundation.h>
#import <CoreGraphics/CoreGraphics.h>
#import <ServiceManagement/ServiceManagement.h>
#import <dispatch/dispatch.h>
#include <stdbool.h>
#include <stdint.h>
#include <string.h>

int32_t commit_bird_macos_major_version(void) {
    @autoreleasepool {
        return (int32_t)[[NSProcessInfo processInfo] operatingSystemVersion].majorVersion;
    }
}

int32_t commit_bird_macos_apps_use_light(void) {
    @autoreleasepool {
        if (![NSThread isMainThread]) return -1;
        NSAppearanceName name = [NSApp.effectiveAppearance bestMatchFromAppearancesWithNames:
            @[NSAppearanceNameAqua, NSAppearanceNameDarkAqua]];
        if ([name isEqualToString:NSAppearanceNameAqua]) return 1;
        if ([name isEqualToString:NSAppearanceNameDarkAqua]) return 0;
        return -1;
    }
}

int32_t commit_bird_macos_microphone_status(void) {
    @autoreleasepool {
        return (int32_t)[AVCaptureDevice authorizationStatusForMediaType:AVMediaTypeAudio];
    }
}

bool commit_bird_macos_screen_granted(void) {
    if (@available(macOS 10.15, *)) {
        return CGPreflightScreenCaptureAccess();
    }
    return true;
}

bool commit_bird_macos_open_settings(const char *uri) {
    @autoreleasepool {
        NSString *value = [NSString stringWithUTF8String:uri];
        NSURL *url = [NSURL URLWithString:value];
        return url != nil && [[NSWorkspace sharedWorkspace] openURL:url];
    }
}

static bool service_available(void) {
    return [[[NSBundle mainBundle] bundlePath].pathExtension isEqualToString:@"app"];
}

int32_t commit_bird_macos_login_service_status(void) {
    @autoreleasepool {
        if (@available(macOS 13.0, *)) {
            if (service_available()) {
                return (int32_t)SMAppService.mainAppService.status;
            }
        }
        return -1;
    }
}

static bool report_error(char **error, NSString *message) {
    if (error != NULL) {
        *error = strdup(message.UTF8String);
    }
    return false;
}

bool commit_bird_macos_login_service_set(bool enabled, char **error) {
    @autoreleasepool {
        if (@available(macOS 13.0, *)) {
            SMAppService *service = SMAppService.mainAppService;
            SMAppServiceStatus before = service.status;
            if (enabled && before == SMAppServiceStatusEnabled) { return true; }
            if (!enabled && (before == SMAppServiceStatusNotRegistered || before == SMAppServiceStatusNotFound)) { return true; }

            NSError *failure = nil;
            BOOL success = enabled ? [service registerAndReturnError:&failure] : [service unregisterAndReturnError:&failure];
            if (enabled && service.status == SMAppServiceStatusRequiresApproval) {
                return report_error(error, @"Allow Commit Bird in System Settings → General → Login Items & Extensions to launch at login.");
            }
            if (!success) {
                return report_error(error, failure.localizedDescription ?: @"Could not update the macOS login item.");
            }
            return true;
        }
        return report_error(error, @"The macOS main app login service is unavailable.");
    }
}

static NSURL *agent_directory(void) {
    return [NSURL fileURLWithPath:[NSHomeDirectory() stringByAppendingPathComponent:@"Library/LaunchAgents"] isDirectory:YES];
}

static NSURL *agent_url(const char *label) {
    NSString *name = [NSString stringWithUTF8String:label];
    return [agent_directory() URLByAppendingPathComponent:[name stringByAppendingPathExtension:@"plist"]];
}

bool commit_bird_macos_launch_agent_read(const char *label, char **executable, char **error) {
    @autoreleasepool {
        NSURL *url = agent_url(label);
        if (![[NSFileManager defaultManager] fileExistsAtPath:url.path]) { return true; }
        NSDictionary *agent = [NSDictionary dictionaryWithContentsOfURL:url];
        NSArray *arguments = agent[@"ProgramArguments"];
        if (![arguments isKindOfClass:NSArray.class] || ![arguments.firstObject isKindOfClass:NSString.class]) {
            return report_error(error, @"Could not read the macOS login item.");
        }
        *executable = strdup([arguments.firstObject UTF8String]);
        return *executable != NULL;
    }
}

bool commit_bird_macos_launch_agent_enabled(const char *label) {
    @autoreleasepool {
        if (@available(macOS 13.0, *)) {
            // A new plist is loaded at the next login. The approval status also detects a
            // user disabling an already installed agent in System Settings.
            return [SMAppService statusForLegacyURL:agent_url(label)] != SMAppServiceStatusRequiresApproval;
        }
        return true;
    }
}

bool commit_bird_macos_launch_agent_write(const char *label, const char *executable, char **error) {
    @autoreleasepool {
        NSFileManager *manager = [NSFileManager defaultManager];
        NSURL *url = agent_url(label);
        NSError *failure = nil;
        if (executable == NULL) {
            if (![manager fileExistsAtPath:url.path]) { return true; }
            if ([manager removeItemAtURL:url error:&failure]) { return true; }
            return report_error(error, failure.localizedDescription ?: @"Could not remove the macOS login item.");
        }

        if (![manager createDirectoryAtURL:agent_directory() withIntermediateDirectories:YES attributes:nil error:&failure]) {
            return report_error(error, failure.localizedDescription);
        }
        NSString *path = [NSString stringWithUTF8String:executable];
        NSDictionary *agent = @{
            @"Label": [NSString stringWithUTF8String:label],
            @"ProgramArguments": @[path],
            @"RunAtLoad": @YES,
            @"LimitLoadToSessionType": @"Aqua",
        };
        NSData *plist = [NSPropertyListSerialization dataWithPropertyList:agent format:NSPropertyListXMLFormat_v1_0 options:0 error:&failure];
        if (plist != nil && [plist writeToURL:url options:NSDataWritingAtomic error:&failure]) { return true; }
        return report_error(error, failure.localizedDescription ?: @"Could not write the macOS login item.");
    }
}

void commit_bird_request_microphone(void) {
    // Called on a background worker. Keep the UI in its pending state until
    // AVFoundation replies, even if the prompt temporarily changes app focus.
    dispatch_semaphore_t reply = dispatch_semaphore_create(0);
    [AVCaptureDevice requestAccessForMediaType:AVMediaTypeAudio completionHandler:^(BOOL granted) {
        (void)granted;
        dispatch_semaphore_signal(reply);
    }];
    dispatch_semaphore_wait(reply, dispatch_time(DISPATCH_TIME_NOW, 120 * NSEC_PER_SEC));
}

void commit_bird_request_screen(void) {
    if (@available(macOS 10.15, *)) {
        CGRequestScreenCaptureAccess();
    }
}
