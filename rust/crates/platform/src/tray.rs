//! Notification-area or menu-bar icon with a context menu: the replacement for Electron `Tray` +
//! `Menu.buildFromTemplate(trayTemplate())` (`src/main.ts:686-720`).
//!
//! On Windows `tray-icon` owns a hidden window on the creating thread, so create, update, poll and
//! drop the [`Tray`] on the thread that pumps the Win32 message loop (GPUI's main thread); `Tray`
//! is `!Send`. On macOS the menu-bar status item is also main-thread affine. Clicks are delivered through `muda`'s process-wide `MenuEvent::receiver()`, which
//! only [`Tray::poll`] may drain. Left and right clicks both open the menu (on macOS, which the
//! original targeted, any click opened it).

/// One row of the tray menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TrayItem {
    /// A clickable row; `id` comes back from [`Tray::poll`].
    Item { id: String, label: String, enabled: bool },
    Separator,
}

impl TrayItem {
    pub fn item(id: &str, label: &str, enabled: bool) -> Self {
        Self::Item { id: id.to_string(), label: label.to_string(), enabled }
    }
}

/// Windows truncates notification-icon tooltips to 127 UTF-16 units (`NOTIFYICONDATAW::szTip`).
pub fn truncate_tooltip(tooltip: &str) -> String {
    let mut units = 0;
    let mut out = String::new();
    for c in tooltip.chars() {
        units += c.len_utf16();
        if units > 127 {
            break;
        }
        out.push(c);
    }
    out
}

pub use imp::Tray;

#[cfg(any(windows, target_os = "macos"))]
mod imp {
    use super::TrayItem;
    #[cfg(windows)]
    use super::truncate_tooltip;
    use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
    use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent, TrayIconId};

    /// The tray icon and its menu. Dropping it removes the icon.
    pub struct Tray {
        icon: TrayIcon,
        items: Vec<(String, MenuItem)>,
        left_action: Option<String>,
    }

    fn decode_icon(png: &[u8]) -> Result<Icon, String> {
        let image = image::load_from_memory(png).map_err(|e| format!("Could not read the tray icon: {e}"))?.to_rgba8();
        let (width, height) = image.dimensions();
        Icon::from_rgba(image.into_raw(), width, height).map_err(|e| format!("Could not use the tray icon: {e}"))
    }

    fn build_menu(items: &[TrayItem], icon_id: &TrayIconId) -> Result<(Menu, Vec<(String, MenuItem)>), String> {
        let menu = Menu::new();
        let mut entries = Vec::new();
        for item in items {
            match item {
                TrayItem::Item { id, label, enabled } => {
                    // Native menu events can still be queued when an icon was removed in
                    // stealth mode. IDs belong to this icon's lifetime, so recreating it
                    // cannot replay a prior action against the new tray.
                    let entry = MenuItem::with_id(format!("{}:{id}", icon_id.0), label, *enabled, None);
                    menu.append(&entry).map_err(|e| format!("Could not build the tray menu: {e}"))?;
                    entries.push((id.clone(), entry));
                }
                TrayItem::Separator => menu
                    .append(&PredefinedMenuItem::separator())
                    .map_err(|e| format!("Could not build the tray menu: {e}"))?,
            }
        }
        Ok((menu, entries))
    }

    impl Tray {
        /// `new Tray(icon)` + `setToolTip("Meeting Copilot")` + `setContextMenu(items)`.
        /// `icon_png` is any PNG (16x16 or 32x32 work best).
        pub fn new(icon_png: &[u8], items: &[TrayItem]) -> Result<Tray, String> {
            let builder = TrayIconBuilder::new();
            let (menu, items) = build_menu(items, builder.id())?;
            let icon = builder
                .with_icon(decode_icon(icon_png)?)
                .with_tooltip(crate::APP_NAME)
                .with_menu(Box::new(menu))
                .with_menu_on_left_click(true)
                .build()
                .map_err(|e| format!("Could not create the tray icon: {e}"))?;
            Ok(Tray { icon, items, left_action: None })
        }

        /// Reserve the primary click for an app panel. Right-click keeps the native menu.
        pub fn on_left_click(&mut self, action: &str) {
            self.icon.set_show_menu_on_left_click(false);
            self.left_action = Some(action.to_owned());
        }

        /// Replace the whole menu (`tray.setContextMenu(Menu.buildFromTemplate(..))`).
        pub fn set_items(&mut self, items: &[TrayItem]) -> Result<(), String> {
            let (menu, items) = build_menu(items, self.icon.id())?;
            self.icon.set_menu(Some(Box::new(menu)));
            self.items = items;
            Ok(())
        }

        /// Ids of menu items clicked since the last poll, oldest first.
        pub fn poll(&mut self) -> Vec<String> {
            let mut ids = Vec::new();
            while let Ok(event) = TrayIconEvent::receiver().try_recv() {
                if let TrayIconEvent::Click { id, button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event
                    && id == self.icon.id()
                    && let Some(action) = &self.left_action
                {
                    ids.push(action.clone());
                }
            }
            while let Ok(event) = MenuEvent::receiver().try_recv() {
                if let Some((id, _)) = self.items.iter().find(|(_, item)| event.id == item.id()) {
                    ids.push(id.clone());
                }
            }
            ids
        }

        pub fn set_tooltip(&self, tooltip: &str) -> Result<(), String> {
            #[cfg(windows)]
            let tooltip = truncate_tooltip(tooltip);
            #[cfg(target_os = "macos")]
            let tooltip = tooltip.to_owned();
            self.icon
                .set_tooltip(Some(tooltip))
                .map_err(|e| format!("Could not update the tray tooltip: {e}"))
        }

        /// `tray.setTitle(..)`: text next to the icon on macOS; Windows has no tray title, so
        /// this does nothing there (as in Electron).
        pub fn set_title(&self, title: &str) {
            self.icon.set_title(Some(title));
        }

        /// Enable or disable the menu item `id`; returns whether it exists.
        pub fn set_enabled(&self, id: &str, enabled: bool) -> bool {
            self.item(id).map(|item| item.set_enabled(enabled)).is_some()
        }

        /// Change the label of menu item `id`; returns whether it exists.
        pub fn set_label(&self, id: &str, label: &str) -> bool {
            self.item(id).map(|item| item.set_text(label)).is_some()
        }

        /// Whether menu item `id` is enabled (`None` if there is no such item).
        pub fn is_enabled(&self, id: &str) -> Option<bool> {
            self.item(id).map(MenuItem::is_enabled)
        }

        pub fn set_icon(&self, icon_png: &[u8]) -> Result<(), String> {
            self.icon
                .set_icon(Some(decode_icon(icon_png)?))
                .map_err(|e| format!("Could not update the tray icon: {e}"))
        }

        pub fn set_session_icon(&self, png: &[u8], paused: bool) -> Result<(), String> {
            let mut image = image::load_from_memory(png).map_err(|e| e.to_string())?.to_rgba8();
            let (w, h) = image.dimensions();
            let r = w.min(h) as i32 / 5;
            for (x, y, pixel) in image.enumerate_pixels_mut() {
                let distance = (x as i32 - w as i32 + r + 1).pow(2) + (y as i32 - h as i32 + r + 1).pow(2);
                if distance <= r * r {
                    *pixel = image::Rgba(if paused { [255, 196, 95, 255] } else { [76, 220, 147, 255] });
                } else if distance <= (r + 2).pow(2) {
                    *pixel = image::Rgba([32, 33, 37, 255]);
                }
            }
            let icon = Icon::from_rgba(image.into_raw(), w, h).map_err(|e| e.to_string())?;
            self.icon.set_icon(Some(icon)).map_err(|e| e.to_string())
        }

        /// Raw `HWND` of the tray's hidden window (Windows diagnostics).
        pub fn window_handle(&self) -> isize {
            #[cfg(windows)]
            { self.icon.window_handle() as isize }
            #[cfg(target_os = "macos")]
            { 0 }
        }

        fn item(&self, id: &str) -> Option<&MenuItem> {
            self.items.iter().find(|(item_id, _)| item_id == id).map(|(_, item)| item)
        }
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
mod imp {
    use super::TrayItem;

    /// Not available on this platform yet: [`Tray::new`] always fails.
    pub struct Tray {
        _private: (),
    }

    impl Tray {
        pub fn new(_icon_png: &[u8], _items: &[TrayItem]) -> Result<Tray, String> {
            Err(crate::not_supported("The tray icon"))
        }
        pub fn on_left_click(&mut self, _: &str) {}
        pub fn set_session_icon(&self, _: &[u8], _: bool) -> Result<(), String> {
            Err(crate::not_supported("The tray icon"))
        }
        pub fn set_items(&mut self, _items: &[TrayItem]) -> Result<(), String> {
            Err(crate::not_supported("The tray icon"))
        }
        pub fn poll(&mut self) -> Vec<String> {
            Vec::new()
        }
        pub fn set_tooltip(&self, _tooltip: &str) -> Result<(), String> {
            Err(crate::not_supported("The tray icon"))
        }
        pub fn set_title(&self, _title: &str) {}
        pub fn set_enabled(&self, _id: &str, _enabled: bool) -> bool {
            false
        }
        pub fn set_label(&self, _id: &str, _label: &str) -> bool {
            false
        }
        pub fn is_enabled(&self, _id: &str) -> Option<bool> {
            None
        }
        pub fn set_icon(&self, _icon_png: &[u8]) -> Result<(), String> {
            Err(crate::not_supported("The tray icon"))
        }
        pub fn window_handle(&self) -> isize {
            0
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tooltips_fit_the_windows_limit() {
        assert_eq!(truncate_tooltip("Meeting Copilot — listening"), "Meeting Copilot — listening");
        let long = "x".repeat(200);
        assert_eq!(truncate_tooltip(&long).len(), 127);
        let emoji = "😀".repeat(64); // 2 UTF-16 units each
        assert_eq!(truncate_tooltip(&emoji).chars().count(), 63);
    }
}
