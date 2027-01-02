use crate::charts::{render_area_chart_bgra, render_donut_chart_bgra};
use crate::config::{format_hotkey, Config};
use crate::overlay::HotkeyBindings;
use crate::prices::format_div_ex_cha;
use crate::stash_api::StashValuation;
use crate::stash_history::{latest_delta, CategorySlice, DailyBalance, StashCache, StashSnapshot};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::{Arc, Mutex};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, CreateFontW, CreatePen,
    CreateSolidBrush, DeleteDC, DeleteObject, DrawTextW, Ellipse, EndPaint, FillRect,
    InvalidateRect, LineTo, MoveToEx, RoundRect, SelectObject, SetBkMode, SetTextColor,
    StretchDIBits, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS,
    DEFAULT_CHARSET, DEFAULT_PITCH, DIB_RGB_COLORS, DT_CENTER, DT_END_ELLIPSIS, DT_LEFT,
    DT_NOPREFIX, DT_RIGHT, DT_SINGLELINE, DT_VCENTER, FF_DONTCARE, FW_BOLD, FW_NORMAL,
    FW_SEMIBOLD, HDC, HFONT, OUT_DEFAULT_PRECIS, PAINTSTRUCT, PS_SOLID, SRCCOPY, TRANSPARENT,
};
use windows::Win32::System::DataExchange::{CloseClipboard, GetClipboardData, OpenClipboard};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Memory::{GlobalLock, GlobalUnlock};
use windows::Win32::UI::Input::KeyboardAndMouse::GetKeyState;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DrawIconEx, GetClientRect, KillTimer, LoadCursorW, LoadIconW,
    PostMessageW, PostQuitMessage, RegisterClassExW, SetCursor, SetTimer, ShowWindow, DI_NORMAL,
    HICON, IDC_HAND, MINMAXINFO, SW_SHOW, WM_APP, WM_CHAR, WM_CLOSE, WM_DESTROY, WM_ERASEBKGND,
    WM_GETMINMAXINFO, WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE,
    WM_MOUSEWHEEL, WM_PAINT, WM_SETCURSOR, WM_SIZE, WM_SYSKEYDOWN, WM_SYSKEYUP, WM_TIMER,
    WNDCLASSEXW, WS_OVERLAPPEDWINDOW,
};

pub const WM_APP_UPDATE_GUI: u32 = WM_APP + 10;

const WIN_W: i32 = 1040;
const WIN_H: i32 = 696;
const SIDEBAR_W: i32 = 192;
const TABLE_VISIBLE: usize = 8;
const GUIDE_VISIBLE: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ActiveView {
    Home,
    Stash,
    Runes,
    Temple,
    Rumours,
    Ritual,
    Settings,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SortCol {
    ValueDesc,
    ValueAsc,
    QtyDesc,
    NameAsc,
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
    pub stash_item_count: usize,
    pub rates_text: String,
    pub last_updated: String,
    pub status_text: String,
    pub status_kind: StatusKind,
    pub last_rows: Vec<String>,
    pub last_stash: Option<StashValuation>,
    pub stash_history: Vec<StashSnapshot>,
    pub stash_cache: StashCache,
    pub daily_balance: DailyBalance,
    pub stash_breakdown: Vec<CategorySlice>,
    pub logs: VecDeque<String>,
}

impl GuiState {
    pub fn push_log(&mut self, msg: impl Into<String>) {
        if self.logs.len() >= 14 {
            self.logs.pop_front();
        }
        self.logs.push_back(msg.into());
    }
}

#[derive(Clone)]
pub struct GuiShared {
    pub state: Arc<Mutex<GuiState>>,
    pub force_scan_flag: Arc<AtomicBool>,
    pub force_scan_all_flag: Arc<AtomicBool>,
    pub force_refresh_flag: Arc<AtomicBool>,
    pub check_update_flag: Arc<AtomicBool>,
    pub hotkeys: Arc<Mutex<HotkeyBindings>>,
    pub config: Arc<Mutex<Config>>,
}

static GUI_SHARED: Mutex<Option<GuiShared>> = Mutex::new(None);
static GUI_HWND: Mutex<Option<isize>> = Mutex::new(None);
static HOVER_ID: Mutex<Option<usize>> = Mutex::new(None);
static ACTIVE_VIEW: Mutex<ActiveView> = Mutex::new(ActiveView::Stash);
static LIST_SCROLL: Mutex<usize> = Mutex::new(0);
static MAIN_SCROLL: Mutex<usize> = Mutex::new(0);
static SORT_COL: Mutex<SortCol> = Mutex::new(SortCol::ValueDesc);
static SEARCH_QUERY: Mutex<String> = Mutex::new(String::new());
static TAB_FILTER: Mutex<String> = Mutex::new(String::new());
static TAB_CHIPS: Mutex<Vec<(String, (i32, i32, i32, i32))>> = Mutex::new(Vec::new());
static CAPTURING_SLOT: Mutex<Option<usize>> = Mutex::new(None);
static PENDING_MOD_VK: Mutex<Option<u32>> = Mutex::new(None);
// 0 = account_name, 1 = excluded_stash_tabs, 2 = stash search box
static EDITING_FIELD: Mutex<Option<usize>> = Mutex::new(None);
static DRAGGING_FONT_SLIDER: AtomicBool = AtomicBool::new(false);
static HOVER_CHART_IDX: AtomicIsize = AtomicIsize::new(-1);
static RESET_CONFIRM_AT: Mutex<Option<std::time::Instant>> = Mutex::new(None);
const RESET_COUNTDOWN_SECS: u64 = 10;
const TIMER_RESET_MODAL: usize = 1;

pub fn reset_main_scroll() {
    *MAIN_SCROLL.lock().unwrap() = 0;
}

pub fn reset_tab_filter() {
    TAB_FILTER.lock().unwrap().clear();
}

// Sidebar navigation rects (hit IDs 100..=106)
const NAV_ITEMS: &[(usize, ActiveView, &str, (i32, i32, i32, i32))] = &[
    (100, ActiveView::Home, "Inicio", (10, 86, 182, 124)),
    (101, ActiveView::Stash, "Alijo", (10, 130, 182, 168)),
    (102, ActiveView::Runes, "Runas", (10, 174, 182, 212)),
    (103, ActiveView::Temple, "Templo", (10, 218, 182, 256)),
    (104, ActiveView::Rumours, "Rumores", (10, 262, 182, 300)),
    (106, ActiveView::Ritual, "Ritual", (10, 306, 182, 344)),
    (105, ActiveView::Settings, "Ajustes", (10, 584, 182, 622)),
];

// Top-right primary action button & responsive layout helper
#[derive(Debug, Clone, Copy)]
struct GuiLayout {
    cw: i32,
    ch: i32,
    rx: i32,
    extra_w: i32,
    btn_primary_scan: (i32, i32, i32, i32),
    lc: (i32, i32, i32, i32),
    rc: (i32, i32, i32, i32),
    tc: (i32, i32, i32, i32),
    btn_reset_day: (i32, i32, i32, i32),
    btn_scan_all: (i32, i32, i32, i32),
    search_rect: (i32, i32, i32, i32),
    name_x1: i32,
    orig_x0: i32,
    orig_x1: i32,
    qty_x0: i32,
    qty_x1: i32,
    unit_x0: i32,
    unit_x1: i32,
    val_x0: i32,
    sort_name_rect: (i32, i32, i32, i32),
    sort_qty_rect: (i32, i32, i32, i32),
    sort_val_rect: (i32, i32, i32, i32),
    table_visible: usize,
    guide_visible: usize,
}

impl GuiLayout {
    fn from_client(cw: i32, ch: i32) -> Self {
        let rx = (cw - 16).max(1008);
        let extra_w = (rx - 1008).max(0);
        let rc_w = (304 + (extra_w * 20) / 100).min(420);
        let lc = (SIDEBAR_W + 24, 78, rx - rc_w - 14, 250);
        let rc = (rx - rc_w, 78, rx, 250);
        let tc = (SIDEBAR_W + 24, 262, rx, (ch - 34).max(620));
        let btn_scan_all = (rx - 172, 294, rx - 16, 326);
        let btn_reset_day = (rx - 250, 294, rx - 180, 326);
        let search_rect = (228, 294, 512 + extra_w / 3, 326);

        let val_x0 = rx - 274 - (extra_w * 35) / 100;
        let unit_x0 = val_x0 - 92;
        let unit_x1 = val_x0 - 10;
        let qty_x0 = unit_x0 - 66;
        let qty_x1 = unit_x0 - 6;
        let orig_x0 = qty_x0 - 96 - (extra_w * 25) / 100;
        let orig_x1 = qty_x0 - 4;
        let name_x1 = orig_x0 - 6;

        let table_visible = (((tc.3 - 10 - 398) / 26).max(TABLE_VISIBLE as i32)) as usize;
        let guide_visible = (((tc.3 - 12 - 138) / 58).max(GUIDE_VISIBLE as i32)) as usize;

        Self {
            cw,
            ch,
            rx,
            extra_w,
            btn_primary_scan: (rx - 204, 16, rx, 50),
            lc,
            rc,
            tc,
            btn_reset_day,
            btn_scan_all,
            search_rect,
            name_x1,
            orig_x0,
            orig_x1,
            qty_x0,
            qty_x1,
            unit_x0,
            unit_x1,
            val_x0,
            sort_name_rect: (228, 368, name_x1, 392),
            sort_qty_rect: (qty_x0, 368, qty_x1, 392),
            sort_val_rect: (val_x0, 368, rx - 16, 392),
            table_visible,
            guide_visible,
        }
    }
}

impl GuiLayout {
    fn reset_modal_rects(&self) -> ((i32, i32, i32, i32), (i32, i32, i32, i32), (i32, i32, i32, i32)) {
        let mw = 420;
        let mh = 180;
        let x0 = (self.cw - mw) / 2;
        let y0 = (self.ch - mh) / 2;
        let modal = (x0, y0, x0 + mw, y0 + mh);
        let btn_confirm = (x0 + 26, y0 + 118, x0 + 202, y0 + 154);
        let btn_cancel = (x0 + 218, y0 + 118, x0 + 394, y0 + 154);
        (modal, btn_confirm, btn_cancel)
    }
}

unsafe fn current_layout(hwnd: HWND) -> GuiLayout {
    let mut rc = RECT::default();
    let _ = GetClientRect(hwnd, &mut rc);
    GuiLayout::from_client((rc.right - rc.left).max(1), (rc.bottom - rc.top).max(1))
}

const BTN_REFRESH: (i32, i32, i32, i32) = (736, 302, 988, 330); // ID 1 (in Ajustes)
const BTN_UPDATE: (i32, i32, i32, i32) = (736, 338, 988, 366); // ID 2 (in Ajustes)
const BTN_OPEN_TRADE: (i32, i32, i32, i32) = (736, 374, 988, 402); // ID 94 (in Ajustes)

// Settings view interactive rects
const HOTKEY_CHANGE_RECTS: [(i32, i32, i32, i32); 5] = [
    (612, 109, 804, 135),
    (612, 139, 804, 165),
    (612, 169, 804, 195),
    (612, 199, 804, 225),
    (612, 229, 804, 255),
]; // IDs 10..=14
const HOTKEY_RESET_RECT: (i32, i32, i32, i32) = (818, 229, 968, 255); // ID 20
const FIELD_ACCOUNT_RECT: (i32, i32, i32, i32) = (388, 302, 720, 330); // ID 40
const FIELD_TAB_RECT: (i32, i32, i32, i32) = (388, 338, 720, 366); // ID 41
const FIELD_POESESSID_RECT: (i32, i32, i32, i32) = (388, 374, 720, 402); // ID 43
const BTN_THEME_ORACLE: (i32, i32, i32, i32) = (236, 478, 322, 524); // ID 92
const BTN_THEME_OBSIDIAN: (i32, i32, i32, i32) = (327, 478, 413, 524); // ID 80
const BTN_THEME_SAKURA: (i32, i32, i32, i32) = (418, 478, 504, 524); // ID 81
const BTN_THEME_EMBER: (i32, i32, i32, i32) = (509, 478, 595, 524); // ID 89
const BTN_THEME_CYBER: (i32, i32, i32, i32) = (600, 478, 686, 524); // ID 90
const BTN_THEME_BENTO: (i32, i32, i32, i32) = (691, 478, 777, 524); // ID 95
const BTN_CURRENCY_FMT: (i32, i32, i32, i32) = (784, 478, 888, 524); // ID 88
const BTN_LANGUAGE: (i32, i32, i32, i32) = (894, 478, 992, 524); // ID 93
const FONT_FAMILY_RECTS: [(i32, i32, i32, i32); 5] = [
    (236, 558, 308, 588),
    (312, 558, 392, 588),
    (396, 558, 468, 588),
    (472, 558, 540, 588),
    (544, 558, 622, 588),
]; // IDs 82..=85, 91
const BTN_FONT_BOLD: (i32, i32, i32, i32) = (634, 558, 748, 588); // ID 86
const FONT_SLIDER_RECT: (i32, i32, i32, i32) = (760, 554, 988, 590); // ID 87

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
    crate::vaal_ui::draw_styled_box(hdc, l, t, r, b, radius, fill, border);
}

unsafe fn fill_rect_rgb(hdc: HDC, l: i32, t: i32, r: i32, b: i32, fill: (u8, u8, u8)) {
    let br = CreateSolidBrush(rgb(fill));
    let rc = RECT {
        left: l,
        top: t,
        right: r,
        bottom: b,
    };
    FillRect(hdc, &rc, br);
    let _ = DeleteObject(br);
}

unsafe fn draw_hline(hdc: HDC, x0: i32, x1: i32, y: i32, color: (u8, u8, u8), width: i32) {
    let pen = CreatePen(PS_SOLID, width, rgb(color));
    let op = SelectObject(hdc, pen);
    let _ = MoveToEx(hdc, x0, y, None);
    let _ = LineTo(hdc, x1, y);
    SelectObject(hdc, op);
    let _ = DeleteObject(pen);
}

unsafe fn draw_vline(hdc: HDC, x: i32, y0: i32, y1: i32, color: (u8, u8, u8), width: i32) {
    let pen = CreatePen(PS_SOLID, width, rgb(color));
    let op = SelectObject(hdc, pen);
    let _ = MoveToEx(hdc, x, y0, None);
    let _ = LineTo(hdc, x, y1);
    SelectObject(hdc, op);
    let _ = DeleteObject(pen);
}

unsafe fn blit_bgra(hdc: HDC, dst_x: i32, dst_y: i32, w: i32, h: i32, bgra: &[u8]) {
    let bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h, // top-down
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let _ = StretchDIBits(
        hdc,
        dst_x,
        dst_y,
        w,
        h,
        0,
        0,
        w,
        h,
        Some(bgra.as_ptr() as *const _),
        &bmi,
        DIB_RGB_COLORS,
        SRCCOPY,
    );
}

unsafe fn draw_nav_icon(
    hdc: HDC,
    view: ActiveView,
    cx: i32,
    cy: i32,
    color: (u8, u8, u8),
    cutout_bg: (u8, u8, u8),
) {
    let pen = CreatePen(PS_SOLID, 1, rgb(color));
    let br = CreateSolidBrush(rgb(color));
    let op = SelectObject(hdc, pen);
    let ob = SelectObject(hdc, br);
    match view {
        ActiveView::Home => {
            // Simple roof + base
            let _ = MoveToEx(hdc, cx - 6, cy, None);
            let _ = LineTo(hdc, cx, cy - 6);
            let _ = LineTo(hdc, cx + 6, cy);
            let _ = MoveToEx(hdc, cx - 4, cy, None);
            let _ = LineTo(hdc, cx - 4, cy + 5);
            let _ = LineTo(hdc, cx + 4, cy + 5);
            let _ = LineTo(hdc, cx + 4, cy);
        }
        ActiveView::Stash => {
            // Chest box
            let _ = RoundRect(hdc, cx - 6, cy - 4, cx + 6, cy + 5, 3, 3);
            fill_rect_rgb(hdc, cx - 4, cy - 2, cx + 4, cy + 3, cutout_bg);
            let _ = MoveToEx(hdc, cx - 6, cy, None);
            let _ = LineTo(hdc, cx + 6, cy);
        }
        ActiveView::Runes => {
            // Diamond rune
            let _ = MoveToEx(hdc, cx, cy - 6, None);
            let _ = LineTo(hdc, cx + 5, cy);
            let _ = LineTo(hdc, cx, cy + 6);
            let _ = LineTo(hdc, cx - 5, cy);
            let _ = LineTo(hdc, cx, cy - 6);
        }
        ActiveView::Temple => {
            // Stepped pyramid
            let _ = MoveToEx(hdc, cx - 6, cy + 5, None);
            let _ = LineTo(hdc, cx + 6, cy + 5);
            let _ = MoveToEx(hdc, cx - 4, cy + 1, None);
            let _ = LineTo(hdc, cx + 4, cy + 1);
            let _ = MoveToEx(hdc, cx - 2, cy - 3, None);
            let _ = LineTo(hdc, cx + 2, cy - 3);
        }
        ActiveView::Rumours => {
            // List lines
            for dy in [-4, 0, 4] {
                let _ = MoveToEx(hdc, cx - 5, cy + dy, None);
                let _ = LineTo(hdc, cx + 5, cy + dy);
            }
        }
        ActiveView::Ritual => {
            // Ritual altar ring + vertical pillar
            let _ = Ellipse(hdc, cx - 5, cy - 5, cx + 5, cy + 5);
            let inner = CreateSolidBrush(rgb(cutout_bg));
            let old_i = SelectObject(hdc, inner);
            let _ = Ellipse(hdc, cx - 3, cy - 3, cx + 3, cy + 3);
            SelectObject(hdc, old_i);
            let _ = DeleteObject(inner);
            let _ = MoveToEx(hdc, cx, cy - 6, None);
            let _ = LineTo(hdc, cx, cy + 6);
        }
        ActiveView::Settings => {
            // Minimal ring gear dot
            let _ = Ellipse(hdc, cx - 5, cy - 5, cx + 5, cy + 5);
            let inner = CreateSolidBrush(rgb(cutout_bg));
            let old_i = SelectObject(hdc, inner);
            let _ = Ellipse(hdc, cx - 2, cy - 2, cx + 2, cy + 2);
            SelectObject(hdc, old_i);
            let _ = DeleteObject(inner);
        }
    }
    SelectObject(hdc, ob);
    SelectObject(hdc, op);
    let _ = DeleteObject(pen);
    let _ = DeleteObject(br);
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
    // Sync initial view to persisted scan_mode
    let init_mode = shared
        .config
        .lock()
        .map(|c| c.scan_mode.clone())
        .unwrap_or_else(|_| "stash".to_string());
    *ACTIVE_VIEW.lock().unwrap() = match init_mode.as_str() {
        "temple" => ActiveView::Temple,
        "expedition" => ActiveView::Runes,
        "ritual" => ActiveView::Ritual,
        _ => ActiveView::Stash,
    };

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

        let style = WS_OVERLAPPEDWINDOW;
        let title = format!("ExileOracle v{}", crate::updater::CURRENT_VERSION);
        let title_wide: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();

        let hwnd = CreateWindowExW(
            Default::default(),
            class_name,
            PCWSTR(title_wide.as_ptr()),
            style,
            80,
            60,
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

fn hit_test(x: i32, y: i32, lay: &GuiLayout) -> Option<usize> {
    if RESET_CONFIRM_AT.lock().unwrap().is_some() {
        let (_, btn_confirm, btn_cancel) = lay.reset_modal_rects();
        if in_rect(x, y, btn_confirm) {
            return Some(201);
        }
        if in_rect(x, y, btn_cancel) {
            return Some(200);
        }
        return None;
    }
    for &(id, _, _, r) in NAV_ITEMS {
        if in_rect(x, y, r) {
            return Some(id);
        }
    }
    if in_rect(x, y, lay.btn_primary_scan) {
        return Some(0);
    }

    let view = *ACTIVE_VIEW.lock().unwrap();
    match view {
        ActiveView::Stash => {
            if in_rect(x, y, lay.btn_scan_all) {
                return Some(30);
            }
            if in_rect(x, y, lay.btn_reset_day) {
                return Some(31);
            }
            if in_rect(x, y, lay.search_rect) {
                return Some(42);
            }
            if in_rect(x, y, lay.sort_name_rect) {
                return Some(50);
            }
            if in_rect(x, y, lay.sort_qty_rect) {
                return Some(51);
            }
            if in_rect(x, y, lay.sort_val_rect) {
                return Some(52);
            }
            if let Ok(chips) = TAB_CHIPS.lock() {
                for (i, (_, r)) in chips.iter().enumerate() {
                    if in_rect(x, y, *r) {
                        return Some(60 + i);
                    }
                }
            }
        }
        ActiveView::Settings => {
            if in_rect(x, y, BTN_REFRESH) {
                return Some(1);
            }
            if in_rect(x, y, BTN_UPDATE) {
                return Some(2);
            }
            if in_rect(x, y, BTN_OPEN_TRADE) {
                return Some(94);
            }
            for (idx, &r) in HOTKEY_CHANGE_RECTS.iter().enumerate() {
                if in_rect(x, y, r) {
                    return Some(10 + idx);
                }
            }
            if in_rect(x, y, HOTKEY_RESET_RECT) {
                return Some(20);
            }
            if in_rect(x, y, FIELD_ACCOUNT_RECT) {
                return Some(40);
            }
            if in_rect(x, y, FIELD_TAB_RECT) {
                return Some(41);
            }
            if in_rect(x, y, FIELD_POESESSID_RECT) {
                return Some(43);
            }
            if in_rect(x, y, BTN_THEME_ORACLE) {
                return Some(92);
            }
            if in_rect(x, y, BTN_THEME_OBSIDIAN) {
                return Some(80);
            }
            if in_rect(x, y, BTN_THEME_SAKURA) {
                return Some(81);
            }
            if in_rect(x, y, BTN_THEME_EMBER) {
                return Some(89);
            }
            if in_rect(x, y, BTN_THEME_CYBER) {
                return Some(90);
            }
            if in_rect(x, y, BTN_THEME_BENTO) {
                return Some(95);
            }
            if in_rect(x, y, BTN_CURRENCY_FMT) {
                return Some(88);
            }
            if in_rect(x, y, BTN_LANGUAGE) {
                return Some(93);
            }
            for (fi, &fr) in FONT_FAMILY_RECTS.iter().enumerate() {
                if in_rect(x, y, fr) {
                    return Some(if fi == 4 { 91 } else { 82 + fi });
                }
            }
            if in_rect(x, y, BTN_FONT_BOLD) {
                return Some(86);
            }
            if in_rect(x, y, FONT_SLIDER_RECT) {
                return Some(87);
            }
        }
        _ => {}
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
    if field == 2 {
        let mut q = SEARCH_QUERY.lock().unwrap();
        f(&mut q);
        *MAIN_SCROLL.lock().unwrap() = 0;
        notify_gui_update();
        return;
    }
    if let Ok(guard) = GUI_SHARED.lock() {
        if let Some(shared) = guard.as_ref() {
            let mut cfg = shared.config.lock().unwrap();
            let target = match field {
                0 => &mut cfg.account_name,
                3 => &mut cfg.poesessid,
                _ => &mut cfg.excluded_stash_tabs,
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
        0xA2 | 0xA3 | 0x11 => Some(0x11),
        0xA4 | 0xA5 | 0x12 => Some(0x12),
        0xA0 | 0xA1 | 0x10 => Some(0x10),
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
            0 => [&hk.refresh, &hk.update, &hk.price_check],
            1 => [&hk.scan, &hk.update, &hk.price_check],
            2 => [&hk.scan, &hk.refresh, &hk.price_check],
            _ => [&hk.scan, &hk.refresh, &hk.update],
        };
        others.iter().any(|k| k.eq_ignore_ascii_case(&key_name))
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
            2 => hk.update = key_name.clone(),
            3 => hk.price_check = key_name.clone(),
            _ => hk.hideout = key_name.clone(),
        }
    }
    {
        let mut cfg = shared.config.lock().unwrap();
        match slot {
            0 => cfg.hotkey_scan = key_name.clone(),
            1 => cfg.hotkey_refresh = key_name.clone(),
            2 => cfg.hotkey_update = key_name.clone(),
            3 => cfg.hotkey_price_check = key_name.clone(),
            _ => cfg.hotkey_hideout = key_name.clone(),
        }
        let _ = cfg.save();
    }
    crate::overlay::notify_reload_hotkeys();

    let action = match slot {
        0 => "Escanear / valorar",
        1 => "Precios",
        2 => "Actualizar",
        3 => "Price Check",
        _ => "Hideout",
    };
    set_status_and_log(
        &shared.state,
        StatusKind::Ready,
        format!("{action} asignado a {key_name}"),
        Some(format!("Tecla {action} asignada a {key_name}")),
    );
}

fn switch_scan_mode(shared: &GuiShared, new_mode: &str) {
    let changed = {
        let mut cfg = shared.config.lock().unwrap();
        if cfg.scan_mode != new_mode {
            cfg.scan_mode = new_mode.to_string();
            let _ = cfg.save();
            true
        } else {
            false
        }
    };
    if changed {
        crate::overlay::clear_overlay();
    }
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
            if let Ok(hover) = HOVER_ID.lock() {
                if hover.is_some() {
                    if let Ok(hand) = LoadCursorW(None, IDC_HAND) {
                        SetCursor(hand);
                        return LRESULT(1);
                    }
                }
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_LBUTTONUP => {
            DRAGGING_FONT_SLIDER.store(false, Ordering::Relaxed);
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            if DRAGGING_FONT_SLIDER.load(Ordering::Relaxed) {
                let track_l = FONT_SLIDER_RECT.0 + 8;
                let track_r = FONT_SLIDER_RECT.2 - 8;
                let ratio = ((x - track_l) as f32 / (track_r - track_l).max(1) as f32).clamp(0.0, 1.0);
                let delta = (ratio * 6.0).round() as i32 - 2; // -2..=+4
                if delta != crate::theme::active_font_delta() {
                    let fam = crate::theme::active_font_family();
                    let bold = crate::theme::active_font_bold();
                    crate::theme::set_font_settings(fam, bold, delta);
                    if let Ok(guard) = GUI_SHARED.lock() {
                        if let Some(shared) = guard.as_ref() {
                            if let Ok(mut cfg) = shared.config.lock() {
                                cfg.font_size_delta = delta;
                                let _ = cfg.save();
                            }
                        }
                    }
                    crate::price_check_ui::notify_theme_changed();
                    let _ = InvalidateRect(hwnd, None, false);
                }
                return LRESULT(0);
            }
            let lay = current_layout(hwnd);
            let new_hover = hit_test(x, y, &lay);
            let mut changed = {
                let mut h = HOVER_ID.lock().unwrap();
                let c = *h != new_hover;
                *h = new_hover;
                c
            };
            let new_chart_idx = if *ACTIVE_VIEW.lock().unwrap() == ActiveView::Stash {
                let chart_x = lay.lc.0 + 48;
                let chart_y = lay.lc.1 + 52;
                let chart_w = (lay.lc.2 - 18 - chart_x).max(60);
                let chart_h = 98;
                if x >= chart_x - 6 && x <= chart_x + chart_w + 6 && y >= chart_y - 6 && y <= chart_y + chart_h + 6 {
                    let n = GUI_SHARED
                        .lock()
                        .ok()
                        .and_then(|g| g.as_ref().and_then(|s| s.state.lock().ok().map(|st| st.stash_history.len())))
                        .unwrap_or(0);
                    if n == 0 {
                        -1
                    } else if n == 1 {
                        0
                    } else {
                        let pw = (chart_w - 16).max(1) as f32;
                        let ratio = ((x - (chart_x + 6)) as f32 / pw).clamp(0.0, 1.0);
                        (ratio * (n - 1) as f32).round() as isize
                    }
                } else {
                    -1
                }
            } else {
                -1
            };
            if HOVER_CHART_IDX.swap(new_chart_idx, Ordering::Relaxed) != new_chart_idx {
                changed = true;
            }
            if changed {
                let _ = InvalidateRect(hwnd, None, false);
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let lay = current_layout(hwnd);
            if let Some(id) = hit_test(x, y, &lay) {
                if let Ok(guard) = GUI_SHARED.lock() {
                    if let Some(shared) = guard.as_ref() {
                        match id {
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
                            10..=14 => {
                                cancel_capture_if_active();
                                *CAPTURING_SLOT.lock().unwrap() = Some(id - 10);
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
                                    hk.price_check = "Ctrl+D".to_string();
                                    hk.hideout = "F5".to_string();
                                }
                                {
                                    let mut cfg = shared.config.lock().unwrap();
                                    cfg.hotkey_scan = "F7".to_string();
                                    cfg.hotkey_refresh = "F9".to_string();
                                    cfg.hotkey_update = "F10".to_string();
                                    cfg.hotkey_price_check = "Ctrl+D".to_string();
                                    cfg.hotkey_hideout = "F5".to_string();
                                    let _ = cfg.save();
                                }
                                crate::overlay::notify_reload_hotkeys();
                                set_status_and_log(
                                    &shared.state,
                                    StatusKind::Ready,
                                    "Teclas restauradas a F7, F9, F10, Ctrl+D y F5",
                                    Some("Teclas restauradas por defecto".to_string()),
                                );
                            }
                            30 => {
                                cancel_capture_if_active();
                                shared.force_scan_all_flag.store(true, Ordering::Relaxed);
                            }
                            31 => {
                                cancel_capture_if_active();
                                *RESET_CONFIRM_AT.lock().unwrap() = Some(std::time::Instant::now());
                                let _ = SetTimer(hwnd, TIMER_RESET_MODAL, 200, None);
                                let _ = InvalidateRect(hwnd, None, false);
                            }
                            200 => {
                                *RESET_CONFIRM_AT.lock().unwrap() = None;
                                let _ = KillTimer(hwnd, TIMER_RESET_MODAL);
                                let _ = InvalidateRect(hwnd, None, false);
                            }
                            201 => {
                                let ready = RESET_CONFIRM_AT
                                    .lock()
                                    .unwrap()
                                    .is_some_and(|t| t.elapsed().as_secs() >= RESET_COUNTDOWN_SECS);
                                if ready {
                                    *RESET_CONFIRM_AT.lock().unwrap() = None;
                                    let _ = KillTimer(hwnd, TIMER_RESET_MODAL);
                                    if let Ok(mut gst) = shared.state.lock() {
                                        gst.daily_balance.clear_today();
                                        gst.stash_cache.clear_today();
                                        gst.stash_history.clear();
                                        gst.last_stash = None;
                                        gst.stash_breakdown.clear();
                                        gst.last_rows.clear();
                                        let _ = crate::stash_history::save_daily_balance(&gst.daily_balance);
                                        let _ = crate::stash_history::save_stash_cache(&gst.stash_cache);
                                        let _ = crate::stash_history::save_history(&gst.stash_history);
                                        gst.status_kind = StatusKind::Ready;
                                        gst.status_text = crate::i18n::tr("Balance diario y caché reiniciados").to_string();
                                        gst.push_log(crate::i18n::tr("Balance del día y caché reiniciados").to_string());
                                    }
                                    let _ = InvalidateRect(hwnd, None, false);
                                }
                            }
                            40..=43 => {
                                cancel_capture_if_active();
                                *EDITING_FIELD.lock().unwrap() = Some(id - 40);
                                crate::overlay::notify_suspend_hotkeys();
                                let _ = InvalidateRect(hwnd, None, false);
                            }
                            94 => {
                                cancel_capture_if_active();
                                let _ = std::process::Command::new("cmd")
                                    .args(["/C", "start", "", "https://www.pathofexile.com/trade2"])
                                    .spawn();
                            }
                            80 | 81 | 89 | 90 | 92 | 95 => {
                                cancel_capture_if_active();
                                let chosen = match id {
                                    92 => crate::theme::ThemeId::ExileOracle,
                                    81 => crate::theme::ThemeId::Sakura,
                                    89 => crate::theme::ThemeId::Ember,
                                    90 => crate::theme::ThemeId::CyberNeon,
                                    95 => crate::theme::ThemeId::BentoMesh,
                                    _ => crate::theme::ThemeId::Obsidian,
                                };
                                crate::theme::set_active_theme(chosen);
                                {
                                    let mut cfg = shared.config.lock().unwrap();
                                    cfg.theme = chosen.as_str().to_string();
                                    let _ = cfg.save();
                                }
                                crate::price_check_ui::notify_theme_changed();
                                set_status_and_log(
                                    &shared.state,
                                    StatusKind::Ready,
                                    crate::i18n::format_theme_applied(chosen.display_name()),
                                    Some(crate::i18n::format_theme_applied(chosen.display_name())),
                                );
                                let _ = InvalidateRect(hwnd, None, false);
                            }
                            93 => {
                                cancel_capture_if_active();
                                let next_lang = crate::i18n::active_lang().next();
                                crate::i18n::set_language(next_lang);
                                {
                                    let mut cfg = shared.config.lock().unwrap();
                                    cfg.language = next_lang.code().to_string();
                                    let _ = cfg.save();
                                }
                                crate::price_check_ui::notify_theme_changed();
                                set_status_and_log(
                                    &shared.state,
                                    StatusKind::Ready,
                                    crate::i18n::format_lang_applied(next_lang.display_name()),
                                    None,
                                );
                                let _ = InvalidateRect(hwnd, None, false);
                            }
                            88 => {
                                cancel_capture_if_active();
                                let next_fmt = crate::theme::active_currency_format().next();
                                crate::theme::set_currency_format(next_fmt);
                                {
                                    let mut cfg = shared.config.lock().unwrap();
                                    cfg.currency_format = next_fmt.as_str().to_string();
                                    let _ = cfg.save();
                                }
                                crate::price_check_ui::notify_theme_changed();
                                set_status_and_log(
                                    &shared.state,
                                    StatusKind::Ready,
                                    format!("Formato divisas: {}", next_fmt.ui_label()),
                                    None,
                                );
                                let _ = InvalidateRect(hwnd, None, false);
                            }
                            82..=85 | 91 => {
                                cancel_capture_if_active();
                                let fi = if id == 91 { 4 } else { id - 82 };
                                let fam = crate::theme::FONT_FAMILIES[fi];
                                let bold = crate::theme::active_font_bold();
                                let delta = crate::theme::active_font_delta();
                                crate::theme::set_font_settings(fam, bold, delta);
                                {
                                    let mut cfg = shared.config.lock().unwrap();
                                    cfg.font_family = fam.to_string();
                                    let _ = cfg.save();
                                }
                                crate::price_check_ui::notify_theme_changed();
                                set_status_and_log(
                                    &shared.state,
                                    StatusKind::Ready,
                                    format!("Fuente cambiada a {}", crate::theme::font_display_name(fam)),
                                    None,
                                );
                                let _ = InvalidateRect(hwnd, None, false);
                            }
                            86 => {
                                cancel_capture_if_active();
                                let fam = crate::theme::active_font_family();
                                let bold = !crate::theme::active_font_bold();
                                let delta = crate::theme::active_font_delta();
                                crate::theme::set_font_settings(fam, bold, delta);
                                {
                                    let mut cfg = shared.config.lock().unwrap();
                                    cfg.font_bold = bold;
                                    let _ = cfg.save();
                                }
                                crate::price_check_ui::notify_theme_changed();
                                let _ = InvalidateRect(hwnd, None, false);
                            }
                            87 => {
                                cancel_capture_if_active();
                                DRAGGING_FONT_SLIDER.store(true, Ordering::Relaxed);
                                let track_l = FONT_SLIDER_RECT.0 + 8;
                                let track_r = FONT_SLIDER_RECT.2 - 8;
                                let ratio = ((x - track_l) as f32 / (track_r - track_l).max(1) as f32).clamp(0.0, 1.0);
                                let delta = (ratio * 6.0).round() as i32 - 2;
                                let fam = crate::theme::active_font_family();
                                let bold = crate::theme::active_font_bold();
                                crate::theme::set_font_settings(fam, bold, delta);
                                {
                                    let mut cfg = shared.config.lock().unwrap();
                                    cfg.font_size_delta = delta;
                                    let _ = cfg.save();
                                }
                                crate::price_check_ui::notify_theme_changed();
                                let _ = InvalidateRect(hwnd, None, false);
                            }
                            60..=72 => {
                                let idx = id - 60;
                                if let Ok(chips) = TAB_CHIPS.lock() {
                                    if let Some((tab_key, _)) = chips.get(idx) {
                                        *TAB_FILTER.lock().unwrap() = tab_key.clone();
                                        *MAIN_SCROLL.lock().unwrap() = 0;
                                    }
                                }
                                let _ = InvalidateRect(hwnd, None, false);
                            }
                            50 => {
                                *SORT_COL.lock().unwrap() = SortCol::NameAsc;
                                *MAIN_SCROLL.lock().unwrap() = 0;
                                let _ = InvalidateRect(hwnd, None, false);
                            }
                            51 => {
                                *SORT_COL.lock().unwrap() = SortCol::QtyDesc;
                                *MAIN_SCROLL.lock().unwrap() = 0;
                                let _ = InvalidateRect(hwnd, None, false);
                            }
                            52 => {
                                let mut s = SORT_COL.lock().unwrap();
                                *s = if *s == SortCol::ValueDesc {
                                    SortCol::ValueAsc
                                } else {
                                    SortCol::ValueDesc
                                };
                                *MAIN_SCROLL.lock().unwrap() = 0;
                                let _ = InvalidateRect(hwnd, None, false);
                            }
                            100..=106 => {
                                cancel_capture_if_active();
                                let next_view = NAV_ITEMS
                                    .iter()
                                    .find(|n| n.0 == id)
                                    .map(|n| n.1)
                                    .unwrap_or(ActiveView::Home);
                                *ACTIVE_VIEW.lock().unwrap() = next_view;
                                *LIST_SCROLL.lock().unwrap() = 0;
                                match next_view {
                                    ActiveView::Stash => switch_scan_mode(shared, "stash"),
                                    ActiveView::Runes => switch_scan_mode(shared, "expedition"),
                                    ActiveView::Temple => switch_scan_mode(shared, "temple"),
                                    ActiveView::Ritual => switch_scan_mode(shared, "ritual"),
                                    _ => {}
                                }
                                let _ = InvalidateRect(hwnd, None, false);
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
            if (wparam.0 as u32) == 0x1B && RESET_CONFIRM_AT.lock().unwrap().is_some() {
                *RESET_CONFIRM_AT.lock().unwrap() = None;
                let _ = KillTimer(hwnd, TIMER_RESET_MODAL);
                let _ = InvalidateRect(hwnd, None, false);
                return LRESULT(0);
            }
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
            if (wparam.0 as u32) == 0x1B && RESET_CONFIRM_AT.lock().unwrap().is_some() {
                *RESET_CONFIRM_AT.lock().unwrap() = None;
                let _ = KillTimer(hwnd, TIMER_RESET_MODAL);
                let _ = InvalidateRect(hwnd, None, false);
                return LRESULT(0);
            }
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
                                    "Ctrl+Shift+Q está reservado para salir.",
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
                    if *PENDING_MOD_VK.lock().unwrap() == Some(mod_vk) {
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
            let view = *ACTIVE_VIEW.lock().unwrap();
            let delta = ((wparam.0 >> 16) as u16) as i16;
            let lay = current_layout(hwnd);
            match view {
                ActiveView::Rumours => {
                    let max_s = crate::rumours::EXPEDITION_RUMOURS
                        .len()
                        .saturating_sub(lay.guide_visible);
                    let mut sc = LIST_SCROLL.lock().unwrap();
                    *sc = if delta < 0 {
                        (*sc + 2).min(max_s)
                    } else {
                        sc.saturating_sub(2)
                    };
                    let _ = InvalidateRect(hwnd, None, false);
                }
                ActiveView::Temple => {
                    let max_s = crate::temple_guide::TEMPLE_GUIDE
                        .len()
                        .saturating_sub(lay.guide_visible);
                    let mut sc = LIST_SCROLL.lock().unwrap();
                    *sc = if delta < 0 {
                        (*sc + 2).min(max_s)
                    } else {
                        sc.saturating_sub(2)
                    };
                    let _ = InvalidateRect(hwnd, None, false);
                }
                ActiveView::Stash => {
                    let mut sc = MAIN_SCROLL.lock().unwrap();
                    *sc = if delta < 0 {
                        sc.saturating_add(2)
                    } else {
                        sc.saturating_sub(2)
                    };
                    let _ = InvalidateRect(hwnd, None, false);
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_GETMINMAXINFO => {
            let mmi = &mut *(lparam.0 as *mut MINMAXINFO);
            mmi.ptMinTrackSize.x = WIN_W;
            mmi.ptMinTrackSize.y = WIN_H;
            LRESULT(0)
        }
        WM_SIZE => {
            let _ = InvalidateRect(hwnd, None, false);
            LRESULT(0)
        }
        WM_TIMER => {
            if wparam.0 == TIMER_RESET_MODAL {
                if RESET_CONFIRM_AT.lock().unwrap().is_some() {
                    let _ = InvalidateRect(hwnd, None, false);
                } else {
                    let _ = KillTimer(hwnd, TIMER_RESET_MODAL);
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
    DrawTextW(hdc, &mut wide, &mut rect, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS);
}

unsafe fn draw_text_right(hdc: HDC, text: &str, l: i32, t: i32, r: i32, b: i32) {
    let mut rect = RECT { left: l, top: t, right: r, bottom: b };
    let mut wide: Vec<u16> = text.encode_utf16().collect();
    DrawTextW(hdc, &mut wide, &mut rect, DT_RIGHT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS);
}

unsafe fn draw_text_line(hdc: HDC, text: &str, l: i32, t: i32, r: i32, b: i32) {
    let mut rect = RECT { left: l, top: t, right: r, bottom: b };
    let mut wide: Vec<u16> = text.encode_utf16().collect();
    DrawTextW(hdc, &mut wide, &mut rect, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS);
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
    let pal = crate::theme::palette();
    draw_round_box(hdc, x, top, x + 6, bottom, 4, pal.row_alt, pal.border_subtle);
    let thumb_h = ((track_h as f32) * (visible as f32 / total as f32))
        .round()
        .max(26.0) as i32;
    let max_scroll = (total - visible).max(1) as f32;
    let ratio = (scroll as f32 / max_scroll).clamp(0.0, 1.0);
    let thumb_y = top + ((track_h - thumb_h) as f32 * ratio).round() as i32;
    draw_round_box(hdc, x, thumb_y, x + 6, thumb_y + thumb_h, 4, accent, accent);
}

unsafe fn make_font(height: i32, weight: i32, _face: PCWSTR) -> HFONT {
    let mut face_w: Vec<u16> = crate::theme::active_font_family().encode_utf16().collect();
    face_w.push(0);
    CreateFontW(
        crate::theme::scale_font_height(height),
        0,
        0,
        0,
        crate::theme::apply_font_weight(weight),
        0,
        0,
        0,
        DEFAULT_CHARSET.0 as u32,
        OUT_DEFAULT_PRECIS.0 as u32,
        CLIP_DEFAULT_PRECIS.0 as u32,
        CLEARTYPE_QUALITY.0 as u32,
        (DEFAULT_PITCH.0 | FF_DONTCARE.0) as u32,
        PCWSTR(face_w.as_ptr()),
    )
}

unsafe fn paint_gui(hwnd: HWND) {
    let mut ps = PAINTSTRUCT::default();
    let hdc_screen = BeginPaint(hwnd, &mut ps);

    let mut client = RECT::default();
    let _ = GetClientRect(hwnd, &mut client);
    let cw = (client.right - client.left).max(1);
    let ch = (client.bottom - client.top).max(1);
    let lay = GuiLayout::from_client(cw, ch);

    let hdc = CreateCompatibleDC(hdc_screen);
    let hbm = CreateCompatibleBitmap(hdc_screen, cw, ch);
    let old_bm = SelectObject(hdc, hbm);

    let pal = crate::theme::palette();
    #[allow(non_snake_case)]
    let (
        C_BG,
        C_SIDEBAR,
        C_CARD,
        C_ROW_ALT,
        C_ROW_HOV,
        C_INPUT,
        C_BORDER,
        C_BORDER_SUBTLE,
        C_GOLD,
        C_GOLD_BRIGHT,
        C_GOLD_FILL,
        C_CYAN,
        C_CYAN_BRIGHT,
        C_CYAN_FILL,
        C_JADE,
        C_JADE_BRIGHT,
        C_JADE_FILL,
        C_TEXT,
        C_TEXT_SOFT,
        C_TEXT_MUTED,
        C_TEXT_FAINT,
        C_GREEN,
        C_RED,
    ) = (
        pal.bg,
        pal.sidebar,
        pal.card,
        pal.row_alt,
        pal.row_hov,
        pal.input,
        pal.border,
        pal.border_subtle,
        pal.gold,
        pal.gold_bright,
        pal.gold_fill,
        pal.cyan,
        pal.cyan_bright,
        pal.cyan_fill,
        pal.jade,
        pal.jade_bright,
        pal.jade_fill,
        pal.text,
        pal.text_soft,
        pal.text_muted,
        pal.text_faint,
        pal.green,
        pal.red,
    );

    // Base themed canvas (Vaal carved stone texture in ExileOracle style, clean flat fill in classic themes)
    if crate::theme::is_exile_oracle_style() {
        crate::vaal_ui::draw_vaal_stone_bg(hdc, cw, ch, SIDEBAR_W);
        draw_vline(hdc, SIDEBAR_W, 0, ch, C_BORDER, 1);
        draw_vline(hdc, SIDEBAR_W + 2, 0, ch, C_BORDER_SUBTLE, 1);
    } else if crate::theme::is_bento_mesh_style() {
        crate::vaal_ui::draw_bento_mesh_bg(hdc, cw, ch, SIDEBAR_W);
        draw_vline(hdc, SIDEBAR_W, 0, ch, C_BORDER_SUBTLE, 1);
    } else {
        fill_rect_rgb(hdc, 0, 0, cw, ch, C_BG);
        fill_rect_rgb(hdc, 0, 0, SIDEBAR_W, ch, C_SIDEBAR);
        draw_vline(hdc, SIDEBAR_W, 0, ch, C_BORDER_SUBTLE, 1);
    }

    let font_brand = make_font(23, FW_BOLD.0 as i32, w!("Georgia"));
    let font_h1 = make_font(20, FW_SEMIBOLD.0 as i32, w!("Segoe UI"));
    let font_h2 = make_font(15, FW_SEMIBOLD.0 as i32, w!("Segoe UI"));
    let font_kpi = make_font(22, FW_BOLD.0 as i32, w!("Segoe UI"));
    let font_bold = make_font(14, FW_SEMIBOLD.0 as i32, w!("Segoe UI"));
    let font_body = make_font(13, FW_NORMAL.0 as i32, w!("Segoe UI"));
    let font_small = make_font(12, FW_NORMAL.0 as i32, w!("Segoe UI"));

    SetBkMode(hdc, TRANSPARENT);
    let old_font = SelectObject(hdc, font_brand);

    // Sidebar brand header with embedded ExileOracle emblem + Vaal ornamental divider
    if let Ok(hinst) = GetModuleHandleW(None) {
        if let Ok(hico) = LoadIconW(hinst, PCWSTR(1 as *const u16)) {
            let _ = DrawIconEx(hdc, 16, 17, hico, 30, 30, 0, None, DI_NORMAL);
        }
    }
    SetTextColor(hdc, rgb(C_GOLD_BRIGHT));
    draw_text_line(hdc, "ExileOracle", 52, 16, SIDEBAR_W - 10, 44);
    SelectObject(hdc, font_small);
    SetTextColor(hdc, rgb(C_TEXT_FAINT));
    draw_text_line(hdc, &format!("v{} · PoE 2", crate::updater::CURRENT_VERSION), 52, 43, SIDEBAR_W - 10, 61);
    draw_hline(hdc, 18, SIDEBAR_W - 18, 70, C_BORDER_SUBTLE, 1);
    draw_hline(hdc, SIDEBAR_W / 2 - 26, SIDEBAR_W / 2 + 26, 70, C_GOLD, 1);

    let active_view = *ACTIVE_VIEW.lock().unwrap();
    let hover = *HOVER_ID.lock().unwrap();
    let state = GUI_SHARED
        .lock()
        .ok()
        .and_then(|g| g.as_ref().and_then(|s| s.state.lock().ok().map(|st| st.clone())));
    let hk = GUI_SHARED
        .lock()
        .ok()
        .and_then(|g| g.as_ref().and_then(|s| s.hotkeys.lock().ok().map(|b| b.clone())))
        .unwrap_or(HotkeyBindings {
            scan: "F7".to_string(),
            refresh: "F9".to_string(),
            update: "F10".to_string(),
            price_check: "Ctrl+D".to_string(),
            hideout: "F5".to_string(),
        });

    // Draw sidebar navigation items
    for &(id, view, label, rect) in NAV_ITEMS {
        let is_act = active_view == view;
        let is_hov = hover == Some(id);
        let (acc, fill) = match view {
            ActiveView::Temple | ActiveView::Runes => (C_CYAN, C_CYAN_FILL),
            ActiveView::Ritual => (C_GOLD, C_GOLD_FILL),
            ActiveView::Stash if !crate::theme::is_exile_oracle_style() => (C_JADE, C_JADE_FILL),
            _ => (C_GOLD, C_GOLD_FILL),
        };
        let nav_bg = if is_act {
            fill
        } else if is_hov {
            C_ROW_HOV
        } else {
            C_SIDEBAR
        };
        if is_act {
            draw_round_box(hdc, rect.0, rect.1, rect.2, rect.3, 7, fill, acc);
            // Left active rail bar
            draw_round_box(hdc, rect.0, rect.1 + 7, rect.0 + 4, rect.3 - 7, 2, acc, acc);
        } else if is_hov {
            draw_round_box(hdc, rect.0, rect.1, rect.2, rect.3, 7, C_ROW_HOV, C_BORDER);
        }
        let icon_col = if is_act {
            acc
        } else if is_hov {
            C_TEXT
        } else {
            C_TEXT_MUTED
        };
        draw_nav_icon(hdc, view, rect.0 + 22, (rect.1 + rect.3) / 2, icon_col, nav_bg);
        SelectObject(hdc, if is_act { font_bold } else { font_body });
        SetTextColor(
            hdc,
            rgb(if is_act {
                C_TEXT
            } else if is_hov {
                C_TEXT
            } else {
                C_TEXT_SOFT
            }),
        );
        draw_text_line(hdc, crate::i18n::tr(label), rect.0 + 40, rect.1, rect.2 - 10, rect.3);
    }

    // Subtle divider above bottom Settings link
    draw_hline(hdc, 18, SIDEBAR_W - 18, 572, C_BORDER_SUBTLE, 1);

    // Top bar (right of sidebar)
    let page_title = crate::i18n::tr(match active_view {
        ActiveView::Home => "Resumen general",
        ActiveView::Stash => "Rastreador del alijo",
        ActiveView::Runes => "Expedition · Runeshape",
        ActiveView::Temple => "Templo Vaal · Atziri",
        ActiveView::Rumours => "Rumores Expedition 1.0",
        ActiveView::Ritual => "Ritual · Omens",
        ActiveView::Settings => "Ajustes y atajos",
    });
    let page_accent = match active_view {
        ActiveView::Temple | ActiveView::Runes => C_CYAN,
        ActiveView::Stash if !crate::theme::is_exile_oracle_style() => C_JADE,
        _ => C_GOLD,
    };
    let page_accent_fill = match active_view {
        ActiveView::Temple | ActiveView::Runes => C_CYAN_FILL,
        ActiveView::Stash if !crate::theme::is_exile_oracle_style() => C_JADE_FILL,
        _ => C_GOLD_FILL,
    };

    SelectObject(hdc, font_h1);
    SetTextColor(hdc, rgb(C_TEXT));
    draw_text_line(hdc, page_title, SIDEBAR_W + 24, 12, 624, 38);

    if let Some(ref st) = state {
        SelectObject(hdc, font_small);
        let status_dot_col = match st.status_kind {
            StatusKind::Ready => C_GREEN,
            StatusKind::Busy => C_GOLD_BRIGHT,
            StatusKind::Error => C_RED,
        };
        draw_round_box(hdc, SIDEBAR_W + 24, 43, SIDEBAR_W + 31, 50, 4, status_dot_col, status_dot_col);
        SetTextColor(hdc, rgb(status_dot_col));
        draw_text_line(hdc, &st.status_text, SIDEBAR_W + 38, 36, 792, 56);
    }

    // Primary action button in top-right header (Precios/Act. moved to Ajustes -> Actualizar)
    let scan_lbl = match active_view {
        ActiveView::Temple => crate::i18n::format_scan_btn(1, &hk.scan),
        ActiveView::Runes => crate::i18n::format_scan_btn(2, &hk.scan),
        ActiveView::Ritual => crate::i18n::format_scan_btn(3, &hk.scan),
        _ => crate::i18n::format_scan_btn(0, &hk.scan),
    };
    SelectObject(hdc, font_bold);
    draw_round_box(
        hdc,
        lay.btn_primary_scan.0,
        lay.btn_primary_scan.1,
        lay.btn_primary_scan.2,
        lay.btn_primary_scan.3,
        7,
        page_accent_fill,
        if hover == Some(0) { C_TEXT } else { page_accent },
    );
    SetTextColor(hdc, rgb(C_TEXT));
    draw_text_centered(
        hdc,
        &scan_lbl,
        lay.btn_primary_scan.0 + 4,
        lay.btn_primary_scan.1,
        lay.btn_primary_scan.2 - 4,
        lay.btn_primary_scan.3,
    );

    draw_hline(hdc, SIDEBAR_W + 1, cw, 64, C_BORDER_SUBTLE, 1);

    // Main page content
    if let Some(st) = state {
        match active_view {
            ActiveView::Stash => {
                // === TOP ANALYTICS ROW ===
                // Left Card: Value over time (Area-Line chart)
                let lc = lay.lc;
                draw_round_box(hdc, lc.0, lc.1, lc.2, lc.3, 9, C_CARD, C_BORDER_SUBTLE);
                SelectObject(hdc, font_h2);
                SetTextColor(hdc, rgb(C_TEXT));
                draw_text_line(hdc, crate::i18n::tr("Balance total del día"), lc.0 + 16, lc.1 + 10, lc.0 + 260, lc.1 + 32);
                SelectObject(hdc, font_small);
                SetTextColor(hdc, rgb(C_TEXT_MUTED));
                let daily_summary = st.daily_balance.summary_line();
                draw_text_line(hdc, &daily_summary, lc.0 + 16, lc.1 + 30, lc.2 - 156, lc.1 + 46);

                let (day_div, _, _, day_items) = st.daily_balance.totals();
                let cur_div = if day_items > 0 || day_div > 0.0 {
                    day_div
                } else {
                    st.last_stash.as_ref().map(|v| v.total_div).unwrap_or_else(|| {
                        st.stash_history.last().map(|s| s.total_div).unwrap_or(0.0)
                    })
                };
                let (u_div_lbl, _, _) = crate::theme::active_currency_format().labels();
                SelectObject(hdc, font_h2);
                SetTextColor(hdc, rgb(C_GOLD_BRIGHT));
                draw_text_right(hdc, &format!("{cur_div:.2} {u_div_lbl}"), lc.2 - 156, lc.1 + 10, lc.2 - 16, lc.1 + 32);
                if let Some((dd, dp)) = latest_delta(&st.stash_history) {
                    SelectObject(hdc, font_small);
                    let dcol = if dd >= 0.0 { C_GREEN } else { C_RED };
                    SetTextColor(hdc, rgb(dcol));
                    let sign = if dd >= 0.0 { "+" } else { "" };
                    draw_text_right(hdc, &format!("{sign}{dd:.2} div ({sign}{dp:.1}%)"), lc.2 - 220, lc.1 + 29, lc.2 - 16, lc.1 + 46);
                }

                let values: Vec<f64> = if !st.stash_history.is_empty() {
                    st.stash_history.iter().map(|s| s.total_div).collect()
                } else if cur_div > 0.0 {
                    vec![cur_div]
                } else {
                    vec![]
                };
                let chart_x = lc.0 + 48;
                let chart_y = lc.1 + 52;
                let chart_w = (lc.2 - 18 - chart_x).max(60);
                let chart_h = 98;
                let (chart_buf, min_v, max_v) = if let Some(mut glass_buf) =
                    crate::vaal_ui::sample_bento_glass_rect(
                        chart_x,
                        chart_y,
                        chart_w,
                        chart_h,
                        lc.1,
                        lc.3 - lc.1,
                        C_CARD,
                    ) {
                    let (mn, mx) = crate::charts::render_area_chart_on_bgra(
                        &mut glass_buf,
                        chart_w as usize,
                        chart_h as usize,
                        &values,
                        C_GOLD,
                    );
                    (glass_buf, mn, mx)
                } else {
                    render_area_chart_bgra(
                        chart_w as usize,
                        chart_h as usize,
                        C_CARD,
                        &values,
                        C_GOLD,
                    )
                };
                blit_bgra(hdc, chart_x, chart_y, chart_w, chart_h, &chart_buf);

                // Y-axis min/max labels
                SelectObject(hdc, font_small);
                SetTextColor(hdc, rgb(C_TEXT_FAINT));
                draw_text_right(hdc, &format!("{max_v:.1}d"), lc.0 + 6, chart_y + 2, chart_x - 4, chart_y + 18);
                draw_text_right(hdc, &format!("{min_v:.1}d"), lc.0 + 6, chart_y + chart_h - 20, chart_x - 4, chart_y + chart_h - 2);
                if let (Some(first), Some(last)) = (st.stash_history.first(), st.stash_history.last()) {
                    draw_text_line(hdc, &first.short_label(), chart_x, chart_y + chart_h + 2, chart_x + 70, lc.3 - 4);
                    draw_text_right(hdc, &last.short_label(), chart_x + chart_w - 70, chart_y + chart_h + 2, chart_x + chart_w, lc.3 - 4);
                }

                // Interactive hover crosshair + historical snapshot tooltip on chart vertices
                let h_idx = HOVER_CHART_IDX.load(Ordering::Relaxed);
                if h_idx >= 0 && (h_idx as usize) < st.stash_history.len() {
                    let hi = h_idx as usize;
                    let n = st.stash_history.len();
                    let snap = &st.stash_history[hi];
                    let pw = (chart_w - 16).max(1) as f32;
                    let ph = (chart_h - 16).max(1) as f32;
                    let fx = if n <= 1 { 0.5 } else { hi as f32 / (n - 1) as f32 };
                    let fy = if (max_v - min_v).abs() > 1e-6 {
                        ((snap.total_div - min_v) / (max_v - min_v)).clamp(0.0, 1.0) as f32
                    } else {
                        0.5
                    };
                    let vx = chart_x + 6 + (fx * pw).round() as i32;
                    let vy = chart_y + 10 + ((1.0 - fy) * ph).round() as i32;

                    let c_pen = CreatePen(PS_SOLID, 1, rgb(C_GOLD));
                    let old_p = SelectObject(hdc, c_pen);
                    let _ = MoveToEx(hdc, vx, chart_y + 4, None);
                    let _ = LineTo(hdc, vx, chart_y + chart_h - 4);
                    SelectObject(hdc, old_p);
                    let _ = DeleteObject(c_pen);

                    let h_br = CreateSolidBrush(rgb(C_GOLD_BRIGHT));
                    let h_pen = CreatePen(PS_SOLID, 2, rgb(C_CARD));
                    let ob = SelectObject(hdc, h_br);
                    let op = SelectObject(hdc, h_pen);
                    let _ = Ellipse(hdc, vx - 5, vy - 5, vx + 5, vy + 5);
                    SelectObject(hdc, ob);
                    SelectObject(hdc, op);
                    let _ = DeleteObject(h_br);
                    let _ = DeleteObject(h_pen);

                    let mut tip_lines: Vec<(String, (u8, u8, u8))> = Vec::new();
                    tip_lines.push((
                        format!("{}  ·  {:.2} div ({:.0} ex)", snap.date_time_label(), snap.total_div, snap.total_ex),
                        C_GOLD_BRIGHT,
                    ));
                    if snap.delta_div.abs() >= 0.005 {
                        let sign = if snap.delta_div >= 0.0 { "+" } else { "" };
                        let col = if snap.delta_div >= 0.0 { C_GREEN } else { C_RED };
                        tip_lines.push((
                            format!("Cambio real: {sign}{:.2} div ({sign}{:.1}%)", snap.delta_div, snap.delta_pct),
                            col,
                        ));
                    } else if hi > 0 {
                        let prev_d = st.stash_history[hi - 1].total_div;
                        let dd = snap.total_div - prev_d;
                        let dp = if prev_d.abs() > 1e-6 { (dd / prev_d) * 100.0 } else { 0.0 };
                        let sign = if dd >= 0.0 { "+" } else { "" };
                        let col = if dd >= 0.0 { C_GREEN } else { C_RED };
                        tip_lines.push((
                            format!("Cambio: {sign}{dd:.2} div ({sign}{dp:.1}%)"),
                            col,
                        ));
                    } else {
                        tip_lines.push(("Primera lectura de la sesión".to_string(), C_TEXT_MUTED));
                    }
                    if !snap.tabs_summary.is_empty() {
                        let tabs_str: String = snap
                            .tabs_summary
                            .iter()
                            .take(3)
                            .map(|(lbl, d)| format!("{lbl} {d:.1}d"))
                            .collect::<Vec<_>>()
                            .join(" · ");
                        tip_lines.push((tabs_str, C_TEXT_MUTED));
                    }
                    for d_line in snap.top_deltas.iter().take(3) {
                        let col = if d_line.contains("(+") || d_line.starts_with('+') {
                            C_GREEN
                        } else {
                            C_RED
                        };
                        tip_lines.push((d_line.clone(), col));
                    }

                    let tip_w = 276i32;
                    let tip_h = 12 + tip_lines.len() as i32 * 16;
                    let tip_x = if vx + 14 + tip_w <= lc.2 - 6 {
                        vx + 14
                    } else {
                        (vx - 14 - tip_w).max(lc.0 + 6)
                    };
                    let tip_y = (vy - tip_h / 2).clamp(lc.1 + 8, (lc.3 + 42 - tip_h).max(lc.1 + 8));
                    draw_round_box(hdc, tip_x, tip_y, tip_x + tip_w, tip_y + tip_h, 7, C_SIDEBAR, C_GOLD);
                    SelectObject(hdc, font_small);
                    for (li, (txt, col)) in tip_lines.iter().enumerate() {
                        let ly = tip_y + 6 + li as i32 * 16;
                        SetTextColor(hdc, rgb(*col));
                        draw_text_line(hdc, txt, tip_x + 10, ly, tip_x + tip_w - 10, ly + 15);
                    }
                }

                // Right Card: Category Donut breakdown
                let rc = lay.rc;
                draw_round_box(hdc, rc.0, rc.1, rc.2, rc.3, 9, C_CARD, C_BORDER_SUBTLE);
                SelectObject(hdc, font_h2);
                SetTextColor(hdc, rgb(C_TEXT));
                draw_text_line(hdc, crate::i18n::tr("Desglose de valor"), rc.0 + 16, rc.1 + 10, rc.2 - 16, lc.1 + 32);
                SelectObject(hdc, font_small);
                SetTextColor(hdc, rgb(C_TEXT_MUTED));
                draw_text_line(hdc, crate::i18n::tr("Por categoría en la última lectura"), rc.0 + 16, rc.1 + 30, rc.2 - 16, lc.1 + 46);

                let d_size = 112i32;
                let d_x = rc.0 + 16;
                let d_y = rc.1 + 52;
                let d_buf = if let Some(mut glass_buf) = crate::vaal_ui::sample_bento_glass_rect(
                    d_x,
                    d_y,
                    d_size,
                    d_size,
                    rc.1,
                    rc.3 - rc.1,
                    C_CARD,
                ) {
                    crate::charts::render_donut_chart_on_bgra(
                        &mut glass_buf,
                        d_size as usize,
                        &st.stash_breakdown,
                    );
                    glass_buf
                } else {
                    render_donut_chart_bgra(d_size as usize, C_CARD, &st.stash_breakdown)
                };
                blit_bgra(hdc, d_x, d_y, d_size, d_size, &d_buf);

                let donut_div = st.last_stash.as_ref().map(|v| v.total_div).unwrap_or(0.0);
                // Donut center total (shifted slightly up to match 3D tilted ring center)
                SelectObject(hdc, font_bold);
                SetTextColor(hdc, rgb(C_TEXT));
                draw_text_centered(hdc, &format!("{donut_div:.1}d"), d_x, d_y - 4, d_x + d_size, d_y + d_size - 6);

                // Legend on right of donut
                let mut ly = rc.1 + 54;
                for sl in st.stash_breakdown.iter().take(5) {
                    draw_round_box(hdc, rc.0 + 136, ly + 4, rc.0 + 146, ly + 14, 5, sl.color, sl.color);
                    SelectObject(hdc, font_small);
                    SetTextColor(hdc, rgb(C_TEXT_SOFT));
                    draw_text_line(hdc, &sl.label, rc.0 + 152, ly, rc.2 - 88, ly + 18);
                    SetTextColor(hdc, rgb(C_TEXT_MUTED));
                    draw_text_right(hdc, &format!("{:.2}d", sl.value_div), rc.2 - 86, ly, rc.2 - 14, ly + 18);
                    ly += 21;
                }
                if st.stash_breakdown.is_empty() {
                    SelectObject(hdc, font_small);
                    SetTextColor(hdc, rgb(C_TEXT_FAINT));
                    draw_text_line(hdc, crate::i18n::tr("Sin datos aún"), rc.0 + 144, rc.1 + 96, rc.2 - 14, rc.1 + 116);
                }

                // === BOTTOM TABLE CARD ===
                let tc = lay.tc;
                draw_round_box(hdc, tc.0, tc.1, tc.2, tc.3, 9, C_CARD, C_BORDER_SUBTLE);

                SelectObject(hdc, font_h2);
                SetTextColor(hdc, rgb(C_TEXT));
                draw_text_line(hdc, crate::i18n::tr("Detalles de la instantánea"), tc.0 + 16, tc.1 + 10, tc.0 + 260, tc.1 + 32);

                if let Some(ref val) = st.last_stash {
                    SelectObject(hdc, font_small);
                    SetTextColor(hdc, rgb(C_GOLD_BRIGHT));
                    draw_text_right(
                        hdc,
                        &format!(
                            "Total: {}  |  {} val. · {} sin precio",
                            val.total_formatted(),
                            val.priced_count,
                            val.unpriced_count
                        ),
                        tc.0 + 300,
                        tc.1 + 10,
                        tc.2 - 16,
                        tc.1 + 32,
                    );
                }

                // Live Search Input
                let q = SEARCH_QUERY.lock().unwrap().clone();
                let is_ed = *EDITING_FIELD.lock().unwrap() == Some(2);
                draw_round_box(
                    hdc,
                    lay.search_rect.0,
                    lay.search_rect.1,
                    lay.search_rect.2,
                    lay.search_rect.3,
                    6,
                    C_INPUT,
                    if is_ed { C_JADE } else { C_BORDER },
                );
                // Subtle magnifying glass icon inside search input
                let spen = CreatePen(PS_SOLID, 1, rgb(C_TEXT_FAINT));
                let sbr = CreateSolidBrush(rgb(C_INPUT));
                let osp = SelectObject(hdc, spen);
                let osb = SelectObject(hdc, sbr);
                let _ = Ellipse(hdc, lay.search_rect.0 + 10, lay.search_rect.1 + 10, lay.search_rect.0 + 21, lay.search_rect.1 + 21);
                let _ = MoveToEx(hdc, lay.search_rect.0 + 19, lay.search_rect.1 + 20, None);
                let _ = LineTo(hdc, lay.search_rect.0 + 24, lay.search_rect.1 + 25);
                SelectObject(hdc, osb);
                SelectObject(hdc, osp);
                let _ = DeleteObject(sbr);
                let _ = DeleteObject(spen);

                SelectObject(hdc, font_body);
                let s_disp = if q.is_empty() && !is_ed {
                    crate::i18n::tr("Buscar objetos…").to_string()
                } else if is_ed {
                    format!("{q}|")
                } else {
                    q.clone()
                };
                SetTextColor(hdc, rgb(if q.is_empty() && !is_ed { C_TEXT_FAINT } else { C_TEXT }));
                draw_text_line(hdc, &s_disp, lay.search_rect.0 + 30, lay.search_rect.1, lay.search_rect.2 - 10, lay.search_rect.3);

                // Subtle "Reset hoy" button next to "Valorar todo (públicas)"
                let is_hov_rst = hover == Some(31);
                draw_round_box(
                    hdc,
                    lay.btn_reset_day.0,
                    lay.btn_reset_day.1,
                    lay.btn_reset_day.2,
                    lay.btn_reset_day.3,
                    6,
                    if is_hov_rst { C_ROW_HOV } else { C_INPUT },
                    if is_hov_rst { C_GOLD } else { C_BORDER_SUBTLE },
                );
                SelectObject(hdc, font_small);
                SetTextColor(hdc, rgb(if is_hov_rst { C_TEXT } else { C_TEXT_MUTED }));
                draw_text_centered(
                    hdc,
                    crate::i18n::tr("Reset"),
                    lay.btn_reset_day.0 + 2,
                    lay.btn_reset_day.1,
                    lay.btn_reset_day.2 - 2,
                    lay.btn_reset_day.3,
                );

                // "Valorar Todo" action button inside snapshot card
                let is_hov_all = hover == Some(30);
                draw_round_box(
                    hdc,
                    lay.btn_scan_all.0,
                    lay.btn_scan_all.1,
                    lay.btn_scan_all.2,
                    lay.btn_scan_all.3,
                    6,
                    if is_hov_all { C_GOLD_FILL } else { C_INPUT },
                    if is_hov_all { C_GOLD_BRIGHT } else { C_GOLD },
                );
                SelectObject(hdc, font_small);
                SetTextColor(hdc, rgb(C_GOLD_BRIGHT));
                draw_text_centered(
                    hdc,
                    crate::i18n::tr("Valorar Todo"),
                    lay.btn_scan_all.0 + 4,
                    lay.btn_scan_all.1,
                    lay.btn_scan_all.2 - 4,
                    lay.btn_scan_all.3,
                );

                // Filter & sort items from structured `last_stash` (by tab chip + live search)
                let sort_col = *SORT_COL.lock().unwrap();
                let active_tab_filter = TAB_FILTER.lock().unwrap().clone();
                let q_low = q.trim().to_lowercase();
                let tab_totals = st
                    .last_stash
                    .as_ref()
                    .map(|v| v.tab_totals())
                    .unwrap_or_default();

                // Interactive per-tab filter chips row (y = 334..360)
                let mut chip_rects: Vec<(String, (i32, i32, i32, i32))> = Vec::new();
                let mut cx = tc.0 + 16;
                let cy0 = 334;
                let cy1 = 359;
                if let Some(ref val) = st.last_stash {
                    let all_lbl = format!("Todas ({:.1}d)", val.total_div);
                    let mut defs: Vec<(String, String)> = vec![(String::new(), all_lbl)];
                    for (tname, tdiv, _, _, _) in tab_totals.iter().take(8) {
                        defs.push((tname.clone(), format!("{tname} ({tdiv:.1}d)")));
                    }
                    for (ci, (key, lbl)) in defs.into_iter().enumerate() {
                        let max_chip_w = (138 + lay.extra_w / 6).min(220);
                        let cw_chip = (lbl.chars().count() as i32 * 6 + 20).clamp(58, max_chip_w);
                        if cx + cw_chip > tc.2 - 14 {
                            break;
                        }
                        let rect = (cx, cy0, cx + cw_chip, cy1);
                        let is_sel = active_tab_filter == key;
                        let is_hov = hover == Some(60 + ci);
                        draw_round_box(
                            hdc,
                            rect.0,
                            rect.1,
                            rect.2,
                            rect.3,
                            11,
                            if is_sel { C_JADE_FILL } else if is_hov { C_ROW_HOV } else { C_INPUT },
                            if is_sel { C_JADE } else if is_hov { C_GOLD } else { C_BORDER_SUBTLE },
                        );
                        SelectObject(hdc, font_small);
                        SetTextColor(hdc, rgb(if is_sel { C_JADE_BRIGHT } else { C_TEXT_SOFT }));
                        draw_text_centered(hdc, &lbl, rect.0 + 6, rect.1, rect.2 - 6, rect.3);
                        chip_rects.push((key, rect));
                        cx += cw_chip + 8;
                    }
                }
                *TAB_CHIPS.lock().unwrap() = chip_rects;

                let mut rows: Vec<&crate::stash_api::StashItem> = st
                    .last_stash
                    .as_ref()
                    .map(|v| {
                        v.items
                            .iter()
                            .filter(|it| {
                                (active_tab_filter.is_empty()
                                    || it.stash_name.trim() == active_tab_filter
                                    || (active_tab_filter == "Pública" && it.stash_name.trim().is_empty()))
                                    && (q_low.is_empty() || it.name.to_lowercase().contains(&q_low))
                            })
                            .collect()
                    })
                    .unwrap_or_default();

                match sort_col {
                    SortCol::ValueDesc => rows.sort_by(|a, b| {
                        b.has_price.cmp(&a.has_price).then_with(|| b.total_ex.total_cmp(&a.total_ex))
                    }),
                    SortCol::ValueAsc => rows.sort_by(|a, b| {
                        b.has_price.cmp(&a.has_price).then_with(|| a.total_ex.total_cmp(&b.total_ex))
                    }),
                    SortCol::QtyDesc => rows.sort_by(|a, b| b.stack_size.cmp(&a.stack_size)),
                    SortCol::NameAsc => rows.sort_by(|a, b| a.name.cmp(&b.name)),
                }

                // Capture timestamp + filtered count between search bar and "Valorar todo" button
                SelectObject(hdc, font_small);
                SetTextColor(hdc, rgb(C_TEXT_MUTED));
                let truncated = st.last_stash.as_ref().is_some_and(|v| v.truncated);
                let dt_lbl = st.stash_history.last().map(|last| last.date_time_label());
                let cap_meta = crate::i18n::format_rows_meta(dt_lbl.as_deref(), rows.len(), truncated);
                draw_text_right(
                    hdc,
                    &cap_meta,
                    lay.search_rect.2 + 12,
                    lay.search_rect.1,
                    lay.btn_reset_day.0 - 12,
                    lay.search_rect.3,
                );

                // Column headers
                SelectObject(hdc, font_small);
                SetTextColor(hdc, rgb(if sort_col == SortCol::NameAsc { C_GOLD_BRIGHT } else { C_TEXT_MUTED }));
                draw_text_line(hdc, crate::i18n::tr("Objeto"), lay.sort_name_rect.0 + 10, 368, lay.name_x1, 392);
                SetTextColor(hdc, rgb(C_TEXT_MUTED));
                draw_text_line(hdc, crate::i18n::tr("Origen"), lay.orig_x0, 368, lay.orig_x1, 392);
                SetTextColor(hdc, rgb(if sort_col == SortCol::QtyDesc { C_GOLD_BRIGHT } else { C_TEXT_MUTED }));
                draw_text_right(hdc, crate::i18n::tr("Cant."), lay.sort_qty_rect.0, 368, lay.sort_qty_rect.2, 392);
                SetTextColor(hdc, rgb(C_TEXT_MUTED));
                draw_text_right(hdc, crate::i18n::tr("Unitario"), lay.unit_x0, 368, lay.unit_x1, 392);
                SetTextColor(
                    hdc,
                    rgb(if matches!(sort_col, SortCol::ValueDesc | SortCol::ValueAsc) {
                        C_GOLD_BRIGHT
                    } else {
                        C_TEXT_MUTED
                    }),
                );
                let val_hdr = if sort_col == SortCol::ValueAsc {
                    crate::i18n::tr("Valor total ▲")
                } else {
                    crate::i18n::tr("Valor total ▼")
                };
                draw_text_right(hdc, val_hdr, lay.sort_val_rect.0, 368, tc.2 - 26, 392);
                draw_hline(hdc, tc.0 + 12, tc.2 - 14, 394, C_BORDER_SUBTLE, 1);

                // Rows
                let max_s = rows.len().saturating_sub(lay.table_visible);
                let scroll = (*MAIN_SCROLL.lock().unwrap()).min(max_s);
                *MAIN_SCROLL.lock().unwrap() = scroll;
                let end = (scroll + lay.table_visible).min(rows.len());

                let mut ry = 398;
                for (i, item) in rows[scroll..end].iter().enumerate() {
                    if i % 2 == 1 {
                        fill_rect_rgb(hdc, tc.0 + 10, ry, tc.2 - 22, ry + 26, C_ROW_ALT);
                    }
                    // Tiny colored dot indicating priced/unique/unpriced
                    let dot_col = if !item.has_price {
                        C_TEXT_FAINT
                    } else if item.rarity.eq_ignore_ascii_case("unique") {
                        (188, 122, 72)
                    } else if item.total_div >= 0.5 {
                        C_GOLD
                    } else {
                        C_JADE
                    };
                    draw_round_box(hdc, tc.0 + 18, ry + 9, tc.0 + 25, ry + 16, 4, dot_col, dot_col);

                    SelectObject(hdc, font_body);
                    SetTextColor(hdc, rgb(if item.has_price { C_TEXT } else { C_TEXT_MUTED }));
                    draw_text_line(hdc, &item.name, tc.0 + 34, ry, lay.name_x1, ry + 26);

                    SelectObject(hdc, font_small);
                    SetTextColor(hdc, rgb(C_TEXT_MUTED));
                    draw_text_line(hdc, &item.stash_name, lay.orig_x0, ry, lay.orig_x1, ry + 26);

                    SetTextColor(hdc, rgb(C_TEXT_SOFT));
                    draw_text_right(hdc, &format!("{}", item.stack_size), lay.qty_x0, ry, lay.qty_x1, ry + 26);

                    if item.has_price {
                        let unit_ex = item.total_ex / item.stack_size.max(1) as f64;
                        SetTextColor(hdc, rgb(C_TEXT_MUTED));
                        draw_text_right(hdc, &format!("{unit_ex:.1} ex"), lay.unit_x0, ry, lay.unit_x1, ry + 26);

                        SelectObject(hdc, font_bold);
                        SetTextColor(hdc, rgb(if item.total_div >= 0.5 { C_GOLD_BRIGHT } else { C_JADE_BRIGHT }));
                        draw_text_right(
                            hdc,
                            &format_div_ex_cha(item.total_div, item.total_ex, item.total_cha),
                            lay.val_x0,
                            ry,
                            tc.2 - 26,
                            ry + 26,
                        );
                    } else {
                        SetTextColor(hdc, rgb(C_TEXT_FAINT));
                        let tag = if item.rarity.eq_ignore_ascii_case("rare") { "Raro" } else { "Sin precio" };
                        draw_text_right(hdc, tag, lay.val_x0, ry, tc.2 - 26, ry + 26);
                    }
                    ry += 26;
                }

                if rows.is_empty() {
                    SelectObject(hdc, font_body);
                    SetTextColor(hdc, rgb(C_TEXT_MUTED));
                    let msg = if st.last_stash.is_none() {
                        crate::i18n::tr("Pulsa Valorar alijo (F7) para tu pestaña actual o Valorar todo (públicas) para un balance global.")
                    } else {
                        crate::i18n::tr("Ningún objeto coincide con el filtro actual.")
                    };
                    draw_text_centered(hdc, msg, tc.0 + 20, 420, tc.2 - 20, 500);
                }

                draw_scrollbar(hdc, tc.2 - 16, 400, tc.3 - 10, rows.len(), lay.table_visible, scroll, C_JADE);
            }
            ActiveView::Home => {
                // Overview dashboard: 3 KPI cards + Recent activity
                let (day_div, _, _, day_cnt) = st.daily_balance.totals();
                let kpi_val = if day_cnt > 0 || day_div > 0.0 {
                    format!("{day_div:.2} div")
                } else {
                    st.last_stash
                        .as_ref()
                        .map(|v| format!("{:.2} div", v.total_div))
                        .unwrap_or_else(|| "—".into())
                };
                let kpis = [
                    (crate::i18n::tr("Balance del día"), kpi_val, C_JADE_BRIGHT),
                    (crate::i18n::tr("Catálogo poe.ninja"), crate::i18n::format_items_count(st.stash_item_count), C_GOLD_BRIGHT),
                    (crate::i18n::tr("Runeshape OCR"), crate::i18n::format_items_count(st.item_count), C_CYAN_BRIGHT),
                ];
                let kw = ((lay.rx - (SIDEBAR_W + 24) - 36) / 3).max(252);
                for (i, (label, val, col)) in kpis.iter().enumerate() {
                    let x0 = SIDEBAR_W + 24 + (i as i32) * (kw + 18);
                    draw_round_box(hdc, x0, 82, x0 + kw, 174, 9, C_CARD, C_BORDER_SUBTLE);
                    draw_round_box(hdc, x0, 82, x0 + 5, 174, 3, *col, *col);
                    SelectObject(hdc, font_small);
                    SetTextColor(hdc, rgb(C_TEXT_MUTED));
                    draw_text_line(hdc, label, x0 + 18, 96, x0 + kw - 14, 116);
                    SelectObject(hdc, font_kpi);
                    SetTextColor(hdc, rgb(*col));
                    draw_text_line(hdc, val, x0 + 18, 120, x0 + kw - 14, 160);
                }

                // League & Rates Card
                draw_round_box(hdc, SIDEBAR_W + 24, 190, lay.rx, 250, 9, C_CARD, C_BORDER_SUBTLE);
                SelectObject(hdc, font_bold);
                SetTextColor(hdc, rgb(C_TEXT));
                draw_text_line(hdc, &crate::i18n::format_active_league(&st.league), SIDEBAR_W + 42, 202, 700, 224);
                SelectObject(hdc, font_body);
                SetTextColor(hdc, rgb(C_GOLD_BRIGHT));
                draw_text_right(hdc, &st.rates_text, 700, 202, lay.rx - 18, 224);
                SelectObject(hdc, font_small);
                SetTextColor(hdc, rgb(C_TEXT_MUTED));
                draw_text_line(hdc, &crate::i18n::format_last_updated(&st.last_updated), SIDEBAR_W + 42, 224, lay.rx - 18, 242);

                // Activity log
                draw_round_box(hdc, SIDEBAR_W + 24, 266, lay.rx, ch - 34, 9, C_CARD, C_BORDER_SUBTLE);
                SelectObject(hdc, font_h2);
                SetTextColor(hdc, rgb(C_GOLD_BRIGHT));
                draw_text_line(hdc, crate::i18n::tr("Actividad reciente"), SIDEBAR_W + 40, 280, lay.rx - 18, 304);
                draw_hline(hdc, SIDEBAR_W + 40, lay.rx - 16, 308, C_BORDER_SUBTLE, 1);
                SelectObject(hdc, font_body);
                let mut ly = 320;
                for log in st.logs.iter().rev() {
                    if ly + 22 > ch - 46 {
                        break;
                    }
                    SetTextColor(hdc, rgb(C_TEXT_SOFT));
                    draw_text_line(hdc, log, SIDEBAR_W + 40, ly, lay.rx - 18, ly + 20);
                    ly += 22;
                }
            }
            ActiveView::Runes => {
                draw_round_box(hdc, SIDEBAR_W + 24, 82, lay.rx, ch - 34, 9, C_CARD, C_BORDER_SUBTLE);
                SelectObject(hdc, font_h2);
                SetTextColor(hdc, rgb(C_CYAN_BRIGHT));
                draw_text_line(hdc, crate::i18n::tr("Último escaneo · Runeshape Combinations"), SIDEBAR_W + 42, 96, lay.rx - 18, 120);
                draw_hline(hdc, SIDEBAR_W + 42, lay.rx - 18, 124, C_BORDER_SUBTLE, 1);
                let mut y = 138;
                if st.last_rows.is_empty() {
                    SelectObject(hdc, font_body);
                    SetTextColor(hdc, rgb(C_TEXT_MUTED));
                    draw_text_line(hdc, crate::i18n::tr("Abre Runeshape Combinations en PoE 2 y pulsa F7."), SIDEBAR_W + 42, y, lay.rx - 18, y + 24);
                } else {
                    for line in st.last_rows.iter().take(16) {
                        let is_best = line.contains("[BEST]");
                        if is_best {
                            draw_round_box(hdc, SIDEBAR_W + 42, y + 2, SIDEBAR_W + 88, y + 22, 4, C_CYAN_FILL, C_CYAN);
                            SelectObject(hdc, font_small);
                            SetTextColor(hdc, rgb(C_CYAN_BRIGHT));
                            draw_text_centered(hdc, "BEST", SIDEBAR_W + 42, y + 2, SIDEBAR_W + 88, y + 22);
                            SelectObject(hdc, font_bold);
                            SetTextColor(hdc, rgb(C_TEXT));
                            draw_text_line(hdc, &line.replace("[BEST]", "").trim().to_string(), SIDEBAR_W + 98, y, lay.rx - 18, y + 24);
                        } else {
                            SelectObject(hdc, font_body);
                            SetTextColor(hdc, rgb(C_TEXT_SOFT));
                            draw_text_line(hdc, line, SIDEBAR_W + 42, y, lay.rx - 18, y + 24);
                        }
                        y += 28;
                    }
                }
            }
            ActiveView::Temple => {
                draw_round_box(hdc, SIDEBAR_W + 24, 82, lay.rx, ch - 34, 9, C_CARD, C_BORDER_SUBTLE);
                let list = crate::temple_guide::TEMPLE_GUIDE;
                let total = list.len();
                let scroll = (*LIST_SCROLL.lock().unwrap()).min(total.saturating_sub(lay.guide_visible));
                let end = (scroll + lay.guide_visible).min(total);
                SelectObject(hdc, font_h2);
                SetTextColor(hdc, rgb(C_CYAN_BRIGHT));
                draw_text_line(hdc, crate::i18n::tr("Guía del Templo Vaal (Alva / Atziri / Sinergias)"), SIDEBAR_W + 42, 96, lay.rx - 248, 120);
                SelectObject(hdc, font_small);
                SetTextColor(hdc, rgb(C_TEXT_MUTED));
                draw_text_right(hdc, &crate::i18n::format_scroll_range(scroll + 1, end, total), lay.rx - 248, 96, lay.rx - 26, 120);
                draw_hline(hdc, SIDEBAR_W + 42, lay.rx - 18, 124, C_BORDER_SUBTLE, 1);

                let mut y = 138;
                for item in &list[scroll..end] {
                    let (tbg, ttx) = match item.tag {
                        "ATZIRI" => (C_GOLD_FILL, C_GOLD_BRIGHT),
                        "REGLA" => (C_CYAN_FILL, C_CYAN_BRIGHT),
                        _ => (C_JADE_FILL, C_JADE_BRIGHT),
                    };
                    draw_round_box(hdc, SIDEBAR_W + 42, y + 4, SIDEBAR_W + 102, y + 26, 5, tbg, ttx);
                    SelectObject(hdc, font_small);
                    SetTextColor(hdc, rgb(ttx));
                    draw_text_centered(hdc, item.tag, SIDEBAR_W + 44, y + 4, SIDEBAR_W + 100, y + 26);

                    SelectObject(hdc, font_bold);
                    SetTextColor(hdc, rgb(C_TEXT));
                    draw_text_line(hdc, item.title, SIDEBAR_W + 114, y, lay.rx - 32, y + 22);
                    SelectObject(hdc, font_small);
                    SetTextColor(hdc, rgb(C_TEXT_MUTED));
                    draw_text_line(hdc, item.detail, SIDEBAR_W + 114, y + 22, lay.rx - 32, y + 42);
                    y += 58;
                }
                draw_scrollbar(hdc, lay.rx - 18, 138, ch - 46, total, lay.guide_visible, scroll, C_CYAN);
            }
            ActiveView::Ritual => {
                draw_round_box(hdc, SIDEBAR_W + 24, 82, lay.rx, ch - 34, 9, C_CARD, C_BORDER_SUBTLE);
                SelectObject(hdc, font_h2);
                SetTextColor(hdc, rgb(C_GOLD_BRIGHT));
                draw_text_line(hdc, crate::i18n::tr("Último escaneo · Ritual Favours (Omens)"), SIDEBAR_W + 42, 96, lay.rx - 18, 120);
                draw_hline(hdc, SIDEBAR_W + 42, lay.rx - 18, 124, C_BORDER_SUBTLE, 1);
                let mut y = 138;
                if st.last_rows.is_empty() {
                    SelectObject(hdc, font_body);
                    SetTextColor(hdc, rgb(C_TEXT_MUTED));
                    draw_text_line(hdc, crate::i18n::tr("Abre Favours en Ritual (PoE 2) y pulsa F7 para valorar los Omens."), SIDEBAR_W + 42, y, lay.rx - 18, y + 24);
                } else {
                    for line in st.last_rows.iter().take(16) {
                        let is_best = line.contains("[BEST]");
                        if is_best {
                            draw_round_box(hdc, SIDEBAR_W + 42, y + 2, SIDEBAR_W + 88, y + 22, 4, C_GOLD_FILL, C_GOLD);
                            SelectObject(hdc, font_small);
                            SetTextColor(hdc, rgb(C_GOLD_BRIGHT));
                            draw_text_centered(hdc, "BEST", SIDEBAR_W + 42, y + 2, SIDEBAR_W + 88, y + 22);
                            SelectObject(hdc, font_bold);
                            SetTextColor(hdc, rgb(C_TEXT));
                            draw_text_line(hdc, &line.replace("[BEST]", "").trim().to_string(), SIDEBAR_W + 98, y, lay.rx - 18, y + 24);
                        } else {
                            SelectObject(hdc, font_body);
                            SetTextColor(hdc, rgb(C_TEXT_SOFT));
                            draw_text_line(hdc, line, SIDEBAR_W + 42, y, lay.rx - 18, y + 24);
                        }
                        y += 28;
                    }
                }
            }
            ActiveView::Rumours => {
                draw_round_box(hdc, SIDEBAR_W + 24, 82, lay.rx, ch - 34, 9, C_CARD, C_BORDER_SUBTLE);
                let list = crate::rumours::EXPEDITION_RUMOURS;
                let total = list.len();
                let scroll = (*LIST_SCROLL.lock().unwrap()).min(total.saturating_sub(lay.guide_visible));
                let end = (scroll + lay.guide_visible).min(total);
                SelectObject(hdc, font_h2);
                SetTextColor(hdc, rgb(C_GOLD_BRIGHT));
                draw_text_line(hdc, crate::i18n::tr("Rumores Expedition 1.0 (mejor a peor)"), SIDEBAR_W + 42, 96, lay.rx - 248, 120);
                SelectObject(hdc, font_small);
                SetTextColor(hdc, rgb(C_TEXT_MUTED));
                draw_text_right(hdc, &crate::i18n::format_scroll_range(scroll + 1, end, total), lay.rx - 248, 96, lay.rx - 26, 120);
                draw_hline(hdc, SIDEBAR_W + 42, lay.rx - 18, 124, C_BORDER_SUBTLE, 1);

                let mut y = 138;
                for item in &list[scroll..end] {
                    let (tbg, ttx) = match item.tier {
                        "S+" | "S" => (C_GOLD_FILL, C_GOLD_BRIGHT),
                        "A" => (C_JADE_FILL, C_JADE_BRIGHT),
                        "B" => (C_CYAN_FILL, C_CYAN_BRIGHT),
                        _ => ((34, 33, 30), C_TEXT_MUTED),
                    };
                    draw_round_box(hdc, SIDEBAR_W + 42, y + 4, SIDEBAR_W + 80, y + 26, 5, tbg, ttx);
                    SelectObject(hdc, font_bold);
                    SetTextColor(hdc, rgb(ttx));
                    draw_text_centered(hdc, item.tier, SIDEBAR_W + 44, y + 4, SIDEBAR_W + 78, y + 26);

                    SetTextColor(hdc, rgb(C_TEXT));
                    draw_text_line(hdc, &format!("\"{}\"  —  {}", item.rumour, item.zone), SIDEBAR_W + 92, y, lay.rx - 32, y + 22);
                    SelectObject(hdc, font_small);
                    SetTextColor(hdc, rgb(C_TEXT_MUTED));
                    draw_text_line(hdc, item.summary, SIDEBAR_W + 92, y + 22, lay.rx - 32, y + 42);
                    y += 58;
                }
                draw_scrollbar(hdc, lay.rx - 18, 138, ch - 46, total, lay.guide_visible, scroll, C_GOLD);
            }
            ActiveView::Settings => {
                let (account_val, tab_val, poesessid_val) = GUI_SHARED
                    .lock()
                    .ok()
                    .and_then(|g| g.as_ref().and_then(|s| s.config.lock().ok().map(|c| (c.account_name.clone(), c.excluded_stash_tabs.clone(), c.poesessid.clone()))))
                    .unwrap_or_default();
                let editing_field = *EDITING_FIELD.lock().unwrap();
                let capturing_slot = *CAPTURING_SLOT.lock().unwrap();

                // Hotkeys card
                draw_round_box(hdc, SIDEBAR_W + 24, 72, lay.rx, 260, 9, C_CARD, C_BORDER_SUBTLE);
                SelectObject(hdc, font_h2);
                SetTextColor(hdc, rgb(C_GOLD_BRIGHT));
                draw_text_line(hdc, crate::i18n::tr("Atajos de teclado o mando (Ctrl+D siempre activo en cualquier pestaña)"), SIDEBAR_W + 44, 80, 980, 100);
                draw_hline(hdc, SIDEBAR_W + 44, 988, 104, C_BORDER_SUBTLE, 1);

                for (slot, (title, key_str)) in [
                    (crate::i18n::tr("Escanear / valorar (modo activo)"), &hk.scan),
                    (crate::i18n::tr("Actualizar precios (poe.ninja)"), &hk.refresh),
                    (crate::i18n::tr("Buscar actualización (GitHub)"), &hk.update),
                    (crate::i18n::tr("Price Check de objeto (global)"), &hk.price_check),
                    (crate::i18n::tr("Ir al Hideout (/hideout)"), &hk.hideout),
                ]
                .iter()
                .enumerate()
                {
                    let (bl, bt, br, bb) = HOTKEY_CHANGE_RECTS[slot];
                    SelectObject(hdc, font_body);
                    SetTextColor(hdc, rgb(C_TEXT));
                    draw_text_line(hdc, title, SIDEBAR_W + 44, bt, 480, bb);

                    draw_round_box(hdc, 486, bt + 1, 600, bb - 1, 6, C_INPUT, C_BORDER);
                    SelectObject(hdc, font_bold);
                    SetTextColor(hdc, rgb(C_GOLD_BRIGHT));
                    draw_text_centered(hdc, key_str, 490, bt + 1, 596, bb - 1);

                    let is_cap = capturing_slot == Some(slot);
                    let is_hov = hover == Some(10 + slot);
                    draw_round_box(
                        hdc,
                        bl,
                        bt,
                        br,
                        bb,
                        7,
                        if is_cap { C_GOLD_FILL } else if is_hov { C_ROW_HOV } else { C_INPUT },
                        if is_cap || is_hov { C_GOLD } else { C_BORDER },
                    );
                    SetTextColor(hdc, rgb(if is_cap { C_GOLD_BRIGHT } else { C_TEXT_SOFT }));
                    draw_text_centered(hdc, if is_cap { crate::i18n::tr("Pulsa tecla… (Esc)") } else { crate::i18n::tr("Cambiar tecla") }, bl + 4, bt, br - 4, bb);
                }

                let (rl, rt, rr, rb) = HOTKEY_RESET_RECT;
                draw_round_box(hdc, rl, rt, rr, rb, 7, if hover == Some(20) { C_GOLD_FILL } else { C_INPUT }, if hover == Some(20) { C_GOLD } else { C_BORDER });
                SelectObject(hdc, font_small);
                SetTextColor(hdc, rgb(if hover == Some(20) { C_GOLD_BRIGHT } else { C_TEXT_SOFT }));
                draw_text_centered(hdc, crate::i18n::tr("Reset teclas"), rl + 4, rt, rr - 4, rb);

                // Account, excluded tabs & POESESSID card
                draw_round_box(hdc, SIDEBAR_W + 24, 268, lay.rx, 438, 9, C_CARD, C_BORDER_SUBTLE);
                SelectObject(hdc, font_h2);
                SetTextColor(hdc, rgb(C_JADE_BRIGHT));
                draw_text_line(hdc, crate::i18n::tr("Cuenta y pestañas excluidas (Trade 2)"), SIDEBAR_W + 44, 276, 720, 296);
                SetTextColor(hdc, rgb(C_GOLD_BRIGHT));
                draw_text_line(hdc, crate::i18n::tr("Actualizar"), 736, 276, 988, 296);

                for (id, rect, lbl) in [
                    (1usize, BTN_REFRESH, crate::i18n::format_update_prices(&hk.refresh)),
                    (2usize, BTN_UPDATE, crate::i18n::format_update_app(&hk.update)),
                    (94usize, BTN_OPEN_TRADE, crate::i18n::tr("Abrir PoE Trade ↗").to_string()),
                ] {
                    let is_hov = hover == Some(id);
                    draw_round_box(
                        hdc,
                        rect.0,
                        rect.1,
                        rect.2,
                        rect.3,
                        7,
                        if is_hov { C_GOLD_FILL } else { C_INPUT },
                        if is_hov { C_GOLD } else { C_BORDER },
                    );
                    SelectObject(hdc, font_small);
                    SetTextColor(hdc, rgb(if is_hov { C_GOLD_BRIGHT } else { C_TEXT_SOFT }));
                    draw_text_centered(hdc, &lbl, rect.0 + 4, rect.1, rect.2 - 4, rect.3);
                }

                let masked_sid = if poesessid_val.is_empty() {
                    String::new()
                } else {
                    let tail: String = poesessid_val
                        .chars()
                        .rev()
                        .take(4)
                        .collect::<String>()
                        .chars()
                        .rev()
                        .collect();
                    format!("••••••••••••{tail}")
                };
                for (f_idx, label, rect, val, masked_val, placeholder) in [
                    (0usize, crate::i18n::tr("Cuenta PoE 2"), FIELD_ACCOUNT_RECT, &account_val, None, crate::i18n::tr("Ej: TuCuenta#1234")),
                    (1usize, crate::i18n::tr("Excluir en Valorar todo"), FIELD_TAB_RECT, &tab_val, None, crate::i18n::tr("Ej: uniques, únicos, 4")),
                    (3usize, crate::i18n::tr("POESESSID (Trade 2)"), FIELD_POESESSID_RECT, &poesessid_val, Some(&masked_sid), crate::i18n::tr("Pega tu cookie POESESSID (Ctrl+V)")),
                ] {
                    SelectObject(hdc, font_body);
                    SetTextColor(hdc, rgb(C_TEXT));
                    draw_text_line(hdc, label, SIDEBAR_W + 44, rect.1, rect.0 - 10, rect.3);
                    let is_ed = editing_field == Some(f_idx);
                    draw_round_box(
                        hdc,
                        rect.0,
                        rect.1,
                        rect.2,
                        rect.3,
                        6,
                        if is_ed { C_JADE_FILL } else { C_INPUT },
                        if is_ed { C_JADE } else if hover == Some(40 + f_idx) { C_GOLD } else { C_BORDER },
                    );
                    let disp = if val.is_empty() && !is_ed {
                        placeholder.to_string()
                    } else if is_ed {
                        format!("{val}|")
                    } else if let Some(m) = masked_val {
                        m.clone()
                    } else {
                        val.clone()
                    };
                    SetTextColor(hdc, rgb(if val.is_empty() && !is_ed { C_TEXT_FAINT } else if is_ed { C_JADE_BRIGHT } else { C_TEXT }));
                    draw_text_line(hdc, &disp, rect.0 + 12, rect.1, rect.2 - 12, rect.3);
                }

                SelectObject(hdc, font_small);
                SetTextColor(hdc, rgb(C_TEXT_MUTED));
                draw_text_line(hdc, crate::i18n::tr("Separa por coma las pestañas que 'Valorar todo' ignorará (por defecto: únicos). Se guarda en config.json."), SIDEBAR_W + 44, 410, 980, 430);

                // Theme & Typography card
                draw_round_box(hdc, SIDEBAR_W + 24, 446, lay.rx, 608, 9, C_CARD, C_BORDER_SUBTLE);
                SelectObject(hdc, font_h2);
                SetTextColor(hdc, rgb(C_CYAN_BRIGHT));
                draw_text_line(hdc, crate::i18n::tr("Tema visual, divisas y tipografía"), SIDEBAR_W + 44, 454, 980, 474);

                let active_theme = crate::theme::active_theme_id();
                for (btn_id, tid, rect, title, subtitle, sw1, sw2, sw3) in [
                    (
                        92usize,
                        crate::theme::ThemeId::ExileOracle,
                        BTN_THEME_ORACLE,
                        "ExileOracle",
                        "Reliquia Vaal",
                        crate::theme::PALETTE_EXILE_ORACLE.bg,
                        crate::theme::PALETTE_EXILE_ORACLE.gold,
                        crate::theme::PALETTE_EXILE_ORACLE.cyan,
                    ),
                    (
                        80usize,
                        crate::theme::ThemeId::Obsidian,
                        BTN_THEME_OBSIDIAN,
                        "Obsidiana",
                        "Clásico",
                        crate::theme::PALETTE_OBSIDIAN.bg,
                        crate::theme::PALETTE_OBSIDIAN.gold,
                        crate::theme::PALETTE_OBSIDIAN.cyan,
                    ),
                    (
                        81usize,
                        crate::theme::ThemeId::Sakura,
                        BTN_THEME_SAKURA,
                        "Sakura",
                        "Rosa y lila",
                        crate::theme::PALETTE_SAKURA.bg,
                        crate::theme::PALETTE_SAKURA.gold,
                        crate::theme::PALETTE_SAKURA.cyan,
                    ),
                    (
                        89usize,
                        crate::theme::ThemeId::Ember,
                        BTN_THEME_EMBER,
                        "Naranja",
                        "Negro y ámbar",
                        crate::theme::PALETTE_EMBER.bg,
                        crate::theme::PALETTE_EMBER.gold,
                        crate::theme::PALETTE_EMBER.cyan,
                    ),
                    (
                        90usize,
                        crate::theme::ThemeId::CyberNeon,
                        BTN_THEME_CYBER,
                        "Cyber Neón",
                        "Lima, rosa, azul",
                        crate::theme::PALETTE_CYBER_NEON.bg,
                        crate::theme::PALETTE_CYBER_NEON.gold,
                        crate::theme::PALETTE_CYBER_NEON.jade,
                    ),
                    (
                        95usize,
                        crate::theme::ThemeId::BentoMesh,
                        BTN_THEME_BENTO,
                        "Bento Glass",
                        "Naranja, magenta, púrpura",
                        crate::theme::PALETTE_BENTO_MESH.gold,
                        crate::theme::PALETTE_BENTO_MESH.cyan,
                        crate::theme::PALETTE_BENTO_MESH.jade,
                    ),
                ] {
                    let is_sel = active_theme == tid;
                    let is_hov = hover == Some(btn_id);
                    draw_round_box(
                        hdc,
                        rect.0,
                        rect.1,
                        rect.2,
                        rect.3,
                        8,
                        if is_sel { C_GOLD_FILL } else if is_hov { C_ROW_HOV } else { C_INPUT },
                        if is_sel { C_GOLD } else if is_hov { C_CYAN } else { C_BORDER },
                    );
                    for (si, sw) in [sw1, sw2, sw3].iter().enumerate() {
                        let sx = (rect.0 + rect.2) / 2 - 20 + si as i32 * 15;
                        let sy = rect.1 + 27;
                        draw_round_box(hdc, sx, sy, sx + 10, sy + 10, 5, *sw, C_BORDER);
                    }
                    SelectObject(hdc, font_bold);
                    SetTextColor(hdc, rgb(if is_sel { C_GOLD_BRIGHT } else { C_TEXT }));
                    draw_text_centered(hdc, title, rect.0 + 4, rect.1 + 4, rect.2 - 4, rect.1 + 23);
                    let _ = subtitle;
                }

                // Currency format selector dropdown pill
                let cur_fmt = crate::theme::active_currency_format();
                let is_hov_cf = hover == Some(88);
                draw_round_box(
                    hdc,
                    BTN_CURRENCY_FMT.0,
                    BTN_CURRENCY_FMT.1,
                    BTN_CURRENCY_FMT.2,
                    BTN_CURRENCY_FMT.3,
                    8,
                    if is_hov_cf { C_ROW_HOV } else { C_INPUT },
                    if is_hov_cf { C_GOLD } else { C_CYAN },
                );
                SelectObject(hdc, font_small);
                SetTextColor(hdc, rgb(C_TEXT_MUTED));
                draw_text_line(hdc, crate::i18n::tr("Divisas ▾"), BTN_CURRENCY_FMT.0 + 8, BTN_CURRENCY_FMT.1 + 3, BTN_CURRENCY_FMT.2 - 6, BTN_CURRENCY_FMT.1 + 20);
                SelectObject(hdc, font_bold);
                SetTextColor(hdc, rgb(C_CYAN_BRIGHT));
                draw_text_line(hdc, cur_fmt.ui_label(), BTN_CURRENCY_FMT.0 + 8, BTN_CURRENCY_FMT.1 + 21, BTN_CURRENCY_FMT.2 - 6, BTN_CURRENCY_FMT.3 - 3);

                // Language selector pill
                let cur_lang = crate::i18n::active_lang();
                let is_hov_lg = hover == Some(93);
                draw_round_box(
                    hdc,
                    BTN_LANGUAGE.0,
                    BTN_LANGUAGE.1,
                    BTN_LANGUAGE.2,
                    BTN_LANGUAGE.3,
                    8,
                    if is_hov_lg { C_ROW_HOV } else { C_INPUT },
                    if is_hov_lg { C_GOLD } else { C_BORDER },
                );
                SelectObject(hdc, font_small);
                SetTextColor(hdc, rgb(C_TEXT_MUTED));
                draw_text_line(hdc, crate::i18n::tr("Idioma ▾"), BTN_LANGUAGE.0 + 8, BTN_LANGUAGE.1 + 3, BTN_LANGUAGE.2 - 6, BTN_LANGUAGE.1 + 20);
                SelectObject(hdc, font_bold);
                SetTextColor(hdc, rgb(C_GOLD_BRIGHT));
                draw_text_line(hdc, cur_lang.display_name(), BTN_LANGUAGE.0 + 8, BTN_LANGUAGE.1 + 21, BTN_LANGUAGE.2 - 6, BTN_LANGUAGE.3 - 3);

                // Typography row labels
                let cur_fam = crate::theme::active_font_family();
                let cur_bold = crate::theme::active_font_bold();
                let cur_delta = crate::theme::active_font_delta();
                SelectObject(hdc, font_small);
                SetTextColor(hdc, rgb(C_TEXT_MUTED));
                draw_text_line(hdc, crate::i18n::tr("Fuente"), 236, 534, 400, 554);
                draw_text_line(hdc, crate::i18n::tr("Estilo"), 634, 534, 740, 554);
                let pct = 100 + cur_delta * 7;
                draw_text_line(hdc, &crate::i18n::format_size_pct(pct), 760, 534, 988, 554);

                // Font family buttons
                for (fi, &fam) in crate::theme::FONT_FAMILIES.iter().enumerate() {
                    let r = FONT_FAMILY_RECTS[fi];
                    let is_sel = cur_fam.eq_ignore_ascii_case(fam);
                    let hit_id = if fi == 4 { 91 } else { 82 + fi };
                    let is_hov = hover == Some(hit_id);
                    draw_round_box(
                        hdc,
                        r.0,
                        r.1,
                        r.2,
                        r.3,
                        6,
                        if is_sel { C_CYAN_FILL } else if is_hov { C_ROW_HOV } else { C_INPUT },
                        if is_sel { C_CYAN } else if is_hov { C_GOLD } else { C_BORDER },
                    );
                    SelectObject(hdc, font_small);
                    SetTextColor(hdc, rgb(if is_sel { C_CYAN_BRIGHT } else { C_TEXT_SOFT }));
                    draw_text_centered(
                        hdc,
                        crate::theme::font_display_name(fam),
                        r.0 + 2,
                        r.1,
                        r.2 - 2,
                        r.3,
                    );
                }

                // Bold toggle pill
                let is_hov_b = hover == Some(86);
                draw_round_box(
                    hdc,
                    BTN_FONT_BOLD.0,
                    BTN_FONT_BOLD.1,
                    BTN_FONT_BOLD.2,
                    BTN_FONT_BOLD.3,
                    6,
                    if cur_bold { C_GOLD_FILL } else if is_hov_b { C_ROW_HOV } else { C_INPUT },
                    if cur_bold { C_GOLD } else if is_hov_b { C_CYAN } else { C_BORDER },
                );
                SelectObject(hdc, font_bold);
                SetTextColor(hdc, rgb(if cur_bold { C_GOLD_BRIGHT } else { C_TEXT_SOFT }));
                draw_text_centered(
                    hdc,
                    crate::i18n::tr(if cur_bold { "Negrita: ON" } else { "Negrita: OFF" }),
                    BTN_FONT_BOLD.0 + 4,
                    BTN_FONT_BOLD.1,
                    BTN_FONT_BOLD.2 - 4,
                    BTN_FONT_BOLD.3,
                );

                // Font size slider (-2..=+4)
                let track_l = FONT_SLIDER_RECT.0 + 8;
                let track_r = FONT_SLIDER_RECT.2 - 8;
                let track_y = (FONT_SLIDER_RECT.1 + FONT_SLIDER_RECT.3) / 2;
                let ratio = ((cur_delta + 2) as f32 / 6.0).clamp(0.0, 1.0);
                let thumb_x = track_l + ((track_r - track_l) as f32 * ratio).round() as i32;
                draw_round_box(hdc, track_l, track_y - 3, track_r, track_y + 3, 3, C_INPUT, C_BORDER_SUBTLE);
                draw_round_box(hdc, track_l, track_y - 3, thumb_x.max(track_l + 4), track_y + 3, 3, C_GOLD, C_GOLD);
                if crate::theme::is_exile_oracle_style() {
                    crate::vaal_ui::draw_vaal_diamond(hdc, thumb_x, track_y, 7, C_GOLD_BRIGHT, C_GOLD);
                } else {
                    draw_round_box(hdc, thumb_x - 7, track_y - 7, thumb_x + 7, track_y + 7, 7, C_GOLD_BRIGHT, C_GOLD);
                }
            }
        }
    }

    // Quiet bottom status footer
    draw_hline(hdc, SIDEBAR_W + 1, cw, ch - 28, C_BORDER_SUBTLE, 1);
    SelectObject(hdc, font_small);
    SetTextColor(hdc, rgb(C_TEXT_FAINT));
    draw_text_line(hdc, crate::i18n::tr("PoE 2 en Ventana sin bordes"), SIDEBAR_W + 24, ch - 26, 520, ch - 2);
    draw_text_right(hdc, crate::i18n::tr("Ctrl+Shift+Q salir  |  ExileOracle"), 520, ch - 26, cw - 20, ch - 2);

    // Reset confirmation modal with 10-second countdown
    if let Some(started) = *RESET_CONFIRM_AT.lock().unwrap() {
        let elapsed = started.elapsed().as_secs();
        let rem = RESET_COUNTDOWN_SECS.saturating_sub(elapsed);
        let ready = rem == 0;
        let (modal, btn_confirm, btn_cancel) = lay.reset_modal_rects();

        draw_round_box(hdc, modal.0, modal.1, modal.2, modal.3, 12, C_SIDEBAR, C_RED);
        SelectObject(hdc, font_h2);
        SetTextColor(hdc, rgb(C_RED));
        draw_text_centered(
            hdc,
            crate::i18n::tr("Esto borrará todo el progreso"),
            modal.0 + 18,
            modal.1 + 24,
            modal.2 - 18,
            modal.1 + 54,
        );

        SelectObject(hdc, font_body);
        SetTextColor(hdc, rgb(if ready { C_GOLD_BRIGHT } else { C_TEXT_MUTED }));
        let sub_msg = if ready {
            "Confirmación habilitada.".to_string()
        } else {
            format!("Podrás borrar en {rem}s…")
        };
        draw_text_centered(hdc, &sub_msg, modal.0 + 18, modal.1 + 60, modal.2 - 18, modal.1 + 88);

        let is_hov_confirm = hover == Some(201);
        draw_round_box(
            hdc,
            btn_confirm.0,
            btn_confirm.1,
            btn_confirm.2,
            btn_confirm.3,
            8,
            if !ready {
                C_INPUT
            } else if is_hov_confirm {
                (96, 26, 32)
            } else {
                (66, 20, 26)
            },
            if !ready {
                C_BORDER_SUBTLE
            } else if is_hov_confirm {
                C_TEXT
            } else {
                C_RED
            },
        );
        SelectObject(hdc, font_bold);
        SetTextColor(hdc, rgb(if ready { C_TEXT } else { C_TEXT_FAINT }));
        let confirm_lbl = if ready {
            crate::i18n::tr("Borrar todo").to_string()
        } else {
            format!("{} ({rem}s)", crate::i18n::tr("Borrar todo"))
        };
        draw_text_centered(
            hdc,
            &confirm_lbl,
            btn_confirm.0 + 4,
            btn_confirm.1,
            btn_confirm.2 - 4,
            btn_confirm.3,
        );

        let is_hov_cancel = hover == Some(200);
        draw_round_box(
            hdc,
            btn_cancel.0,
            btn_cancel.1,
            btn_cancel.2,
            btn_cancel.3,
            8,
            if is_hov_cancel { C_ROW_HOV } else { C_INPUT },
            if is_hov_cancel { C_GOLD } else { C_BORDER },
        );
        SetTextColor(hdc, rgb(C_TEXT));
        draw_text_centered(
            hdc,
            crate::i18n::tr("Cancelar"),
            btn_cancel.0 + 4,
            btn_cancel.1,
            btn_cancel.2 - 4,
            btn_cancel.3,
        );
    }

    SelectObject(hdc, old_font);
    let _ = DeleteObject(font_brand);
    let _ = DeleteObject(font_h1);
    let _ = DeleteObject(font_h2);
    let _ = DeleteObject(font_kpi);
    let _ = DeleteObject(font_bold);
    let _ = DeleteObject(font_body);
    let _ = DeleteObject(font_small);

    let _ = BitBlt(hdc_screen, 0, 0, cw, ch, hdc, 0, 0, SRCCOPY);
    SelectObject(hdc, old_bm);
    let _ = DeleteObject(hbm);
    let _ = DeleteDC(hdc);
    let _ = EndPaint(hwnd, &ps);
}
