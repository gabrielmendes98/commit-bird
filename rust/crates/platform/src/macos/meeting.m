// Core Audio process objects expose stream activity without starting a tap
// or opening a microphone. All properties below are read on a worker.
#import <Foundation/Foundation.h>
#import <CoreAudio/CoreAudio.h>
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
