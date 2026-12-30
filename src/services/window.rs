//! 原生窗口控制辅助（自定义标题栏）。

use gpui::Window;

/// 切换最大化 / 还原。
///
/// GPUI 的 `zoom_window()` 在 Windows 上只会最大化；还原需要调用 Win32 `ShowWindow(SW_RESTORE)`。
pub fn toggle_maximize(window: &mut Window) {
    #[cfg(not(target_os = "windows"))]
    {
        if !window.is_maximized() {
            window.zoom_window();
        }
    }

    #[cfg(target_os = "windows")]
    {
        if !window.is_maximized() {
            window.zoom_window();
            return;
        }

        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        use windows::Win32::Foundation::HWND;
        use windows::Win32::UI::WindowsAndMessaging::{SW_RESTORE, ShowWindowAsync};

        if let Ok(handle) = HasWindowHandle::window_handle(window)
            && let RawWindowHandle::Win32(win32) = handle.as_raw()
        {
            let hwnd = HWND(win32.hwnd.get() as *mut core::ffi::c_void);
            // SAFETY: hwnd 来自当前窗口的 raw-window-handle，窗口生命周期由 GPUI 保证。
            unsafe {
                let _ = ShowWindowAsync(hwnd, SW_RESTORE);
            }
        }
    }
}
