use super::{Activity, CALL_BUTTONS, Client, Scan};
use ::windows::{
    Win32::{
        Foundation::{CloseHandle, HWND, LPARAM},
        Media::Audio::*,
        System::{
            Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize},
            Threading::{
                OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
            },
        },
        UI::{
            Accessibility::{
                CUIAutomation8, IUIAutomation2, TreeScope_Descendants, UIA_ButtonControlTypeId,
                UIA_ControlTypePropertyId, UIA_IsOffscreenPropertyId, UIA_NamePropertyId,
            },
            WindowsAndMessaging::{EnumWindows, GetWindowThreadProcessId, IsWindowVisible},
        },
    },
    core::{BOOL, Interface, PWSTR, Result},
};

struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: balances either S_OK or S_FALSE on this same worker.
        unsafe { CoUninitialize() };
    }
}

pub(super) fn scan(excluded: u32) -> Scan {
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
        active.exclude(excluded);
        // No reason to inspect playback when no call-capable app has a live input.
        if active.input != 0 && active.result(|_| false) == Scan::Quiet && endpoints(&devices, eRender, &mut active).is_err() {
            return Scan::Unavailable;
        }
        active.result(|client| has_call_button(client).unwrap_or(false))
    }
}

// The audio process may be a helper. Match the owning executable of visible
// top-level windows to the same browser, without looking at window titles.
fn has_call_button(client: Client) -> Result<bool> {
    struct Search {
        client: Client,
        windows: Vec<HWND>,
    }
    unsafe extern "system" fn collect(hwnd: HWND, data: LPARAM) -> BOOL {
        // SAFETY: EnumWindows calls back synchronously with our Search pointer.
        unsafe {
            let search = &mut *(data.0 as *mut Search);
            if IsWindowVisible(hwnd).as_bool() {
                let mut pid = 0;
                GetWindowThreadProcessId(hwnd, Some(&mut pid));
                if pid != 0 && executable(pid).as_deref().and_then(Activity::client) == Some(search.client) {
                    search.windows.push(hwnd);
                }
            }
        }
        BOOL(1)
    }
    // SAFETY: scan runs on a COM worker. All conditions and elements stay on
    // this worker. The provider filters by role and exact label. We request
    // no page text and never invoke a control or bring a window to the front.
    unsafe {
        let mut search = Search { client, windows: Vec::new() };
        EnumWindows(Some(collect), LPARAM(std::ptr::addr_of_mut!(search) as isize))?;
        if search.windows.is_empty() {
            return Ok(false);
        }
        let ui: IUIAutomation2 = CoCreateInstance(&CUIAutomation8, None, CLSCTX_ALL)?;
        ui.SetConnectionTimeout(500)?;
        ui.SetTransactionTimeout(500)?;
        let button = ui.CreatePropertyCondition(UIA_ControlTypePropertyId, &UIA_ButtonControlTypeId.0.into())?;
        let visible = ui.CreatePropertyCondition(UIA_IsOffscreenPropertyId, &false.into())?;
        let names = CALL_BUTTONS
            .iter()
            .map(|name| ui.CreatePropertyCondition(UIA_NamePropertyId, &(*name).into()).map(Some))
            .collect::<Result<Vec<_>>>()?;
        let any_name = ui.CreateOrConditionFromNativeArray(&names)?;
        let filter = ui.CreateAndCondition(&ui.CreateAndCondition(&button, &visible)?, &any_name)?;
        let started = std::time::Instant::now();
        for hwnd in search.windows {
            if let Ok(window) = ui.ElementFromHandle(hwnd)
                && window.FindFirst(TreeScope_Descendants, &filter).is_ok()
            {
                return Ok(true);
            }
            if started.elapsed().as_millis() >= 1000 {
                break;
            }
        }
        Ok(false)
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
