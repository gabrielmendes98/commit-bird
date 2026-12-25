type Device = {
    platform?: string;
    userAgent?: string;
    maxTouchPoints?: number;
    userAgentData?: { platform?: string; mobile?: boolean };
};

/** Never choose a CPU architecture or initiate a download based on a browser hint. */
export function downloadPanel(device: Device) {
    const ua = device.userAgent ?? "";
    const platform = device.userAgentData?.platform || device.platform || "";
    if (device.userAgentData?.mobile || /Android|iP(hone|ad|od)|Mobile|CrOS/i.test(ua)) {
        return "#platforms";
    }
    if (
        /^Win(32|64|dows)$/i.test(platform) &&
        /Windows NT (10|11)\./i.test(ua) &&
        /Win64|x64|WOW64/i.test(ua) &&
        !/ARM|aarch64|Macintosh|Linux/i.test(ua)
    ) {
        return "#download";
    }
    // iPadOS can report both Macintosh and MacIntel in desktop browsing mode.
    if (
        /^Mac(Intel|OS)?$/i.test(platform) &&
        /Macintosh/i.test(ua) &&
        !/Windows|Linux/i.test(ua) &&
        (device.maxTouchPoints ?? 0) < 2
    ) {
        return "#mac-setup";
    }
    return "#platforms";
}
