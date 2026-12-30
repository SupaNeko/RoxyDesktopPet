//! 仅为桌宠身旁的透明按钮窗移除 Windows 非客户区。保留 WebView 的点击和原有穿透机制。
use tauri::WebviewWindow;
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, WPARAM},
    UI::{
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::*,
    },
};

const FRAME: u32 = WS_CAPTION | WS_SYSMENU | WS_THICKFRAME | WS_MINIMIZEBOX | WS_MAXIMIZEBOX;
const EDGES: u32 = WS_EX_WINDOWEDGE | WS_EX_CLIENTEDGE | WS_EX_DLGMODALFRAME | WS_EX_STATICEDGE;
const SUBCLASS_ID: usize = 1;

fn borderless(index: i32, flags: u32) -> u32 {
    match index {
        GWL_STYLE => (flags & !FRAME) | WS_POPUP,
        GWL_EXSTYLE => (flags & !EDGES) | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
        _ => flags,
    }
}

// Tao 的无装饰窗口仍有 WS_CAPTION。显示、隐藏和切换鼠标穿透时都会重新提交两套样式。
// 在写入前去掉边框，避免点击时先画出系统标题栏再擦掉。不要在回调里再次设置窗口样式。
unsafe extern "system" fn panel_proc(
    hwnd: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    id: usize,
    _: usize,
) -> LRESULT {
    match msg {
        WM_STYLECHANGING if l != 0 => {
            // WM_STYLECHANGING 的 lParam 是本次调用期间可修改的 STYLESTRUCT。
            let style = &mut *(l as *mut STYLESTRUCT);
            style.styleNew = borderless(w as i32, style.styleNew);
        }
        WM_MOUSEACTIVATE => return MA_NOACTIVATE as LRESULT,
        WM_NCPAINT => return 0,
        // 继续传递激活状态，-1 告知系统不要重画非客户区。
        WM_NCACTIVATE => return DefSubclassProc(hwnd, msg, w, -1),
        WM_NCDESTROY => {
            RemoveWindowSubclass(hwnd, Some(panel_proc), id);
        }
        _ => {}
    }
    DefSubclassProc(hwnd, msg, w, l)
}

/// 在创建窗口的 UI 线程上、第一次展示之前调用。子类没有跨线程共享数据。
pub(super) fn install(panel: &WebviewWindow) -> Result<(), String> {
    if panel.label() != crate::pet_controls::PANEL {
        return Err("只能为桌宠按钮窗口设置无边框样式".into());
    }
    let hwnd = panel.hwnd().map_err(|e| e.to_string())?.0 as HWND;
    unsafe {
        if SetWindowSubclass(hwnd, Some(panel_proc), SUBCLASS_ID, 0) == 0 {
            return Err("无法初始化桌宠按钮的窗口样式".into());
        }
        for index in [GWL_STYLE, GWL_EXSTYLE] {
            let current = GetWindowLongW(hwnd, index) as u32;
            SetWindowLongW(hwnd, index, borderless(index, current) as i32);
        }
        if SetWindowPos(
            hwnd,
            std::ptr::null_mut(),
            0,
            0,
            0,
            0,
            SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_FRAMECHANGED,
        ) == 0
        {
            return Err(std::io::Error::last_os_error().to_string());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changing_hit_test_or_visibility_keeps_the_panel_borderless() {
        for visible in [0, WS_VISIBLE] {
            let flags = WS_CAPTION | WS_SYSMENU | WS_CLIPSIBLINGS | visible;
            assert_eq!(
                borderless(GWL_STYLE, flags),
                WS_POPUP | WS_CLIPSIBLINGS | visible
            );
        }
        for ignore in [0, WS_EX_LAYERED | WS_EX_TRANSPARENT] {
            let flags = WS_EX_NOACTIVATE | WS_EX_TOPMOST | WS_EX_ACCEPTFILES | ignore;
            let updated = borderless(GWL_EXSTYLE, flags | WS_EX_WINDOWEDGE);
            assert_eq!(updated, flags | WS_EX_TOOLWINDOW);
            assert_eq!(borderless(GWL_EXSTYLE, updated), updated);
        }
    }
}
