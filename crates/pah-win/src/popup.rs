//! The candidate popup.
//!
//! Deliberately a plain GDI window rather than a UI framework: it has to
//! appear within a frame or two of the hold threshold, it must never take
//! focus away from whatever the user is typing into, and it is the one part
//! that has to survive on a machine with no runtime installed.

use windows_sys::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::InvalidateRect;
use windows_sys::Win32::Graphics::Gdi::ValidateRect;
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, CreateFontW, CreatePen, CreateSolidBrush, DeleteObject, DrawTextW, EndPaint,
    FillRect, GetDC, GetDeviceCaps, ReleaseDC, RoundRect, SelectObject, SetBkMode, SetTextColor,
    DT_CENTER, DT_SINGLELINE, DT_VCENTER, FW_NORMAL, FW_SEMIBOLD, LOGPIXELSY, PAINTSTRUCT,
    PS_SOLID, TRANSPARENT,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::GetClientRect;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, LoadCursorW, RegisterClassW,
    SetWindowDisplayAffinity, SetWindowPos, ShowWindow, HWND_TOPMOST, IDC_ARROW, SWP_NOACTIVATE,
    SW_HIDE, SW_SHOWNOACTIVATE, WDA_EXCLUDEFROMCAPTURE, WM_PAINT, WNDCLASSW, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

use std::cell::RefCell;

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

/// State the window procedure needs.
///
/// This used to be a `Box` whose raw address was parked in `GWLP_USERDATA`.
/// Two problems with that: the pointer was derived from a shared borrow and
/// then written through a `&mut`, which is aliasing UB under Stacked Borrows;
/// and `GWLP_USERDATA` is readable cross-process by anything that can
/// `FindWindowW` our fixed class name, so it handed every process on the
/// desktop a valid heap address out of a process with 20 `unsafe` blocks in
/// it — a free ASLR defeat. A thread-local costs nothing and has neither
/// problem, because the window and its procedure live on the same thread.
#[derive(Default)]
struct PaintState {
    candidates: Vec<String>,
    selected: usize,
    scale: f32,
}

thread_local! {
    static PAINT: RefCell<PaintState> = RefCell::new(PaintState { scale: 1.0, ..Default::default() });
}

pub struct Popup {
    hwnd: HWND,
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

            // Keep the popup out of screen shares and recordings. It renders
            // a character the user is currently typing, which in a password
            // field is exactly the character you least want on a Teams call.
            // Windows 10 2004+; older builds just ignore it.
            SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE);

            Ok(Self {
                hwnd,
                visible: false,
            })
        }
    }

    /// Timers must be owned by a real window — see `app.rs`.
    pub fn hwnd(&self) -> HWND {
        self.hwnd
    }

    pub fn show(&mut self, candidates: Vec<String>, selected: usize, anchor: (i32, i32)) {
        if candidates.is_empty() {
            return;
        }
        let scale = dpi_scale();
        let width = ((candidates.len() as i32 * CELL_W) + PAD * 2) as f32 * scale;
        let height = (CELL_H + PAD * 2) as f32 * scale;

        // Scoped so the borrow is released before any Win32 call that could
        // dispatch a message back into `wndproc`.
        PAINT.with(|p| {
            let mut state = p.borrow_mut();
            state.candidates = candidates;
            state.selected = selected;
            state.scale = scale;
        });

        let (cx, cy) = anchor;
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
        PAINT.with(|p| p.borrow_mut().selected = selected);
        unsafe {
            InvalidateRect(self.hwnd, std::ptr::null(), 1);
        }
    }

    pub fn hide(&mut self) {
        // Drop the candidate list even if the window was already hidden. It
        // records the last accent-bearing character the user held, and with
        // `panic = "abort"` a crash produces a dump that Windows may offer to
        // send to Microsoft.
        PAINT.with(|p| p.borrow_mut().candidates.clear());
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
        // A borrow can only fail if a paint is somehow re-entered. Validating
        // the region is essential either way: returning 0 with the region
        // still dirty makes Windows regenerate WM_PAINT immediately and the
        // message loop spins at 100% CPU forever.
        let painted = PAINT.with(|p| match p.try_borrow() {
            Ok(state) => {
                paint(hwnd, &state);
                true
            }
            Err(_) => false,
        });
        if !painted {
            ValidateRect(hwnd, std::ptr::null());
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
