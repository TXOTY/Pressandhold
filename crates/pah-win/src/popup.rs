//! The candidate popup.
//!
//! Deliberately a plain GDI window rather than a UI framework: it has to
//! appear within a frame or two of the hold threshold, it must never take
//! focus away from whatever the user is typing into, and it is the one part
//! that has to survive on a machine with no runtime installed.

use windows_sys::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, CreateFontW, CreatePen, CreateSolidBrush, DeleteObject, DrawTextW, EndPaint,
    FillRect, GetDC, GetDeviceCaps, ReleaseDC, RoundRect, SelectObject, SetBkMode, SetTextColor,
    DT_CENTER, DT_SINGLELINE, DT_VCENTER, FW_NORMAL, FW_SEMIBOLD, LOGPIXELSY, PAINTSTRUCT,
    PS_SOLID, TRANSPARENT,
};
use windows_sys::Win32::Graphics::Gdi::{ClientToScreen, InvalidateRect};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetForegroundWindow, GetGUIThreadInfo,
    GetWindowLongPtrW, GetWindowThreadProcessId, LoadCursorW, RegisterClassW, SetWindowLongPtrW,
    SetWindowPos, ShowWindow, GUITHREADINFO, GWLP_USERDATA, HWND_TOPMOST, IDC_ARROW,
    SWP_NOACTIVATE, SW_HIDE, SW_SHOWNOACTIVATE, WM_PAINT, WNDCLASSW, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetClientRect, GetCursorPos, GetWindowRect};

const CLASS_NAME: &str = "PressAndHoldCandidatePopup";

// Sized in "design pixels" at 96 DPI and scaled per-monitor at paint time.
const CELL_W: i32 = 44;
const CELL_H: i32 = 52;
const PAD: i32 = 8;
const GAP_ABOVE_CARET: i32 = 10;

const BG: COLORREF = rgb(0x2B, 0x2B, 0x2E);
const BORDER: COLORREF = rgb(0x45, 0x45, 0x4A);
const FG: COLORREF = rgb(0xF2, 0xF2, 0xF4);
const FG_DIM: COLORREF = rgb(0x9A, 0x9A, 0xA2);
const SEL_BG: COLORREF = rgb(0x2F, 0x6F, 0xED);
const SEL_FG: COLORREF = rgb(0xFF, 0xFF, 0xFF);

const fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
    (r as u32) | ((g as u32) << 8) | ((b as u32) << 16)
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// State the window procedure needs. Owned by `Popup`, pointed to from
/// `GWLP_USERDATA`.
struct PaintState {
    candidates: Vec<String>,
    selected: usize,
    scale: f32,
}

pub struct Popup {
    hwnd: HWND,
    state: Box<PaintState>,
    visible: bool,
}

impl Popup {
    pub fn create() -> Result<Self, String> {
        unsafe {
            let hinstance = GetModuleHandleW(std::ptr::null());
            let class = wide(CLASS_NAME);
            let wc = WNDCLASSW {
                style: 0,
                lpfnWndProc: Some(wndproc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: hinstance,
                hIcon: std::ptr::null_mut(),
                hCursor: LoadCursorW(std::ptr::null_mut(), IDC_ARROW),
                hbrBackground: std::ptr::null_mut(),
                lpszMenuName: std::ptr::null(),
                lpszClassName: class.as_ptr(),
            };
            if RegisterClassW(&wc) == 0 {
                return Err("could not register the popup window class".into());
            }

            let hwnd = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                class.as_ptr(),
                wide("").as_ptr(),
                WS_POPUP,
                0,
                0,
                10,
                10,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                hinstance,
                std::ptr::null(),
            );
            if hwnd.is_null() {
                return Err("could not create the popup window".into());
            }

            let state = Box::new(PaintState {
                candidates: Vec::new(),
                selected: 0,
                scale: 1.0,
            });
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, &*state as *const PaintState as isize);
            Ok(Self {
                hwnd,
                state,
                visible: false,
            })
        }
    }

    /// Timers must be owned by a real window — see `app.rs`.
    pub fn hwnd(&self) -> HWND {
        self.hwnd
    }

    pub fn show(&mut self, candidates: Vec<String>, selected: usize) {
        if candidates.is_empty() {
            return;
        }
        let scale = dpi_scale();
        let width = ((candidates.len() as i32 * CELL_W) + PAD * 2) as f32 * scale;
        let height = (CELL_H + PAD * 2) as f32 * scale;

        self.state.candidates = candidates;
        self.state.selected = selected;
        self.state.scale = scale;

        let (cx, cy) = caret_anchor();
        let x = cx - (width as i32) / 2;
        let y = cy - height as i32 - (GAP_ABOVE_CARET as f32 * scale) as i32;

        unsafe {
            SetWindowPos(
                self.hwnd,
                HWND_TOPMOST,
                x,
                y,
                width as i32,
                height as i32,
                SWP_NOACTIVATE,
            );
            ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
            InvalidateRect(self.hwnd, std::ptr::null(), 1);
        }
        self.visible = true;
    }

    pub fn set_selected(&mut self, selected: usize) {
        self.state.selected = selected;
        unsafe {
            InvalidateRect(self.hwnd, std::ptr::null(), 1);
        }
    }

    pub fn hide(&mut self) {
        if !self.visible {
            return;
        }
        unsafe {
            ShowWindow(self.hwnd, SW_HIDE);
        }
        self.visible = false;
    }
}

impl Drop for Popup {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.hwnd);
        }
    }
}

/// Where the text cursor is, in screen coordinates.
///
/// `GetGUIThreadInfo` gives us the caret rectangle of the foreground thread,
/// which is right in Win32 and WinForms apps. Electron, Qt and most browsers
/// do not publish a caret there, so we fall back to the mouse pointer and then
/// to the centre of the foreground window — the same degradation every other
/// IME on Windows lives with.
fn caret_anchor() -> (i32, i32) {
    unsafe {
        let hwnd = GetForegroundWindow();
        let tid = GetWindowThreadProcessId(hwnd, std::ptr::null_mut());
        let mut info: GUITHREADINFO = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<GUITHREADINFO>() as u32;
        if GetGUIThreadInfo(tid, &mut info) != 0 && !info.hwndCaret.is_null() {
            let r: RECT = info.rcCaret;
            let mut pt = POINT {
                x: r.left,
                y: r.top,
            };
            if ClientToScreen(info.hwndCaret, &mut pt) != 0 {
                return (pt.x, pt.y);
            }
        }

        let mut pt = POINT { x: 0, y: 0 };
        if GetCursorPos(&mut pt) != 0 {
            return (pt.x, pt.y);
        }

        let mut r: RECT = std::mem::zeroed();
        if !hwnd.is_null() && GetWindowRect(hwnd, &mut r) != 0 {
            return ((r.left + r.right) / 2, (r.top + r.bottom) / 2);
        }
        (100, 100)
    }
}

fn dpi_scale() -> f32 {
    unsafe {
        let dc = GetDC(std::ptr::null_mut());
        if dc.is_null() {
            return 1.0;
        }
        let dpi = GetDeviceCaps(dc, LOGPIXELSY as i32);
        ReleaseDC(std::ptr::null_mut(), dc);
        if dpi <= 0 {
            1.0
        } else {
            dpi as f32 / 96.0
        }
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if msg == WM_PAINT {
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const PaintState;
        if !ptr.is_null() {
            paint(hwnd, &*ptr);
        }
        return 0;
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

unsafe fn paint(hwnd: HWND, state: &PaintState) {
    let mut ps: PAINTSTRUCT = std::mem::zeroed();
    let hdc = BeginPaint(hwnd, &mut ps);
    let s = state.scale;
    let px = |v: i32| (v as f32 * s) as i32;

    let mut client: RECT = std::mem::zeroed();
    GetClientRect(hwnd, &mut client);
    let w = client.right;
    let h = client.bottom;
    let full = RECT {
        left: 0,
        top: 0,
        right: w,
        bottom: h,
    };

    let bg = CreateSolidBrush(BG);
    FillRect(hdc, &full, bg);
    DeleteObject(bg);

    // Border
    let pen = CreatePen(PS_SOLID, px(1), BORDER);
    let old_pen = SelectObject(hdc, pen);
    let hollow = CreateSolidBrush(BG);
    let old_brush = SelectObject(hdc, hollow);
    RoundRect(hdc, 0, 0, w, h, px(10), px(10));
    SelectObject(hdc, old_pen);
    SelectObject(hdc, old_brush);
    DeleteObject(pen);
    DeleteObject(hollow);

    SetBkMode(hdc, TRANSPARENT as i32);

    let face = wide("Segoe UI");
    let glyph_font = CreateFontW(
        px(28),
        0,
        0,
        0,
        FW_NORMAL as i32,
        0,
        0,
        0,
        1,
        0,
        0,
        0,
        0,
        face.as_ptr(),
    );
    let index_font = CreateFontW(
        px(11),
        0,
        0,
        0,
        FW_SEMIBOLD as i32,
        0,
        0,
        0,
        1,
        0,
        0,
        0,
        0,
        face.as_ptr(),
    );

    for (i, cand) in state.candidates.iter().enumerate() {
        let left = px(PAD) + i as i32 * px(CELL_W);
        let cell = RECT {
            left,
            top: px(PAD),
            right: left + px(CELL_W),
            bottom: px(PAD) + px(CELL_H),
        };

        let selected = i == state.selected;
        if selected {
            let sel = CreateSolidBrush(SEL_BG);
            let r = RECT {
                left: cell.left + px(2),
                top: cell.top,
                right: cell.right - px(2),
                bottom: cell.bottom,
            };
            FillRect(hdc, &r, sel);
            DeleteObject(sel);
        }

        // The candidate itself.
        let old = SelectObject(hdc, glyph_font);
        SetTextColor(hdc, if selected { SEL_FG } else { FG });
        let mut glyph_rect = RECT {
            bottom: cell.bottom - px(14),
            ..cell
        };
        let mut text = wide(cand);
        DrawTextW(
            hdc,
            text.as_mut_ptr(),
            -1,
            &mut glyph_rect,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );

        // The 1..9 shortcut underneath.
        SelectObject(hdc, index_font);
        SetTextColor(hdc, if selected { SEL_FG } else { FG_DIM });
        let mut index_rect = RECT {
            top: cell.bottom - px(16),
            ..cell
        };
        let mut label = wide(&(i + 1).to_string());
        if i < 9 {
            DrawTextW(
                hdc,
                label.as_mut_ptr(),
                -1,
                &mut index_rect,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE,
            );
        }
        SelectObject(hdc, old);
    }

    DeleteObject(glyph_font);
    DeleteObject(index_font);
    EndPaint(hwnd, &ps);
}
