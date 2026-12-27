use super::{Activity, Scan};
use ::windows::{
    Win32::{
        Foundation::CloseHandle,
        Media::Audio::*,
        System::{
            Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize},
            Threading::{
                OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
            },
        },
    },
    core::{Interface, PWSTR, Result},
};

struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: balances either S_OK or S_FALSE on this same worker.
        unsafe { CoUninitialize() };
    }
}

pub(super) fn scan() -> Scan {
    // SAFETY: the COM interfaces stay on this thread and drop before the apartment.
    unsafe {
        if CoInitializeEx(None, COINIT_MULTITHREADED).is_err() {
            return Scan::Unavailable;
        }
        let _apartment = Apartment;
        let Ok(devices) = CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL) else {
            return Scan::Unavailable;
        };
        let mut active = Activity::default();
        if endpoints(&devices, eCapture, &mut active).is_err() {
            return Scan::Unavailable;
        }
        // No reason to inspect playback when no call-capable app has a live input.
        if active.input != 0 && active.result() == Scan::Quiet && endpoints(&devices, eRender, &mut active).is_err() {
            return Scan::Unavailable;
        }
        active.result()
    }
}

fn endpoints(devices: &IMMDeviceEnumerator, flow: EDataFlow, active: &mut Activity) -> Result<()> {
    // SAFETY: enumerate sessions on all active endpoints, including non-default headsets.
    // A device or client may disappear between calls. Keep checking the other devices.
    unsafe {
        let endpoints = devices.EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE)?;
        let count = endpoints.GetCount()?;
        let mut read = 0;
        for i in 0..count {
            let Ok(device) = endpoints.Item(i) else { continue };
            let Ok(manager) = device.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) else { continue };
            let Ok(sessions) = manager.GetSessionEnumerator() else { continue };
            let Ok(total) = sessions.GetCount() else { continue };
            read += 1;
            for index in 0..total {
                let Ok(control) = sessions.GetSession(index) else { continue };
                if control.GetState().ok() != Some(AudioSessionStateActive) {
                    continue;
                }
                let Ok(session) = control.cast::<IAudioSessionControl2>() else { continue };
                let Ok(pid) = session.GetProcessId() else { continue };
                if pid == 0 || pid == std::process::id() {
                    continue;
                }
                if let Some(name) = executable(pid) {
                    active.add(&name, flow == eCapture, flow == eRender);
                }
            }
        }
        if count > 0 && read == 0 {
            return Err(::windows::core::Error::from_hresult(::windows::Win32::Foundation::E_FAIL));
        }
    }
    Ok(())
}

fn executable(pid: u32) -> Option<String> {
    let mut path = [0u16; 2048];
    let mut len = path.len() as u32;
    // SAFETY: only request metadata. Close the handle even if the query fails.
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let result = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(path.as_mut_ptr()), &mut len);
        let _ = CloseHandle(h);
        result.ok()?;
    }
    let name = path.get(..len as usize)?.rsplit(|c| *c == b'\\' as u16).next()?;
    String::from_utf16(name).ok()
}
