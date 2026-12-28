use crate::config::{format_hotkey, Config};
use crate::overlay::HotkeyBindings;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, CreateFontW, CreatePen,
    CreateSolidBrush, DeleteDC, DeleteObject, DrawTextW, EndPaint, FillRect, InvalidateRect,
    LineTo, MoveToEx, RoundRect, SelectObject, SetBkMode, SetTextColor, CLEARTYPE_QUALITY,
    CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DEFAULT_PITCH, DT_CENTER, DT_END_ELLIPSIS, DT_LEFT,
    DT_NOPREFIX, DT_RIGHT, DT_SINGLELINE, DT_VCENTER, FF_DONTCARE, FW_BOLD, FW_NORMAL,
    FW_SEMIBOLD, HDC, OUT_DEFAULT_PRECIS, PAINTSTRUCT, PS_SOLID, SRCCOPY, TRANSPARENT,
};
use windows::Win32::System::DataExchange::{CloseClipboard, GetClipboardData, OpenClipboard};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Memory::{GlobalLock, GlobalUnlock};
use windows::Win32::UI::Input::KeyboardAndMouse::GetKeyState;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, GetClientRect, LoadCursorW, LoadIconW, PostMessageW,
    PostQuitMessage, RegisterClassExW, SetCursor, ShowWindow, HICON, IDC_HAND, SW_SHOW, WM_APP,
    WM_CHAR, WM_CLOSE, WM_DESTROY, WM_ERASEBKGND, WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDOWN,
    WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_PAINT, WM_SETCURSOR, WM_SYSKEYDOWN, WM_SYSKEYUP, WNDCLASSEXW,
    WS_CAPTION, WS_MINIMIZEBOX, WS_OVERLAPPED, WS_SYSMENU,
};

pub const WM_APP_UPDATE_GUI: u32 = WM_APP + 10;

const WIN_W: i32 = 656;
const WIN_H: i32 = 582;
const LIST_VISIBLE: usize = 5;

// PoE 2 obsidian / aged bronze / gold / Vaal cyan palette
const C_BG: (u8, u8, u8) = (16, 17, 20);
const C_SURFACE: (u8, u8, u8) = (24, 26, 31);
const C_SUNKEN: (u8, u8, u8) = (18, 20, 24);
const C_BORDER: (u8, u8, u8) = (59, 52, 41);
const C_BORDER_SUBTLE: (u8, u8, u8) = (44, 42, 38);
const C_GOLD: (u8, u8, u8) = (226, 184, 94);
const C_GOLD_BRIGHT: (u8, u8, u8) = (250, 224, 148);
const C_GOLD_DIM: (u8, u8, u8) = (158, 128, 72);
const C_GOLD_FILL: (u8, u8, u8) = (54, 44, 22);
const C_CYAN: (u8, u8, u8) = (90, 200, 232);
const C_CYAN_BRIGHT: (u8, u8, u8) = (160, 234, 255);
const C_CYAN_FILL: (u8, u8, u8) = (18, 44, 56);
const C_JADE: (u8, u8, u8) = (108, 212, 154);
const C_JADE_BRIGHT: (u8, u8, u8) = (168, 236, 196);
const C_JADE_FILL: (u8, u8, u8) = (20, 48, 34);
const C_TEXT: (u8, u8, u8) = (234, 230, 221);
const C_TEXT_SOFT: (u8, u8, u8) = (196, 191, 180);
const C_TEXT_MUTED: (u8, u8, u8) = (155, 150, 140);
const C_TEXT_FAINT: (u8, u8, u8) = (118, 114, 106);
const C_GREEN: (u8, u8, u8) = (120, 214, 150);
const C_RED: (u8, u8, u8) = (235, 110, 110);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ActiveTab {
    Main,
    Rumours,
    TempleGuide,
    Hotkeys,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusKind {
    Ready,
    Busy,
    Error,
}

#[derive(Debug, Clone)]
pub struct GuiState {
    pub league: String,
    pub item_count: usize,
    pub rates_text: String,
    pub last_updated: String,
    pub status_text: String,
    pub status_kind: StatusKind,
    pub last_rows: Vec<String>,
    pub logs: VecDeque<String>,
}

impl GuiState {
    pub fn push_log(&mut self, msg: impl Into<String>) {
        if self.logs.len() >= 12 {
            self.logs.pop_front();
        }
        self.logs.push_back(msg.into());
    }
}

#[derive(Clone)]
pub struct GuiShared {
    pub state: Arc<Mutex<GuiState>>,
    pub force_scan_flag: Arc<AtomicBool>,
    pub force_refresh_flag: Arc<AtomicBool>,
    pub check_update_flag: Arc<AtomicBool>,
    pub hotkeys: Arc<Mutex<HotkeyBindings>>,
    pub config: Arc<Mutex<Config>>,
}

static GUI_SHARED: Mutex<Option<GuiShared>> = Mutex::new(None);
static GUI_HWND: Mutex<Option<isize>> = Mutex::new(None);
static HOVER_BTN: Mutex<Option<usize>> = Mutex::new(None);
static ACTIVE_TAB: Mutex<ActiveTab> = Mutex::new(ActiveTab::Main);
static LIST_SCROLL: Mutex<usize> = Mutex::new(0);
static MAIN_SCROLL: Mutex<usize> = Mutex::new(0);
static CAPTURING_SLOT: Mutex<Option<usize>> = Mutex::new(None);

const MAIN_VISIBLE_SCROLL: usize = 9;

pub fn reset_main_scroll() {
    *MAIN_SCROLL.lock().unwrap() = 0;
}
static PENDING_MOD_VK: Mutex<Option<u32>> = Mutex::new(None);
static EDITING_FIELD: Mutex<Option<usize>> = Mutex::new(None); // 0 = account_name, 1 = stash_tab_name

// Header mechanic switch: Runas | Templo | Alijo (aligned flush to x=620)
const MODE_RUNAS_RECT: (i32, i32, i32, i32) = (374, 20, 452, 46);
const MODE_TEMPLO_RECT: (i32, i32, i32, i32) = (456, 20, 534, 46);
const MODE_ALIJO_RECT: (i32, i32, i32, i32) = (538, 20, 616, 46);

// Action bar: 1 primary CTA + 2 quiet utility buttons (aligned flush to x=20..620)
const ACTION_RECTS: [(i32, i32, i32, i32); 3] = [
    (20, 134, 248, 174),  // 0: Primary Escanear
    (260, 134, 434, 174), // 1: Precios
    (446, 134, 620, 174), // 2: Actualizar
];

// Underline navigation tabs
const TAB_RECTS: [(i32, i32, i32, i32); 4] = [
    (20, 190, 108, 222),  // 3: Resumen
    (116, 190, 204, 222), // 4: Rumores
    (212, 190, 290, 222), // 5: Templo
    (298, 190, 382, 222), // 6: Ajustes
];

// Ajustes tab buttons & text fields
const HOTKEY_CHANGE_RECTS: [(i32, i32, i32, i32); 3] = [
    (406, 268, 594, 298),
    (406, 306, 594, 336),
    (406, 344, 594, 374),
];
const FIELD_ACCOUNT_RECT: (i32, i32, i32, i32) = (186, 398, 460, 428);
const FIELD_TAB_RECT: (i32, i32, i32, i32) = (186, 436, 460, 466);
const HOTKEY_RESET_RECT: (i32, i32, i32, i32) = (470, 436, 594, 466);

fn rgb(c: (u8, u8, u8)) -> COLORREF {
    COLORREF((c.0 as u32) | ((c.1 as u32) << 8) | ((c.2 as u32) << 16))
}

unsafe fn draw_round_box(
    hdc: HDC,
    l: i32,
    t: i32,
    r: i32,
    b: i32,
    radius: i32,
    fill: (u8, u8, u8),
    border: (u8, u8, u8),
) {
    let br = CreateSolidBrush(rgb(fill));
    let pen = CreatePen(PS_SOLID, 1, rgb(border));
    let ob = SelectObject(hdc, br);
    let op = SelectObject(hdc, pen);
    let _ = RoundRect(hdc, l, t, r, b, radius, radius);
    SelectObject(hdc, ob);
    SelectObject(hdc, op);
    let _ = DeleteObject(br);
    let _ = DeleteObject(pen);
}

unsafe fn draw_hline(hdc: HDC, x0: i32, x1: i32, y: i32, color: (u8, u8, u8), width: i32) {
    let pen = CreatePen(PS_SOLID, width, rgb(color));
    let op = SelectObject(hdc, pen);
    let _ = MoveToEx(hdc, x0, y, None);
    let _ = LineTo(hdc, x1, y);
    SelectObject(hdc, op);
    let _ = DeleteObject(pen);
}

pub fn notify_gui_update() {
    if let Ok(guard) = GUI_HWND.lock() {
        if let Some(raw) = *guard {
            let hwnd = HWND(raw as *mut _);
            unsafe {
                let _ = PostMessageW(hwnd, WM_APP_UPDATE_GUI, WPARAM(0), LPARAM(0));
            }
        }
    }
}

pub fn set_status_and_log(
    state: &Arc<Mutex<GuiState>>,
    kind: StatusKind,
    status: impl Into<String>,
    log_msg: Option<String>,
) {
    if let Ok(mut st) = state.lock() {
        st.status_kind = kind;
        st.status_text = status.into();
        if let Some(m) = log_msg {
            st.push_log(m);
        }
    }
    notify_gui_update();
}

pub fn create_gui_window(shared: GuiShared) -> Result<(), String> {
    {
        let mut guard = GUI_SHARED.lock().unwrap();
        *guard = Some(shared);
    }

    unsafe {
        let hinstance = GetModuleHandleW(None).map_err(|e| format!("GetModuleHandleW: {e}"))?;
        let class_name = w!("RunePolleDashboardClass");

        let icon: HICON = LoadIconW(hinstance, PCWSTR(1 as *const u16)).unwrap_or_default();

        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(gui_wnd_proc),
            hInstance: hinstance.into(),
            hIcon: icon,
            hIconSm: icon,
            lpszClassName: class_name,
            ..Default::default()
        };
        RegisterClassExW(&wc);

        let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
        let title = format!("RunePOE2 v{}", crate::updater::CURRENT_VERSION);
        let title_wide: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();

        let hwnd = CreateWindowExW(
            Default::default(),
            class_name,
            PCWSTR(title_wide.as_ptr()),
            style,
            140,
            120,
            WIN_W,
            WIN_H,
            None,
            None,
            hinstance,
            None,
        )
        .map_err(|e| format!("CreateWindowExW (GUI) failed: {e}"))?;

        let dark: i32 = 1;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &dark as *const i32 as *const _,
            std::mem::size_of::<i32>() as u32,
        );

        *GUI_HWND.lock().unwrap() = Some(hwnd.0 as isize);
        let _ = ShowWindow(hwnd, SW_SHOW);
    }

    Ok(())
}

fn in_rect(x: i32, y: i32, r: (i32, i32, i32, i32)) -> bool {
    x >= r.0 && x <= r.2 && y >= r.1 && y <= r.3
}

fn hit_button(x: i32, y: i32) -> Option<usize> {
    if in_rect(x, y, MODE_RUNAS_RECT) {
        return Some(30);
    }
    if in_rect(x, y, MODE_TEMPLO_RECT) {
        return Some(31);
    }
    if in_rect(x, y, MODE_ALIJO_RECT) {
        return Some(32);
    }
    for (idx, &r) in ACTION_RECTS.iter().enumerate() {
        if in_rect(x, y, r) {
            return Some(idx);
        }
    }
    for (idx, &r) in TAB_RECTS.iter().enumerate() {
        if in_rect(x, y, r) {
            return Some(3 + idx);
        }
    }
    if *ACTIVE_TAB.lock().unwrap() == ActiveTab::Hotkeys {
        for (idx, &r) in HOTKEY_CHANGE_RECTS.iter().enumerate() {
            if in_rect(x, y, r) {
                return Some(10 + idx);
            }
        }
        if in_rect(x, y, FIELD_ACCOUNT_RECT) {
            return Some(40);
        }
        if in_rect(x, y, FIELD_TAB_RECT) {
            return Some(41);
        }
        if in_rect(x, y, HOTKEY_RESET_RECT) {
            return Some(20);
        }
    }
    None
}

unsafe fn read_clipboard_text() -> Option<String> {
    const CF_UNICODETEXT: u32 = 13;
    if OpenClipboard(None).is_err() {
        return None;
    }
    let result = (|| {
        let handle = GetClipboardData(CF_UNICODETEXT).ok()?;
        let hmem = windows::Win32::Foundation::HGLOBAL(handle.0);
        let ptr = GlobalLock(hmem) as *const u16;
        if ptr.is_null() {
            return None;
        }
        let mut len = 0usize;
        while *ptr.add(len) != 0 && len < 128 {
            len += 1;
        }
        let slice = std::slice::from_raw_parts(ptr, len);
        let text = String::from_utf16_lossy(slice);
        let _ = GlobalUnlock(hmem);
        Some(text)
    })();
    let _ = CloseClipboard();
    result
}

fn mutate_active_field<F: FnOnce(&mut String)>(f: F) {
    let Some(field) = *EDITING_FIELD.lock().unwrap() else {
        return;
    };
    if let Ok(guard) = GUI_SHARED.lock() {
        if let Some(shared) = guard.as_ref() {
            let mut cfg = shared.config.lock().unwrap();
            let target = if field == 0 {
                &mut cfg.account_name
            } else {
                &mut cfg.stash_tab_name
            };
            f(target);
            let _ = cfg.save();
        }
    }
    notify_gui_update();
}

fn cancel_capture_if_active() {
    *PENDING_MOD_VK.lock().unwrap() = None;
    let was_editing = {
        let mut ed = EDITING_FIELD.lock().unwrap();
        let w = ed.is_some();
        *ed = None;
        w
    };
    let mut cap = CAPTURING_SLOT.lock().unwrap();
    let was_cap = cap.is_some();
    if was_cap {
        *cap = None;
    }
    if was_cap || was_editing {
        crate::overlay::notify_reload_hotkeys();
    }
}

pub fn capturing_slot() -> Option<usize> {
    *CAPTURING_SLOT.lock().unwrap()
}

pub fn is_editing_text() -> bool {
    EDITING_FIELD.lock().unwrap().is_some()
}

pub fn complete_external_capture(name: String) {
    let slot_opt = {
        let mut cap = CAPTURING_SLOT.lock().unwrap();
        let s = *cap;
        *cap = None;
        s
    };
    *PENDING_MOD_VK.lock().unwrap() = None;
    if let Some(slot) = slot_opt {
        apply_new_hotkey(slot, name);
        notify_gui_update();
    }
}

fn normalize_modifier_vk(vk: u32) -> Option<u32> {
    match vk {
        0xA2 | 0xA3 | 0x11 => Some(0x11), // Ctrl
        0xA4 | 0xA5 | 0x12 => Some(0x12), // Alt
        0xA0 | 0xA1 | 0x10 => Some(0x10), // Shift
        _ => None,
    }
}

fn apply_new_hotkey(slot: usize, key_name: String) {
    let shared_opt = GUI_SHARED.lock().unwrap().clone();
    let Some(shared) = shared_opt else {
        return;
    };

    let duplicate = {
        let hk = shared.hotkeys.lock().unwrap();
        let others = match slot {
            0 => [&hk.refresh, &hk.update],
            1 => [&hk.scan, &hk.update],
            _ => [&hk.scan, &hk.refresh],
        };
        others
            .iter()
            .any(|k| k.eq_ignore_ascii_case(&key_name))
    };

    if duplicate {
        set_status_and_log(
            &shared.state,
            StatusKind::Error,
            format!("La tecla {key_name} ya está en uso. Elige otra diferente."),
            Some(format!("Tecla {key_name} duplicada; elige otra")),
        );
        crate::overlay::notify_reload_hotkeys();
        return;
    }

    {
        let mut hk = shared.hotkeys.lock().unwrap();
        match slot {
            0 => hk.scan = key_name.clone(),
            1 => hk.refresh = key_name.clone(),
            _ => hk.update = key_name.clone(),
        }
    }
    {
        let mut cfg = shared.config.lock().unwrap();
        match slot {
            0 => cfg.hotkey_scan = key_name.clone(),
            1 => cfg.hotkey_refresh = key_name.clone(),
            _ => cfg.hotkey_update = key_name.clone(),
        }
        let _ = cfg.save();
    }
    crate::overlay::notify_reload_hotkeys();

    let action = match slot {
        0 => "Escanear",
        1 => "Precios",
        _ => "Actualizar",
    };
    set_status_and_log(
        &shared.state,
        StatusKind::Ready,
        format!("{action} asignado a {key_name}"),
        Some(format!("Tecla {action} asignada a {key_name}")),
    );
}

unsafe extern "system" fn gui_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_APP_UPDATE_GUI => {
            let _ = InvalidateRect(hwnd, None, false);
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_SETCURSOR => {
            if let Ok(hover) = HOVER_BTN.lock() {
                if hover.is_some() {
                    if let Ok(hand) = LoadCursorW(None, IDC_HAND) {
                        SetCursor(hand);
                        return LRESULT(1);
                    }
                }
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_MOUSEMOVE => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let new_hover = hit_button(x, y);
            let changed = {
                let mut h = HOVER_BTN.lock().unwrap();
                let c = *h != new_hover;
                *h = new_hover;
                c
            };
            if changed {
                let _ = InvalidateRect(hwnd, None, false);
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            if let Some(idx) = hit_button(x, y) {
                if let Ok(guard) = GUI_SHARED.lock() {
                    if let Some(shared) = guard.as_ref() {
                        match idx {
                            0 => {
                                cancel_capture_if_active();
                                shared.force_scan_flag.store(true, Ordering::Relaxed);
                            }
                            1 => {
                                cancel_capture_if_active();
                                shared.force_refresh_flag.store(true, Ordering::Relaxed);
                            }
                            2 => {
                                cancel_capture_if_active();
                                shared.check_update_flag.store(true, Ordering::Relaxed);
                            }
                            3 => {
                                cancel_capture_if_active();
                                *ACTIVE_TAB.lock().unwrap() = ActiveTab::Main;
                                let _ = InvalidateRect(hwnd, None, false);
                            }
                            4 => {
                                cancel_capture_if_active();
                                *LIST_SCROLL.lock().unwrap() = 0;
                                *ACTIVE_TAB.lock().unwrap() = ActiveTab::Rumours;
                                let _ = InvalidateRect(hwnd, None, false);
                            }
                            5 => {
                                cancel_capture_if_active();
                                *LIST_SCROLL.lock().unwrap() = 0;
                                *ACTIVE_TAB.lock().unwrap() = ActiveTab::TempleGuide;
                                let _ = InvalidateRect(hwnd, None, false);
                            }
                            6 => {
                                cancel_capture_if_active();
                                *ACTIVE_TAB.lock().unwrap() = ActiveTab::Hotkeys;
                                let _ = InvalidateRect(hwnd, None, false);
                            }
                            10..=12 => {
                                *EDITING_FIELD.lock().unwrap() = None;
                                let slot = idx - 10;
                                *CAPTURING_SLOT.lock().unwrap() = Some(slot);
                                crate::overlay::notify_suspend_hotkeys();
                                let _ = InvalidateRect(hwnd, None, false);
                            }
                            40 | 41 => {
                                cancel_capture_if_active();
                                *EDITING_FIELD.lock().unwrap() = Some(idx - 40);
                                crate::overlay::notify_suspend_hotkeys();
                                let _ = InvalidateRect(hwnd, None, false);
                            }
                            20 => {
                                cancel_capture_if_active();
                                {
                                    let mut hk = shared.hotkeys.lock().unwrap();
                                    hk.scan = "F7".to_string();
                                    hk.refresh = "F9".to_string();
                                    hk.update = "F10".to_string();
                                }
                                {
                                    let mut cfg = shared.config.lock().unwrap();
                                    cfg.hotkey_scan = "F7".to_string();
                                    cfg.hotkey_refresh = "F9".to_string();
                                    cfg.hotkey_update = "F10".to_string();
                                    let _ = cfg.save();
                                }
                                crate::overlay::notify_reload_hotkeys();
                                set_status_and_log(
                                    &shared.state,
                                    StatusKind::Ready,
                                    "Teclas restauradas a F7, F9 y F10",
                                    Some("Teclas restauradas por defecto".to_string()),
                                );
                            }
                            30 | 31 | 32 => {
                                cancel_capture_if_active();
                                let new_mode = match idx {
                                    31 => "temple",
                                    32 => "stash",
                                    _ => "expedition",
                                };
                                {
                                    let mut cfg = shared.config.lock().unwrap();
                                    cfg.scan_mode = new_mode.to_string();
                                    let _ = cfg.save();
                                }
                                crate::overlay::clear_overlay();
                                let (label, msg) = match idx {
                                    31 => ("Modo Templo Vaal activo", "Cambiado a modo Templo Vaal"),
                                    32 => ("Modo Alijo público activo", "Cambiado a modo Alijo (Trade 2)"),
                                    _ => ("Modo Runas activo", "Cambiado a modo Runas"),
                                };
                                set_status_and_log(
                                    &shared.state,
                                    StatusKind::Ready,
                                    label,
                                    Some(msg.to_string()),
                                );
                            }
                            _ => {}
                        }
                    }
                }
            } else {
                cancel_capture_if_active();
                let _ = InvalidateRect(hwnd, None, false);
            }
            LRESULT(0)
        }
        WM_CHAR => {
            if EDITING_FIELD.lock().unwrap().is_some() {
                let code = wparam.0 as u32;
                if code == 8 {
                    mutate_active_field(|s| {
                        s.pop();
                    });
                    return LRESULT(0);
                } else if code == 13 || code == 27 {
                    *EDITING_FIELD.lock().unwrap() = None;
                    crate::overlay::notify_reload_hotkeys();
                    let _ = InvalidateRect(hwnd, None, false);
                    return LRESULT(0);
                } else if code == 22 {
                    // Ctrl+V paste
                    if let Some(clip) = read_clipboard_text() {
                        let clean: String = clip
                            .chars()
                            .filter(|c| !c.is_control())
                            .take(64)
                            .collect();
                        mutate_active_field(|s| {
                            *s = clean.trim().to_string();
                        });
                    }
                    return LRESULT(0);
                } else if let Some(ch) = char::from_u32(code) {
                    if !ch.is_control() {
                        mutate_active_field(|s| {
                            if s.chars().count() < 64 {
                                s.push(ch);
                            }
                        });
                        return LRESULT(0);
                    }
                }
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            if EDITING_FIELD.lock().unwrap().is_some() {
                return DefWindowProcW(hwnd, msg, wparam, lparam);
            }
            let slot_opt = *CAPTURING_SLOT.lock().unwrap();
            if let Some(slot) = slot_opt {
                let vk = wparam.0 as u32;
                if let Some(mod_vk) = normalize_modifier_vk(vk) {
                    *PENDING_MOD_VK.lock().unwrap() = Some(mod_vk);
                    return LRESULT(0);
                }
                if matches!(vk, 0x5B..=0x5C) {
                    return LRESULT(0);
                }
                *PENDING_MOD_VK.lock().unwrap() = None;
                if vk == 0x1B {
                    *CAPTURING_SLOT.lock().unwrap() = None;
                    crate::overlay::notify_reload_hotkeys();
                    let _ = InvalidateRect(hwnd, None, false);
                    return LRESULT(0);
                }
                let ctrl = (GetKeyState(0x11) as u16) & 0x8000 != 0;
                let alt = (GetKeyState(0x12) as u16) & 0x8000 != 0;
                let shift = (GetKeyState(0x10) as u16) & 0x8000 != 0;

                if let Some(name) = format_hotkey(ctrl, alt, shift, vk) {
                    *CAPTURING_SLOT.lock().unwrap() = None;
                    if name.eq_ignore_ascii_case("Ctrl+Shift+Q") {
                        if let Ok(guard) = GUI_SHARED.lock() {
                            if let Some(shared) = guard.as_ref() {
                                set_status_and_log(
                                    &shared.state,
                                    StatusKind::Error,
                                    "Ctrl+Shift+Q está reservado para salir. Elige otra tecla.",
                                    None,
                                );
                            }
                        }
                        crate::overlay::notify_reload_hotkeys();
                    } else {
                        apply_new_hotkey(slot, name);
                    }
                    let _ = InvalidateRect(hwnd, None, false);
                    return LRESULT(0);
                }
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_KEYUP | WM_SYSKEYUP => {
            let slot_opt = *CAPTURING_SLOT.lock().unwrap();
            if let Some(slot) = slot_opt {
                if let Some(mod_vk) = normalize_modifier_vk(wparam.0 as u32) {
                    let pending = *PENDING_MOD_VK.lock().unwrap();
                    if pending == Some(mod_vk) {
                        *PENDING_MOD_VK.lock().unwrap() = None;
                        *CAPTURING_SLOT.lock().unwrap() = None;
                        let name = match mod_vk {
                            0x11 => "Ctrl",
                            0x12 => "Alt",
                            _ => "Shift",
                        };
                        apply_new_hotkey(slot, name.to_string());
                        let _ = InvalidateRect(hwnd, None, false);
                        return LRESULT(0);
                    }
                }
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_MOUSEWHEEL => {
            let tab = *ACTIVE_TAB.lock().unwrap();
            let delta = ((wparam.0 >> 16) as u16) as i16;
            if tab == ActiveTab::Rumours || tab == ActiveTab::TempleGuide {
                let total = if tab == ActiveTab::Rumours {
                    crate::rumours::EXPEDITION_RUMOURS.len()
                } else {
                    crate::temple_guide::TEMPLE_GUIDE.len()
                };
                let max_scroll = total.saturating_sub(LIST_VISIBLE);
                let mut sc = LIST_SCROLL.lock().unwrap();
                if delta < 0 {
                    *sc = (*sc + 2).min(max_scroll);
                } else if delta > 0 {
                    *sc = sc.saturating_sub(2);
                }
                let _ = InvalidateRect(hwnd, None, false);
            } else if tab == ActiveTab::Main {
                let row_count = GUI_SHARED
                    .lock()
                    .ok()
                    .and_then(|g| g.as_ref().and_then(|s| s.state.lock().ok().map(|st| st.last_rows.len())))
                    .unwrap_or(0);
                let list_len = row_count.saturating_sub(
                    GUI_SHARED
                        .lock()
                        .ok()
                        .and_then(|g| {
                            g.as_ref().and_then(|s| {
                                s.state.lock().ok().map(|st| {
                                    usize::from(
                                        st.last_rows
                                            .first()
                                            .is_some_and(|l| l.starts_with("Total (")),
                                    )
                                })
                            })
                        })
                        .unwrap_or(0),
                );
                if list_len > MAIN_VISIBLE_SCROLL {
                    let max_scroll = list_len.saturating_sub(MAIN_VISIBLE_SCROLL);
                    let mut sc = MAIN_SCROLL.lock().unwrap();
                    if delta < 0 {
                        *sc = (*sc + 2).min(max_scroll);
                    } else if delta > 0 {
                        *sc = sc.saturating_sub(2);
                    }
                    let _ = InvalidateRect(hwnd, None, false);
                }
            }
            LRESULT(0)
        }
        WM_PAINT => {
            paint_gui(hwnd);
            LRESULT(0)
        }
        WM_CLOSE | WM_DESTROY => {
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe fn draw_text_centered(hdc: HDC, text: &str, l: i32, t: i32, r: i32, b: i32) {
    let mut rect = RECT { left: l, top: t, right: r, bottom: b };
    let mut wide: Vec<u16> = text.encode_utf16().collect();
    DrawTextW(
        hdc,
        &mut wide,
        &mut rect,
        DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS,
    );
}

unsafe fn draw_text_right(hdc: HDC, text: &str, l: i32, t: i32, r: i32, b: i32) {
    let mut rect = RECT { left: l, top: t, right: r, bottom: b };
    let mut wide: Vec<u16> = text.encode_utf16().collect();
    DrawTextW(
        hdc,
        &mut wide,
        &mut rect,
        DT_RIGHT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS,
    );
}

unsafe fn draw_text_line(hdc: HDC, text: &str, l: i32, t: i32, r: i32, b: i32) {
    let mut rect = RECT { left: l, top: t, right: r, bottom: b };
    let mut wide: Vec<u16> = text.encode_utf16().collect();
    DrawTextW(
        hdc,
        &mut wide,
        &mut rect,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS,
    );
}

unsafe fn draw_scrollbar(
    hdc: HDC,
    x: i32,
    top: i32,
    bottom: i32,
    total: usize,
    visible: usize,
    scroll: usize,
    accent: (u8, u8, u8),
) {
    if total <= visible {
        return;
    }
    let track_h = (bottom - top).max(1);
    draw_round_box(hdc, x, top, x + 6, bottom, 4, (28, 30, 36), (38, 40, 46));
    let thumb_h = ((track_h as f32) * (visible as f32 / total as f32))
        .round()
        .max(24.0) as i32;
    let max_scroll = (total - visible).max(1) as f32;
    let ratio = (scroll as f32 / max_scroll).clamp(0.0, 1.0);
    let thumb_y = top + ((track_h - thumb_h) as f32 * ratio).round() as i32;
    draw_round_box(hdc, x, thumb_y, x + 6, thumb_y + thumb_h, 4, accent, accent);
}

unsafe fn make_font(height: i32, weight: i32, face: PCWSTR) -> windows::Win32::Graphics::Gdi::HFONT {
    CreateFontW(
        height,
        0,
        0,
        0,
        weight,
        0,
        0,
        0,
        DEFAULT_CHARSET.0 as u32,
        OUT_DEFAULT_PRECIS.0 as u32,
        CLIP_DEFAULT_PRECIS.0 as u32,
        CLEARTYPE_QUALITY.0 as u32,
        (DEFAULT_PITCH.0 | FF_DONTCARE.0) as u32,
        face,
    )
}

unsafe fn paint_gui(hwnd: HWND) {
    let mut ps = PAINTSTRUCT::default();
    let hdc_screen = BeginPaint(hwnd, &mut ps);

    let mut client = RECT::default();
    let _ = GetClientRect(hwnd, &mut client);
    let cw = (client.right - client.left).max(1);
    let ch = (client.bottom - client.top).max(1);

    let hdc = CreateCompatibleDC(hdc_screen);
    let hbm = CreateCompatibleBitmap(hdc_screen, cw, ch);
    let old_bm = SelectObject(hdc, hbm);

    // Base obsidian background
    let bg = CreateSolidBrush(rgb(C_BG));
    FillRect(hdc, &client, bg);
    let _ = DeleteObject(bg);

    let state = {
        let guard = GUI_SHARED.lock().unwrap();
        guard
            .as_ref()
            .and_then(|s| s.state.lock().ok().map(|st| st.clone()))
    };
    let scan_mode = {
        let guard = GUI_SHARED.lock().unwrap();
        guard
            .as_ref()
            .and_then(|s| s.config.lock().ok().map(|c| c.scan_mode.clone()))
            .unwrap_or_else(|| "expedition".to_string())
    };
    let is_temple_mode = scan_mode == "temple";
    let is_stash_mode = scan_mode == "stash";
    let hover = *HOVER_BTN.lock().unwrap();
    let accent = if is_temple_mode {
        C_CYAN
    } else if is_stash_mode {
        C_JADE
    } else {
        C_GOLD
    };
    let accent_bright = if is_temple_mode {
        C_CYAN_BRIGHT
    } else if is_stash_mode {
        C_JADE_BRIGHT
    } else {
        C_GOLD_BRIGHT
    };
    let accent_fill = if is_temple_mode {
        C_CYAN_FILL
    } else if is_stash_mode {
        C_JADE_FILL
    } else {
        C_GOLD_FILL
    };

    let font_brand = make_font(26, FW_BOLD.0 as i32, w!("Georgia"));
    let font_bold = make_font(14, FW_SEMIBOLD.0 as i32, w!("Segoe UI"));
    let font_body = make_font(14, FW_NORMAL.0 as i32, w!("Segoe UI"));
    let font_small = make_font(13, FW_NORMAL.0 as i32, w!("Segoe UI"));

    SetBkMode(hdc, TRANSPARENT);
    let old_font = SelectObject(hdc, font_brand);

    // Subtle top accent hairline indicating active mechanic
    draw_hline(hdc, 0, cw, 0, accent, 2);

    // Header: carved serif wordmark + quiet version text
    SetTextColor(hdc, rgb(C_GOLD_BRIGHT));
    draw_text_line(hdc, "RunePOE2", 20, 14, 165, 46);

    SelectObject(hdc, font_small);
    SetTextColor(hdc, rgb(C_TEXT_MUTED));
    draw_text_line(
        hdc,
        &format!("v{}", crate::updater::CURRENT_VERSION),
        162,
        22,
        228,
        44,
    );

    // Mode segmented switch: [ Runas | Templo | Alijo ]
    draw_round_box(hdc, 370, 16, 620, 50, 9, C_SUNKEN, C_BORDER);
    SelectObject(hdc, font_bold);
    for (idx, rect, label, active, col_bg, col_border, col_txt) in [
        (
            30usize,
            MODE_RUNAS_RECT,
            "Runas",
            !is_temple_mode && !is_stash_mode,
            C_GOLD_FILL,
            C_GOLD,
            C_GOLD_BRIGHT,
        ),
        (
            31usize,
            MODE_TEMPLO_RECT,
            "Templo",
            is_temple_mode,
            C_CYAN_FILL,
            C_CYAN,
            C_CYAN_BRIGHT,
        ),
        (
            32usize,
            MODE_ALIJO_RECT,
            "Alijo",
            is_stash_mode,
            C_JADE_FILL,
            C_JADE,
            C_JADE_BRIGHT,
        ),
    ] {
        let is_hov = hover == Some(idx);
        if active || is_hov {
            draw_round_box(
                hdc,
                rect.0,
                rect.1,
                rect.2,
                rect.3,
                7,
                if active { col_bg } else { (32, 34, 40) },
                if active { col_border } else { (90, 86, 78) },
            );
        }
        SetTextColor(
            hdc,
            rgb(if active {
                col_txt
            } else if is_hov {
                C_TEXT
            } else {
                C_TEXT_MUTED
            }),
        );
        draw_text_centered(hdc, label, rect.0, rect.1, rect.2, rect.3);
    }

    if let Some(st) = state {
        // Subtitle strip: league left, rates right (no middle-dot soup)
        SelectObject(hdc, font_small);
        SetTextColor(hdc, rgb(C_TEXT_MUTED));
        draw_text_line(hdc, &st.league, 20, 48, 280, 68);
        draw_text_right(hdc, &st.rates_text, 280, 48, cw - 20, 68);

        // Compact 1-row status strip with left state bar
        let status_col = match st.status_kind {
            StatusKind::Ready => C_GREEN,
            StatusKind::Busy => accent_bright,
            StatusKind::Error => C_RED,
        };
        draw_round_box(hdc, 20, 76, cw - 20, 120, 8, C_SURFACE, C_BORDER_SUBTLE);
        draw_round_box(hdc, 20, 76, 25, 120, 4, status_col, status_col);

        SelectObject(hdc, font_body);
        SetTextColor(hdc, rgb(status_col));
        draw_text_line(hdc, &st.status_text, 36, 78, cw - 235, 118);

        SelectObject(hdc, font_small);
        SetTextColor(hdc, rgb(C_TEXT_MUTED));
        let meta = if st.last_updated.is_empty() {
            format!("{} ítems", st.item_count)
        } else {
            format!("{} ítems  |  {}", st.item_count, st.last_updated)
        };
        draw_text_right(hdc, &meta, cw - 230, 78, cw - 32, 118);

        // Action bar: 1 bold primary CTA + 2 quiet utilities
        let active_tab = *ACTIVE_TAB.lock().unwrap();
        let capturing_slot = *CAPTURING_SLOT.lock().unwrap();
        let hk = {
            let guard = GUI_SHARED.lock().unwrap();
            guard
                .as_ref()
                .and_then(|s| s.hotkeys.lock().ok().map(|b| b.clone()))
                .unwrap_or(HotkeyBindings {
                    scan: "F7".to_string(),
                    refresh: "F9".to_string(),
                    update: "F10".to_string(),
                })
        };

        let scan_label = if is_temple_mode {
            format!("Escanear templo ({})", hk.scan)
        } else if is_stash_mode {
            format!("Valorar alijo ({})", hk.scan)
        } else {
            format!("Escanear runas ({})", hk.scan)
        };
        let action_labels = [
            scan_label,
            format!("Precios ({})", hk.refresh),
            format!("Actualizar ({})", hk.update),
        ];

        SelectObject(hdc, font_bold);
        for (idx, &(l, t, r, b)) in ACTION_RECTS.iter().enumerate() {
            let is_hov = hover == Some(idx);
            let (fill, border, txt) = if idx == 0 {
                if is_hov {
                    (accent_fill, accent_bright, accent_bright)
                } else {
                    (accent_fill, accent, accent_bright)
                }
            } else if is_hov {
                ((36, 38, 44), C_GOLD_DIM, C_TEXT)
            } else {
                (C_SURFACE, C_BORDER_SUBTLE, C_TEXT_SOFT)
            };
            draw_round_box(hdc, l, t, r, b, 8, fill, border);
            SetTextColor(hdc, rgb(txt));
            draw_text_centered(hdc, &action_labels[idx], l + 6, t, r - 6, b);
        }

        // Underline navigation tab bar
        draw_hline(hdc, 20, cw - 20, 222, C_BORDER_SUBTLE, 1);
        let tab_items = [
            (3usize, ActiveTab::Main, "Resumen"),
            (4usize, ActiveTab::Rumours, "Rumores"),
            (5usize, ActiveTab::TempleGuide, "Templo"),
            (6usize, ActiveTab::Hotkeys, "Ajustes"),
        ];
        for (idx, tab, label) in tab_items {
            let (l, t, r, b) = TAB_RECTS[idx - 3];
            let is_act = active_tab == tab;
            let is_hov = hover == Some(idx);
            SelectObject(hdc, if is_act { font_bold } else { font_body });
            SetTextColor(
                hdc,
                rgb(if is_act {
                    accent_bright
                } else if is_hov {
                    C_TEXT
                } else {
                    C_TEXT_MUTED
                }),
            );
            draw_text_centered(hdc, label, l, t, r, b - 2);
            if is_act {
                draw_hline(hdc, l + 8, r - 8, 221, accent, 2);
            }
        }

        // Content well
        let panel_top = 232;
        let panel_bottom = ch - 38;
        draw_round_box(hdc, 20, panel_top, cw - 20, panel_bottom, 9, C_SUNKEN, C_BORDER_SUBTLE);

        let mut y = panel_top + 12;
        if active_tab == ActiveTab::Hotkeys {
            let (account_val, tab_val) = {
                let guard = GUI_SHARED.lock().unwrap();
                guard
                    .as_ref()
                    .and_then(|s| {
                        s.config
                            .lock()
                            .ok()
                            .map(|c| (c.account_name.clone(), c.stash_tab_name.clone()))
                    })
                    .unwrap_or_default()
            };
            let editing_field = *EDITING_FIELD.lock().unwrap();

            SelectObject(hdc, font_bold);
            SetTextColor(hdc, rgb(C_GOLD_BRIGHT));
            draw_text_line(
                hdc,
                "Atajos (teclado o mando; Ctrl/Alt/Shift valen solos)",
                34,
                y,
                cw - 34,
                y + 20,
            );

            let rows = [
                ("Escanear / valorar", &hk.scan),
                ("Actualizar precios (poe.ninja)", &hk.refresh),
                ("Buscar actualización (GitHub)", &hk.update),
            ];

            for (slot, (title, key_str)) in rows.iter().enumerate() {
                let (bl, bt, br, bb) = HOTKEY_CHANGE_RECTS[slot];
                SelectObject(hdc, font_body);
                SetTextColor(hdc, rgb(C_TEXT));
                draw_text_line(hdc, title, 34, bt, 266, bb);

                draw_round_box(hdc, 274, bt + 1, 392, bb - 1, 6, C_SURFACE, C_BORDER);
                SelectObject(hdc, font_bold);
                SetTextColor(hdc, rgb(C_GOLD_BRIGHT));
                draw_text_centered(hdc, key_str, 278, bt + 1, 388, bb - 1);

                let is_cap = capturing_slot == Some(slot);
                let is_hov = hover == Some(10 + slot);
                draw_round_box(
                    hdc,
                    bl,
                    bt,
                    br,
                    bb,
                    7,
                    if is_cap {
                        C_GOLD_FILL
                    } else if is_hov {
                        (38, 40, 46)
                    } else {
                        C_SURFACE
                    },
                    if is_cap || is_hov { C_GOLD } else { C_BORDER_SUBTLE },
                );
                SetTextColor(hdc, rgb(if is_cap { C_GOLD_BRIGHT } else { C_TEXT_SOFT }));
                let cap_label = if is_cap {
                    "Pulsa tecla… (Esc)"
                } else {
                    "Cambiar tecla"
                };
                draw_text_centered(hdc, cap_label, bl + 4, bt, br - 4, bb);
            }

            draw_hline(hdc, 34, cw - 34, 386, C_BORDER_SUBTLE, 1);

            for (f_idx, label, rect, val, placeholder) in [
                (0usize, "Cuenta PoE 2", FIELD_ACCOUNT_RECT, &account_val, "Ej: TuCuenta#1234"),
                (1usize, "Pestaña pública", FIELD_TAB_RECT, &tab_val, "Vacío = todas públicas"),
            ] {
                SelectObject(hdc, font_body);
                SetTextColor(hdc, rgb(C_TEXT));
                draw_text_line(hdc, label, 34, rect.1, rect.0 - 8, rect.3);

                let is_ed = editing_field == Some(f_idx);
                let is_hov = hover == Some(40 + f_idx);
                draw_round_box(
                    hdc,
                    rect.0,
                    rect.1,
                    rect.2,
                    rect.3,
                    6,
                    if is_ed { C_JADE_FILL } else { C_SURFACE },
                    if is_ed {
                        C_JADE
                    } else if is_hov {
                        C_GOLD_DIM
                    } else {
                        C_BORDER
                    },
                );
                let display = if val.is_empty() && !is_ed {
                    placeholder.to_string()
                } else if is_ed {
                    format!("{val}|")
                } else {
                    val.clone()
                };
                SetTextColor(
                    hdc,
                    rgb(if val.is_empty() && !is_ed {
                        C_TEXT_FAINT
                    } else if is_ed {
                        C_JADE_BRIGHT
                    } else {
                        C_TEXT
                    }),
                );
                draw_text_line(hdc, &display, rect.0 + 10, rect.1, rect.2 - 10, rect.3);
            }

            let (rl, rt, rr, rb) = HOTKEY_RESET_RECT;
            let r_hov = hover == Some(20);
            draw_round_box(
                hdc,
                rl,
                rt,
                rr,
                rb,
                7,
                if r_hov { C_GOLD_FILL } else { C_SURFACE },
                if r_hov { C_GOLD } else { C_BORDER_SUBTLE },
            );
            SelectObject(hdc, font_small);
            SetTextColor(hdc, rgb(if r_hov { C_GOLD_BRIGHT } else { C_TEXT_SOFT }));
            draw_text_centered(hdc, "Reset teclas", rl + 4, rt, rr - 4, rb);

            SelectObject(hdc, font_small);
            SetTextColor(hdc, rgb(C_TEXT_MUTED));
            draw_text_line(
                hdc,
                "Clic para editar (admite Ctrl+V y Enter). Se guarda en config.json.",
                34,
                474,
                cw - 34,
                496,
            );
        } else if active_tab == ActiveTab::TempleGuide {
            let list = crate::temple_guide::TEMPLE_GUIDE;
            let total = list.len();
            let scroll = (*LIST_SCROLL.lock().unwrap()).min(total.saturating_sub(LIST_VISIBLE));
            let end = (scroll + LIST_VISIBLE).min(total);

            SelectObject(hdc, font_bold);
            SetTextColor(hdc, rgb(C_CYAN_BRIGHT));
            draw_text_line(hdc, "Guía del Templo Vaal", 34, y, 360, y + 20);
            SelectObject(hdc, font_small);
            SetTextColor(hdc, rgb(C_TEXT_MUTED));
            draw_text_right(
                hdc,
                &format!("{}–{} de {} (usa la rueda)", scroll + 1, end, total),
                360,
                y,
                cw - 44,
                y + 20,
            );
            y += 26;

            for item in &list[scroll..end] {
                let (tag_bg, tag_txt) = match item.tag {
                    "ATZIRI" => (C_GOLD_FILL, C_GOLD_BRIGHT),
                    "REGLA" => (C_CYAN_FILL, C_CYAN_BRIGHT),
                    _ => ((22, 46, 34), C_GREEN),
                };
                draw_round_box(hdc, 34, y + 2, 92, y + 22, 5, tag_bg, tag_txt);
                SelectObject(hdc, font_small);
                SetTextColor(hdc, rgb(tag_txt));
                draw_text_centered(hdc, item.tag, 36, y + 1, 90, y + 22);

                SelectObject(hdc, font_bold);
                SetTextColor(hdc, rgb(C_TEXT));
                draw_text_line(hdc, item.title, 102, y, cw - 46, y + 20);

                SelectObject(hdc, font_small);
                SetTextColor(hdc, rgb(C_TEXT_MUTED));
                draw_text_line(hdc, item.detail, 102, y + 20, cw - 46, y + 38);

                y += 44;
            }
            draw_scrollbar(hdc, cw - 34, panel_top + 38, panel_bottom - 12, total, LIST_VISIBLE, scroll, C_CYAN);
        } else if active_tab == ActiveTab::Rumours {
            let list = crate::rumours::EXPEDITION_RUMOURS;
            let total = list.len();
            let scroll = (*LIST_SCROLL.lock().unwrap()).min(total.saturating_sub(LIST_VISIBLE));
            let end = (scroll + LIST_VISIBLE).min(total);

            SelectObject(hdc, font_bold);
            SetTextColor(hdc, rgb(C_GOLD_BRIGHT));
            draw_text_line(hdc, "Rumores Expedition 1.0 (mejor a peor)", 34, y, 380, y + 20);
            SelectObject(hdc, font_small);
            SetTextColor(hdc, rgb(C_TEXT_MUTED));
            draw_text_right(
                hdc,
                &format!("{}–{} de {} (usa la rueda)", scroll + 1, end, total),
                380,
                y,
                cw - 44,
                y + 20,
            );
            y += 26;

            for item in &list[scroll..end] {
                let (tier_bg, tier_txt) = match item.tier {
                    "S+" | "S" => (C_GOLD_FILL, C_GOLD_BRIGHT),
                    "A" => ((22, 46, 34), C_GREEN),
                    "B" => (C_CYAN_FILL, C_CYAN_BRIGHT),
                    _ => ((34, 35, 40), C_TEXT_MUTED),
                };
                draw_round_box(hdc, 34, y + 2, 68, y + 22, 5, tier_bg, tier_txt);
                SelectObject(hdc, font_bold);
                SetTextColor(hdc, rgb(tier_txt));
                draw_text_centered(hdc, item.tier, 36, y + 1, 66, y + 22);

                SetTextColor(hdc, rgb(C_TEXT));
                draw_text_line(
                    hdc,
                    &format!("\"{}\"  —  {}", item.rumour, item.zone),
                    78,
                    y,
                    cw - 46,
                    y + 20,
                );

                SelectObject(hdc, font_small);
                SetTextColor(hdc, rgb(C_TEXT_MUTED));
                draw_text_line(hdc, item.summary, 78, y + 20, cw - 46, y + 38);

                y += 44;
            }
            draw_scrollbar(hdc, cw - 34, panel_top + 38, panel_bottom - 12, total, LIST_VISIBLE, scroll, C_GOLD);
        } else {
            if !st.last_rows.is_empty() {
                let has_pinned_total = st
                    .last_rows
                    .first()
                    .is_some_and(|l| l.starts_with("Total ("));
                let body_rows: &[String] = if has_pinned_total {
                    &st.last_rows[1..]
                } else {
                    &st.last_rows
                };
                let total_body = body_rows.len();
                let is_scrollable = total_body > MAIN_VISIBLE_SCROLL;
                let scroll = if is_scrollable {
                    (*MAIN_SCROLL.lock().unwrap()).min(total_body.saturating_sub(MAIN_VISIBLE_SCROLL))
                } else {
                    0
                };
                let vis_count = if is_scrollable {
                    MAIN_VISIBLE_SCROLL
                } else {
                    total_body
                };
                let end = (scroll + vis_count).min(total_body);

                SelectObject(hdc, font_bold);
                SetTextColor(hdc, rgb(accent_bright));
                let last_hdr = if is_temple_mode {
                    "Último escaneo del Templo"
                } else if is_stash_mode {
                    "Última valoración del Alijo (div / ex / cha)"
                } else {
                    "Último escaneo de Runas"
                };
                draw_text_line(hdc, last_hdr, 34, y, 400, y + 20);
                if total_body > 0 {
                    SelectObject(hdc, font_small);
                    SetTextColor(hdc, rgb(C_TEXT_MUTED));
                    let count_txt = if is_scrollable {
                        format!("{}–{} de {} (usa la rueda)", scroll + 1, end, total_body)
                    } else {
                        format!("{total_body} ítems")
                    };
                    draw_text_right(hdc, &count_txt, 400, y, cw - 44, y + 20);
                }
                y += 22;

                if has_pinned_total {
                    SelectObject(hdc, font_bold);
                    SetTextColor(hdc, rgb(C_GOLD_BRIGHT));
                    draw_text_line(hdc, &st.last_rows[0], 34, y, cw - 44, y + 20);
                    y += 24;
                } else {
                    y += 2;
                }

                let list_top = y;
                let right_pad = if is_scrollable { cw - 44 } else { cw - 34 };
                SelectObject(hdc, font_body);
                for line in &body_rows[scroll..end] {
                    let is_best = line.contains("[BEST]");
                    let is_path = line.contains("Path #") || line.contains("[Camino]");
                    let is_side = line.contains("ponla") || line.contains("[Sala lateral]");
                    let is_val = line.starts_with("[VAL]");
                    let is_sin = line.starts_with("[SIN]");
                    if is_best || is_path || is_side || is_val || is_sin {
                        let (tag, bg_c, tx_c) = if is_best {
                            ("BEST", C_GOLD_FILL, C_GOLD_BRIGHT)
                        } else if is_path {
                            ("PATH", C_GOLD_FILL, C_GOLD_BRIGHT)
                        } else if is_val {
                            ("VAL", C_JADE_FILL, C_JADE_BRIGHT)
                        } else if is_sin {
                            ("SIN", (38, 36, 36), C_TEXT_MUTED)
                        } else {
                            ("SALA", C_CYAN_FILL, C_CYAN_BRIGHT)
                        };
                        draw_round_box(hdc, 34, y + 1, 78, y + 19, 4, bg_c, tx_c);
                        SelectObject(hdc, font_small);
                        SetTextColor(hdc, rgb(tx_c));
                        draw_text_centered(hdc, tag, 34, y, 78, y + 19);
                        SelectObject(hdc, font_body);
                        let clean = line
                            .replace("[BEST]", "")
                            .replace("[VAL]", "")
                            .replace("[SIN]", "")
                            .trim()
                            .to_string();
                        SetTextColor(
                            hdc,
                            rgb(if is_best || is_path {
                                C_GOLD_BRIGHT
                            } else if is_val {
                                C_JADE_BRIGHT
                            } else if is_sin {
                                C_TEXT_MUTED
                            } else {
                                C_TEXT
                            }),
                        );
                        draw_text_line(hdc, &clean, 86, y - 1, right_pad, y + 20);
                    } else {
                        SetTextColor(hdc, rgb(C_TEXT_SOFT));
                        draw_text_line(hdc, line, 34, y - 1, right_pad, y + 20);
                    }
                    y += 22;
                }
                if is_scrollable {
                    draw_scrollbar(
                        hdc,
                        cw - 34,
                        list_top,
                        panel_bottom - 12,
                        total_body,
                        MAIN_VISIBLE_SCROLL,
                        scroll,
                        accent,
                    );
                } else {
                    y += 6;
                    draw_hline(hdc, 34, cw - 34, y, C_BORDER_SUBTLE, 1);
                    y += 10;
                }
            } else {
                SelectObject(hdc, font_bold);
                SetTextColor(hdc, rgb(C_TEXT_SOFT));
                let empty_title = if is_temple_mode {
                    "Pulsa Escanear templo con la Temple Console abierta."
                } else if is_stash_mode {
                    "Configura tu cuenta en Ajustes y pulsa Valorar alijo."
                } else {
                    "Pulsa Escanear runas con Runeshape Combinations abierto."
                };
                draw_text_line(hdc, empty_title, 34, y, cw - 34, y + 22);
                y += 30;
            }

            if y < panel_bottom - 48 {
                SelectObject(hdc, font_bold);
                SetTextColor(hdc, rgb(C_TEXT_MUTED));
                draw_text_line(hdc, "Actividad reciente", 34, y, cw - 34, y + 20);
                y += 22;

                SelectObject(hdc, font_small);
                SetTextColor(hdc, rgb(C_TEXT_FAINT));
                for log in st.logs.iter().rev() {
                    if y + 18 > panel_bottom - 10 {
                        break;
                    }
                    draw_text_line(hdc, log, 34, y, cw - 34, y + 18);
                    y += 18;
                }
            }
        }
    }

    // Quiet two-sided footer
    SelectObject(hdc, font_small);
    SetTextColor(hdc, rgb(C_TEXT_FAINT));
    draw_text_line(hdc, "PoE 2 en Ventana sin bordes", 20, ch - 30, 260, ch - 8);
    draw_text_right(hdc, "Ctrl+Shift+Q para salir  |  AlbertoBeCi/RunePOE2", 260, ch - 30, cw - 20, ch - 8);

    SelectObject(hdc, old_font);
    let _ = DeleteObject(font_brand);
    let _ = DeleteObject(font_bold);
    let _ = DeleteObject(font_body);
    let _ = DeleteObject(font_small);

    let _ = BitBlt(hdc_screen, 0, 0, cw, ch, hdc, 0, 0, SRCCOPY);
    SelectObject(hdc, old_bm);
    let _ = DeleteObject(hbm);
    let _ = DeleteDC(hdc);
    let _ = EndPaint(hwnd, &ps);
}
