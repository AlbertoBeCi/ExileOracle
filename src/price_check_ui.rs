//! Interactive Win32 GDI floating popup for `Ctrl+D` single-item Price Check (PoE Overlay II style).
//! - Always docks cleanly to the left of the in-game Inventory panel (never covers inventory slots).
//! - Supports clickable property filters, P/S tier badges, pseudo-stats, 3 search presets,
//!   Estimated Value box, 3 dropdowns (Currency, Buy Mode [default: Instant Buyout Only], Indexed Time),
//!   and a scrollable 20-listing results table (Precio, iLvL, Q%, Cuenta, Listado).
//! - Fully themed (Obsidiana Clásica & Sakura Kawaii Dark).

use crate::item_price_check::{
    copy_text_to_clipboard, parse_rate_limit_error, query_trade2_for_item, CurrencyFilter,
    IndexedFilter, ItemRarity, LocalPriceMatch, MarketListing, ModKind, ParsedItem, SearchMode,
    SearchOptions, SearchPreset, TradeSearchResult,
};
use crate::prices::{format_div_ex_cha, CurrencyRates, UniqueCandidate};
use crate::theme::{active_font_family, apply_font_weight, palette, scale_font_height};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::Mutex;
use std::thread;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, CreateFontW, CreatePen,
    CreateSolidBrush, DeleteDC, DeleteObject, DrawTextW, Ellipse, EndPaint, FillRect,
    InvalidateRect, RoundRect, SelectObject, SetBkMode, SetTextColor, StretchDIBits, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET,
    DEFAULT_PITCH, DIB_RGB_COLORS, DT_CALCRECT, DT_CENTER, DT_END_ELLIPSIS, DT_LEFT, DT_NOPREFIX,
    DT_RIGHT, DT_SINGLELINE, DT_VCENTER, DT_WORDBREAK, FF_DONTCARE, FW_BOLD, FW_NORMAL,
    FW_SEMIBOLD, HDC, HFONT, OUT_DEFAULT_PRECIS, PAINTSTRUCT, PS_SOLID, SRCCOPY, TRANSPARENT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, GetClientRect, GetCursorPos, GetSystemMetrics, GetWindowRect,
    IsWindowVisible, LoadCursorW, PostMessageW, RegisterClassExW, SendMessageW, SetCursor,
    SetForegroundWindow, SetWindowPos, ShowWindow, HTCAPTION, HWND_TOPMOST, IDC_HAND, SM_CXSCREEN,
    SM_CYSCREEN, SWP_NOACTIVATE, SWP_SHOWWINDOW, SW_HIDE, WM_APP, WM_ERASEBKGND, WM_KEYDOWN,
    WM_LBUTTONDOWN, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_NCLBUTTONDOWN, WM_PAINT, WM_SETCURSOR,
    WNDCLASSEXW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

const WM_APP_SHOW_PC: u32 = WM_APP + 30;
const WM_APP_REFRESH_PC: u32 = WM_APP + 31;
const WM_APP_HIDE_PC: u32 = WM_APP + 33;
const WM_APP_PAD_NAV: u32 = WM_APP + 34;
const WM_APP_PAD_ACTIVATE: u32 = WM_APP + 35;

const POPUP_W: i32 = 532;
const POPUP_MAX_H: i32 = 820;
const MAX_VISIBLE_MODS: usize = 6;
const MOD_ROW_H: i32 = 24;

#[derive(Debug, Clone)]
enum SearchStatus {
    Idle,
    Loading,
    Done(TradeSearchResult),
    Error(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OpenDropdown {
    None,
    Currency,
    Mode,
    Indexed,
}

#[derive(Debug, Clone)]
struct PopupState {
    item: Option<ParsedItem>,
    local_price: Option<LocalPriceMatch>,
    league: String,
    rates: CurrencyRates,
    opts: SearchOptions,
    active_preset: SearchPreset,
    open_dd: OpenDropdown,
    search: SearchStatus,
    mod_scroll: usize,
    list_scroll: usize,
    mods_split_y: i32,
    copied_flash: bool,
    unid_candidates: Vec<UniqueCandidate>,
}

impl Default for PopupState {
    fn default() -> Self {
        Self {
            item: None,
            local_price: None,
            league: "Standard".to_string(),
            rates: CurrencyRates {
                exalted_per_divine: 150.0,
                chaos_per_divine: 25.0,
            },
            opts: SearchOptions::default(), // Instant Buyout Only (securable)
            active_preset: SearchPreset::QuickPrice,
            open_dd: OpenDropdown::None,
            search: SearchStatus::Idle,
            mod_scroll: 0,
            list_scroll: 0,
            mods_split_y: 360,
            copied_flash: false,
            unid_candidates: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HitAction {
    Close,
    OpenBrowser,
    RefreshTop,
    RefreshSearch,
    CopyPrice,
    ToggleBase,
    ToggleIlvl,
    ToggleSockets,
    ToggleQuality,
    ToggleArmour,
    ToggleEvasion,
    ToggleEs,
    ToggleDps,
    CycleCorrupted,
    CycleIdentified,
    CycleRarity,
    ToggleMutated,
    CycleEmptyPrefixes,
    CycleEmptySuffixes,
    Preset(SearchPreset),
    ToggleDropdown(OpenDropdown),
    PickCurrency(usize),
    PickMode(usize),
    PickIndexed(usize),
    ToggleMod(usize),
    DecMod(usize),
    IncMod(usize),
    EyePreview(usize),
    PickUnidCandidate(usize),
    PickUnidAll,
}

#[derive(Clone)]
struct CachedIcon {
    w: i32,
    h: i32,
    bgra: Vec<u8>,
}

static PC_HWND: AtomicIsize = AtomicIsize::new(0);
static PC_VISIBLE: AtomicBool = AtomicBool::new(false);
static PC_OPENED_AT: Mutex<Option<std::time::Instant>> = Mutex::new(None);
static ICON_CACHE: Mutex<Option<HashMap<String, CachedIcon>>> = Mutex::new(None);
static PREVIEW_HWND: AtomicIsize = AtomicIsize::new(0);
static PREVIEW_LISTING: Mutex<Option<MarketListing>> = Mutex::new(None);
static PC_STATE: Mutex<Option<PopupState>> = Mutex::new(None);
static PC_HITS: Mutex<Vec<((i32, i32, i32, i32), HitAction)>> = Mutex::new(Vec::new());
static PC_HOVER: Mutex<Option<HitAction>> = Mutex::new(None);
static PC_FOCUS: Mutex<Option<HitAction>> = Mutex::new(None);
static PC_COOLDOWN_UNTIL: Mutex<Option<std::time::Instant>> = Mutex::new(None);

fn remaining_cooldown_secs() -> u64 {
    let guard = PC_COOLDOWN_UNTIL.lock().unwrap();
    let Some(until) = *guard else {
        return 0;
    };
    let now = std::time::Instant::now();
    if now >= until {
        0
    } else {
        until.duration_since(now).as_secs() + 1
    }
}

fn start_rate_limit_cooldown(secs: u64) {
    let until = std::time::Instant::now() + std::time::Duration::from_secs(secs.max(1));
    *PC_COOLDOWN_UNTIL.lock().unwrap() = Some(until);
    thread::spawn(move || loop {
        thread::sleep(std::time::Duration::from_millis(500));
        if remaining_cooldown_secs() == 0 {
            *PC_COOLDOWN_UNTIL.lock().unwrap() = None;
            notify_theme_changed();
            break;
        }
        notify_theme_changed();
    });
}

const PREVIEW_W: i32 = 412;
const PREVIEW_H: i32 = 500;

fn rgb(c: (u8, u8, u8)) -> COLORREF {
    COLORREF((c.0 as u32) | ((c.1 as u32) << 8) | ((c.2 as u32) << 16))
}

fn pt_in(x: i32, y: i32, r: (i32, i32, i32, i32)) -> bool {
    x >= r.0 && x <= r.2 && y >= r.1 && y <= r.3
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

unsafe fn mk_font(h: i32, weight: i32) -> HFONT {
    let mut face: Vec<u16> = active_font_family().encode_utf16().collect();
    face.push(0);
    CreateFontW(
        scale_font_height(h),
        0,
        0,
        0,
        apply_font_weight(weight),
        0,
        0,
        0,
        DEFAULT_CHARSET.0 as u32,
        OUT_DEFAULT_PRECIS.0 as u32,
        CLIP_DEFAULT_PRECIS.0 as u32,
        CLEARTYPE_QUALITY.0 as u32,
        (DEFAULT_PITCH.0 | FF_DONTCARE.0) as u32,
        PCWSTR(face.as_ptr()),
    )
}

unsafe fn draw_round(
    hdc: HDC,
    r: (i32, i32, i32, i32),
    rad: i32,
    fill: (u8, u8, u8),
    border: (u8, u8, u8),
) {
    crate::vaal_ui::draw_styled_box(hdc, r.0, r.1, r.2, r.3, rad, fill, border);
}

unsafe fn draw_text(hdc: HDC, text: &str, r: (i32, i32, i32, i32), flags: u32) {
    let mut w = wide(text);
    let mut rc = RECT {
        left: r.0,
        top: r.1,
        right: r.2,
        bottom: r.3,
    };
    DrawTextW(
        hdc,
        &mut w,
        &mut rc,
        windows::Win32::Graphics::Gdi::DRAW_TEXT_FORMAT(flags | DT_NOPREFIX.0),
    );
}

unsafe fn measure_text_size(hdc: HDC, text: &str) -> (i32, i32) {
    let mut w = wide(text);
    let mut rc = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    DrawTextW(
        hdc,
        &mut w,
        &mut rc,
        windows::Win32::Graphics::Gdi::DRAW_TEXT_FORMAT(
            DT_CALCRECT.0 | DT_SINGLELINE.0 | DT_NOPREFIX.0,
        ),
    );
    (rc.right - rc.left, rc.bottom - rc.top)
}

fn fmt_conv_val(v: f64, is_div: bool) -> String {
    if is_div {
        if v < 0.05 {
            format!("{:.2}", v)
        } else if (v - v.round()).abs() < 0.05 {
            format!("{:.0}", v.round())
        } else {
            format!("{:.1}", v)
        }
    } else if v < 1.0 {
        format!("{:.1}", v)
    } else {
        format!("{:.0}", v.round())
    }
}

fn format_other_two_currencies(amount: f64, currency: &str, rates: &CurrencyRates) -> String {
    let ex_per_div = rates.exalted_per_divine.max(1.0);
    let cha_per_div = rates.chaos_per_divine.max(1.0);
    let cur = currency.trim().to_ascii_lowercase();
    let d_lbl = crate::theme::fmt_cur_unit("div");
    let e_lbl = crate::theme::fmt_cur_unit("ex");
    let c_lbl = crate::theme::fmt_cur_unit("cha");
    match cur.as_str() {
        "divine" | "div" | "d" => {
            let ex = amount * ex_per_div;
            let cha = amount * cha_per_div;
            format!("{} {}, {} {}", fmt_conv_val(cha, false), c_lbl, fmt_conv_val(ex, false), e_lbl)
        }
        "exalted" | "ex" | "e" => {
            let div = amount / ex_per_div;
            let cha = div * cha_per_div;
            format!("{} {}, {} {}", fmt_conv_val(div, true), d_lbl, fmt_conv_val(cha, false), c_lbl)
        }
        "chaos" | "cha" | "c" => {
            let div = amount / cha_per_div;
            let ex = div * ex_per_div;
            format!("{} {}, {} {}", fmt_conv_val(div, true), d_lbl, fmt_conv_val(ex, false), e_lbl)
        }
        _ => "-".to_string(),
    }
}

/// Creates the hidden Price Check popup window on the UI thread (called once at startup).
pub fn create_price_check_window() -> Result<(), String> {
    unsafe {
        let hinstance = GetModuleHandleW(None).map_err(|e| format!("GetModuleHandleW: {e}"))?;
        let class_name = w!("RunePOE2PriceCheckPopup");
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(pc_wnd_proc),
            hInstance: hinstance.into(),
            lpszClassName: PCWSTR(class_name.as_ptr()),
            ..Default::default()
        };
        RegisterClassExW(&wc);

        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            class_name,
            w!("ExileOracle Price Check"),
            WS_POPUP,
            200,
            100,
            POPUP_W,
            POPUP_MAX_H,
            None,
            None,
            hinstance,
            None,
        )
        .map_err(|e| format!("CreateWindowExW PC: {e}"))?;

        PC_HWND.store(hwnd.0 as isize, Ordering::SeqCst);
        let _ = ShowWindow(hwnd, SW_HIDE);

        // Secondary hover preview window for inspecting exact Trade 2 listing items
        let pv_class = w!("RunePOE2ItemPreviewPopup");
        let pwc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(preview_wnd_proc),
            hInstance: hinstance.into(),
            lpszClassName: PCWSTR(pv_class.as_ptr()),
            ..Default::default()
        };
        RegisterClassExW(&pwc);
        let pv_hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            pv_class,
            w!("ExileOracle Item Preview"),
            WS_POPUP,
            0,
            0,
            PREVIEW_W,
            PREVIEW_H,
            None,
            None,
            hinstance,
            None,
        )
        .map_err(|e| format!("CreateWindowExW Preview: {e}"))?;
        PREVIEW_HWND.store(pv_hwnd.0 as isize, Ordering::SeqCst);
        let _ = ShowWindow(pv_hwnd, SW_HIDE);
        Ok(())
    }
}

unsafe fn hide_preview_window() {
    let raw = PREVIEW_HWND.load(Ordering::SeqCst);
    if raw != 0 {
        let _ = ShowWindow(HWND(raw as *mut _), SW_HIDE);
    }
}

pub fn is_price_check_visible() -> bool {
    PC_VISIBLE.load(Ordering::SeqCst)
}

pub fn hide_price_check_popup() {
    let raw = PC_HWND.load(Ordering::SeqCst);
    if raw != 0 {
        unsafe {
            let _ = PostMessageW(HWND(raw as *mut _), WM_APP_HIDE_PC, WPARAM(0), LPARAM(0));
        }
    }
}

/// Navigates the WCAG focus ring inside the Price Check popup (`1=Up, 2=Down, 3=Left, 4=Right`).
pub fn navigate_price_check(dir: u8) {
    let raw = PC_HWND.load(Ordering::SeqCst);
    if raw != 0 {
        unsafe {
            let _ = PostMessageW(
                HWND(raw as *mut _),
                WM_APP_PAD_NAV,
                WPARAM(dir as usize),
                LPARAM(0),
            );
        }
    }
}

/// Activates the currently focused control in the Price Check popup (Xbox `A` button).
pub fn activate_price_check_focus() {
    let raw = PC_HWND.load(Ordering::SeqCst);
    if raw != 0 {
        unsafe {
            let _ = PostMessageW(
                HWND(raw as *mut _),
                WM_APP_PAD_ACTIVATE,
                WPARAM(0),
                LPARAM(0),
            );
        }
    }
}

unsafe fn show_preview_for_listing(main_hwnd: HWND, idx: usize) {
    let lst = PC_STATE.lock().ok().and_then(|g| {
        g.as_ref().and_then(|s| match &s.search {
            SearchStatus::Done(r) => r.listings.get(idx).cloned(),
            _ => None,
        })
    });
    let Some(item_lst) = lst else {
        hide_preview_window();
        return;
    };
    *PREVIEW_LISTING.lock().unwrap() = Some(item_lst);

    let pv_raw = PREVIEW_HWND.load(Ordering::SeqCst);
    if pv_raw == 0 {
        return;
    }
    let pv_hwnd = HWND(pv_raw as *mut _);
    let mut main_rc = RECT::default();
    let _ = GetWindowRect(main_hwnd, &mut main_rc);
    let sw = GetSystemMetrics(SM_CXSCREEN).max(800);
    let sh = GetSystemMetrics(SM_CYSCREEN).max(600);

    let mut x = main_rc.right + 8;
    if x + PREVIEW_W > sw - 8 {
        x = (main_rc.left - PREVIEW_W - 8).max(8);
    }
    let y = main_rc.top.clamp(12, (sh - PREVIEW_H - 12).max(12));
    let _ = SetWindowPos(
        pv_hwnd,
        HWND_TOPMOST,
        x,
        y,
        PREVIEW_W,
        PREVIEW_H,
        SWP_SHOWWINDOW | SWP_NOACTIVATE,
    );
    let _ = InvalidateRect(pv_hwnd, None, false);
}

unsafe fn draw_eye_icon(hdc: HDC, r: (i32, i32, i32, i32), active: bool, col: (u8, u8, u8), bg: (u8, u8, u8)) {
    let cx = (r.0 + r.2) / 2;
    let cy = (r.1 + r.3) / 2;
    draw_round(hdc, r, 4, bg, col);
    let pen = CreatePen(PS_SOLID, 1, rgb(col));
    let br_bg = CreateSolidBrush(rgb(bg));
    let op = SelectObject(hdc, pen);
    let ob = SelectObject(hdc, br_bg);
    let _ = Ellipse(hdc, cx - 7, cy - 4, cx + 7, cy + 4);
    SelectObject(hdc, ob);
    let _ = DeleteObject(br_bg);
    let br_pupil = CreateSolidBrush(rgb(if active { col } else { col }));
    let ob2 = SelectObject(hdc, br_pupil);
    let _ = Ellipse(hdc, cx - 2, cy - 2, cx + 3, cy + 3);
    SelectObject(hdc, ob2);
    SelectObject(hdc, op);
    let _ = DeleteObject(br_pupil);
    let _ = DeleteObject(pen);
}

unsafe fn paint_preview_window(hwnd: HWND) {
    let mut ps = PAINTSTRUCT::default();
    let hdc_win = BeginPaint(hwnd, &mut ps);
    let mut rc = RECT::default();
    let _ = GetClientRect(hwnd, &mut rc);
    let cw = (rc.right - rc.left).max(1);
    let ch = (rc.bottom - rc.top).max(1);

    let hdc = CreateCompatibleDC(hdc_win);
    let bmp = CreateCompatibleBitmap(hdc_win, cw, ch);
    let old_bmp = SelectObject(hdc, bmp);

    let p = palette();
    let bg_br = CreateSolidBrush(rgb(p.bg));
    FillRect(hdc, &rc, bg_br);
    let _ = DeleteObject(bg_br);
    draw_round(hdc, (0, 0, cw - 1, ch - 1), 9, p.bg, p.gold);

    SetBkMode(hdc, TRANSPARENT);
    let f_title = mk_font(-15, FW_BOLD.0 as i32);
    let f_sub = mk_font(-12, FW_SEMIBOLD.0 as i32);
    let f_small = mk_font(-11, FW_NORMAL.0 as i32);
    let old_font = SelectObject(hdc, f_title);

    if let Some(lst) = PREVIEW_LISTING.lock().unwrap().clone() {
        let rarity_col = if lst.rarity.eq_ignore_ascii_case("unique") {
            (224, 132, 68)
        } else if lst.rarity.eq_ignore_ascii_case("rare") {
            p.gold_bright
        } else {
            p.cyan_bright
        };
        draw_round(hdc, (8, 8, cw - 8, 42), 6, p.card, p.border);
        SelectObject(hdc, f_title);
        SetTextColor(hdc, rgb(rarity_col));
        let heading = if lst.item_title.is_empty() {
            lst.item_base.clone()
        } else {
            lst.item_title.clone()
        };
        draw_text(
            hdc,
            &heading,
            (16, 10, cw - 16, 40),
            DT_CENTER.0 | DT_VCENTER.0 | DT_SINGLELINE.0 | DT_END_ELLIPSIS.0,
        );

        let mut y = 50;

        // Meta pills: Rarity · iLvL · Sockets · Q%
        let mut meta = vec![lst.rarity.clone()];
        if let Some(ilvl) = lst.ilvl {
            meta.push(format!("iLvL {ilvl}"));
        }
        if lst.rune_sockets > 0 {
            meta.push(format!("Sockets: {}", lst.rune_sockets));
        }
        if let Some(q) = lst.quality {
            meta.push(format!("Q +{q}%"));
        }
        SelectObject(hdc, f_small);
        SetTextColor(hdc, rgb(p.text_muted));
        draw_text(
            hdc,
            &meta.join("  ·  "),
            (14, y, cw - 14, y + 18),
            DT_CENTER.0 | DT_VCENTER.0 | DT_SINGLELINE.0,
        );
        y += 22;

        // Properties (Armour, EV, ES, DPS)
        for prop in lst.properties.iter().take(4) {
            if prop.starts_with("Quality") {
                continue;
            }
            SelectObject(hdc, f_sub);
            SetTextColor(hdc, rgb(p.text));
            draw_text(
                hdc,
                prop,
                (16, y, cw - 16, y + 18),
                DT_CENTER.0 | DT_VCENTER.0 | DT_SINGLELINE.0 | DT_END_ELLIPSIS.0,
            );
            y += 18;
        }
        y += 4;

        // Rune / Augment mods
        if !lst.rune_mods.is_empty() {
            draw_round(hdc, (12, y, cw - 12, y + 1), 1, p.border_subtle, p.border_subtle);
            y += 6;
            SelectObject(hdc, f_small);
            SetTextColor(hdc, rgb(p.cyan_bright));
            for rm in &lst.rune_mods {
                if y + 20 > ch - 52 {
                    break;
                }
                draw_text(
                    hdc,
                    &rm.text,
                    (16, y, cw - 16, y + 18),
                    DT_CENTER.0 | DT_VCENTER.0 | DT_SINGLELINE.0 | DT_END_ELLIPSIS.0,
                );
                y += 18;
            }
            y += 4;
        }

        // Implicit / Enchant mods
        if !lst.implicit_mods.is_empty() {
            draw_round(hdc, (12, y, cw - 12, y + 1), 1, p.border_subtle, p.border_subtle);
            y += 6;
            SelectObject(hdc, f_small);
            SetTextColor(hdc, rgb(p.gold_bright));
            for im in &lst.implicit_mods {
                if y + 20 > ch - 52 {
                    break;
                }
                draw_text(
                    hdc,
                    &im.text,
                    (16, y, cw - 16, y + 18),
                    DT_CENTER.0 | DT_VCENTER.0 | DT_SINGLELINE.0 | DT_END_ELLIPSIS.0,
                );
                y += 18;
            }
            y += 4;
        }

        // Explicit / Fractured / Desecrated mods (with P1/S2 tier badges!)
        if !lst.explicit_mods.is_empty() {
            draw_round(hdc, (12, y, cw - 12, y + 1), 1, p.border_subtle, p.border_subtle);
            y += 6;
            SelectObject(hdc, f_small);
            for em in &lst.explicit_mods {
                if y + 20 > ch - 62 {
                    break;
                }
                if let Some(ref tier) = em.tier {
                    let t_col = if tier.starts_with('P') {
                        p.red
                    } else if tier.starts_with('S') {
                        p.cyan_bright
                    } else {
                        p.gold_bright
                    };
                    SetTextColor(hdc, rgb(t_col));
                    draw_text(
                        hdc,
                        tier,
                        (14, y, 56, y + 18),
                        DT_LEFT.0 | DT_VCENTER.0 | DT_SINGLELINE.0,
                    );
                }
                SetTextColor(hdc, rgb(p.text));
                draw_text(
                    hdc,
                    &em.text,
                    (58, y, cw - 14, y + 18),
                    DT_LEFT.0 | DT_VCENTER.0 | DT_SINGLELINE.0 | DT_END_ELLIPSIS.0,
                );
                y += 19;
            }
        }

        if lst.corrupted && y + 22 <= ch - 40 {
            y += 4;
            let cr = (cw / 2 - 48, y, cw / 2 + 48, y + 20);
            draw_round(hdc, cr, 4, (64, 20, 30), p.red);
            SelectObject(hdc, f_sub);
            SetTextColor(hdc, rgb(p.red));
            draw_text(hdc, "CORRUPTED", cr, DT_CENTER.0 | DT_VCENTER.0 | DT_SINGLELINE.0);
        }

        // Footer: Price + seller + age
        let foot_r = (10, ch - 36, cw - 10, ch - 10);
        draw_round(hdc, foot_r, 6, p.gold_fill, p.gold);
        SelectObject(hdc, f_sub);
        SetTextColor(hdc, rgb(p.gold_bright));
        let p_str = if lst.price_amount.fract().abs() < 0.05 {
            format!("{:.0}× {}", lst.price_amount, lst.price_currency)
        } else {
            format!("{:.1}× {}", lst.price_amount, lst.price_currency)
        };
        draw_text(
            hdc,
            &format!("{p_str}  ·  {}  ·  hace {}", lst.account, lst.indexed_ago),
            (foot_r.0 + 8, foot_r.1, foot_r.2 - 8, foot_r.3),
            DT_CENTER.0 | DT_VCENTER.0 | DT_SINGLELINE.0 | DT_END_ELLIPSIS.0,
        );
    }

    let _ = BitBlt(hdc_win, 0, 0, cw, ch, hdc, 0, 0, SRCCOPY);
    SelectObject(hdc, old_font);
    SelectObject(hdc, old_bmp);
    let _ = DeleteObject(f_title);
    let _ = DeleteObject(f_sub);
    let _ = DeleteObject(f_small);
    let _ = DeleteObject(bmp);
    let _ = DeleteDC(hdc);
    let _ = EndPaint(hwnd, &ps);
}

unsafe extern "system" fn preview_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            paint_preview_window(hwnd);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

pub fn notify_theme_changed() {
    let raw = PC_HWND.load(Ordering::SeqCst);
    if raw != 0 {
        unsafe {
            let _ = PostMessageW(HWND(raw as *mut _), WM_APP_REFRESH_PC, WPARAM(0), LPARAM(0));
        }
    }
}

/// Returns true when the Price Check popup is open and the mouse cursor is currently outside
/// both the Price Check window and its hover preview window (after a short open grace period).
pub fn should_dismiss_on_outside_click() -> bool {
    if !is_price_check_visible() {
        return false;
    }
    if let Ok(g) = PC_OPENED_AT.lock() {
        if let Some(t) = *g {
            if t.elapsed() < std::time::Duration::from_millis(260) {
                return false;
            }
        }
    }
    unsafe {
        let mut pt = POINT::default();
        if GetCursorPos(&mut pt).is_err() {
            return false;
        }
        let in_hwnd = |raw: isize| -> bool {
            if raw == 0 {
                return false;
            }
            let hwnd = HWND(raw as *mut _);
            if !IsWindowVisible(hwnd).as_bool() {
                return false;
            }
            let mut rc = RECT::default();
            if GetWindowRect(hwnd, &mut rc).is_ok() {
                pt.x >= rc.left && pt.x <= rc.right && pt.y >= rc.top && pt.y <= rc.bottom
            } else {
                false
            }
        };
        !in_hwnd(PC_HWND.load(Ordering::SeqCst)) && !in_hwnd(PREVIEW_HWND.load(Ordering::SeqCst))
    }
}

fn decode_png_to_bgra(bytes: &[u8]) -> Option<CachedIcon> {
    use windows::Graphics::Imaging::{
        BitmapAlphaMode, BitmapDecoder, BitmapPixelFormat, BitmapTransform, ColorManagementMode,
        ExifOrientationMode,
    };
    use windows::Storage::Streams::{DataWriter, InMemoryRandomAccessStream};

    let stream = InMemoryRandomAccessStream::new().ok()?;
    let writer = DataWriter::CreateDataWriter(&stream).ok()?;
    writer.WriteBytes(bytes).ok()?;
    writer.StoreAsync().ok()?.get().ok()?;
    writer.FlushAsync().ok()?.get().ok()?;
    let _ = writer.DetachStream();
    stream.Seek(0).ok()?;

    let decoder = BitmapDecoder::CreateAsync(&stream).ok()?.get().ok()?;
    let w = decoder.PixelWidth().ok()? as i32;
    let h = decoder.PixelHeight().ok()? as i32;
    if w <= 0 || h <= 0 {
        return None;
    }
    let transform = BitmapTransform::new().ok()?;
    let provider = decoder
        .GetPixelDataTransformedAsync(
            BitmapPixelFormat::Bgra8,
            BitmapAlphaMode::Straight,
            &transform,
            ExifOrientationMode::IgnoreExifOrientation,
            ColorManagementMode::DoNotColorManage,
        )
        .ok()?
        .get()
        .ok()?;
    let com_buf = provider.DetachPixelData().ok()?;
    let bgra = com_buf.to_vec();
    if bgra.len() < (w as usize) * (h as usize) * 4 {
        return None;
    }
    Some(CachedIcon { w, h, bgra })
}

fn spawn_fetch_candidate_icons(candidates: &[UniqueCandidate]) {
    let urls: Vec<String> = candidates
        .iter()
        .filter_map(|c| c.icon_url.clone())
        .filter(|u| {
            let guard = ICON_CACHE.lock().unwrap();
            guard.as_ref().map_or(true, |m| !m.contains_key(u))
        })
        .collect();
    if urls.is_empty() {
        return;
    }
    thread::spawn(move || {
        unsafe {
            let _ = windows::Win32::System::WinRT::RoInitialize(
                windows::Win32::System::WinRT::RO_INIT_MULTITHREADED,
            );
        }
        let Ok(client) = reqwest::blocking::Client::builder()
            .user_agent("ExileOracle/1.4")
            .timeout(std::time::Duration::from_secs(8))
            .build()
        else {
            return;
        };
        for url in urls {
            let Ok(resp) = client.get(&url).send() else {
                continue;
            };
            if !resp.status().is_success() {
                continue;
            }
            let Ok(bytes) = resp.bytes() else {
                continue;
            };
            if let Some(icon) = decode_png_to_bgra(&bytes) {
                {
                    let mut g = ICON_CACHE.lock().unwrap();
                    let map = g.get_or_insert_with(HashMap::new);
                    map.insert(url.clone(), icon);
                }
                notify_theme_changed();
            }
        }
    });
}

unsafe fn draw_cached_icon(
    hdc: HDC,
    r: (i32, i32, i32, i32),
    icon_url: Option<&str>,
    bg_col: (u8, u8, u8),
) -> bool {
    let Some(url) = icon_url else {
        return false;
    };
    let cached = {
        let g = ICON_CACHE.lock().unwrap();
        g.as_ref().and_then(|m| m.get(url).cloned())
    };
    let Some(icon) = cached else {
        return false;
    };
    let dst_w = (r.2 - r.0).max(1);
    let dst_h = (r.3 - r.1).max(1);
    let scale = (dst_w as f32 / icon.w as f32).min(dst_h as f32 / icon.h as f32);
    let draw_w = ((icon.w as f32 * scale).round() as i32).max(1);
    let draw_h = ((icon.h as f32 * scale).round() as i32).max(1);
    let dx = r.0 + (dst_w - draw_w) / 2;
    let dy = r.1 + (dst_h - draw_h) / 2;

    // Area-averaged bilinear resample over solid bg_col to avoid GDI nearest-neighbor speckling
    let mut out = vec![0u8; (draw_w as usize) * (draw_h as usize) * 4];
    let (br, bg, bb) = (bg_col.0 as f32, bg_col.1 as f32, bg_col.2 as f32);
    let sw = icon.w as f32;
    let sh = icon.h as f32;
    for oy in 0..draw_h {
        let sy0 = ((oy as f32) * sh / (draw_h as f32)).floor() as i32;
        let sy1 = (((oy + 1) as f32) * sh / (draw_h as f32)).ceil() as i32;
        let sy0 = sy0.clamp(0, icon.h - 1);
        let sy1 = sy1.clamp(sy0 + 1, icon.h);
        for ox in 0..draw_w {
            let sx0 = ((ox as f32) * sw / (draw_w as f32)).floor() as i32;
            let sx1 = (((ox + 1) as f32) * sw / (draw_w as f32)).ceil() as i32;
            let sx0 = sx0.clamp(0, icon.w - 1);
            let sx1 = sx1.clamp(sx0 + 1, icon.w);

            let mut acc_b = 0.0f32;
            let mut acc_g = 0.0f32;
            let mut acc_r = 0.0f32;
            let mut acc_a = 0.0f32;
            let mut cnt = 0.0f32;
            for sy in sy0..sy1 {
                let row_off = (sy as usize) * (icon.w as usize) * 4;
                for sx in sx0..sx1 {
                    let idx = row_off + (sx as usize) * 4;
                    let a = icon.bgra[idx + 3] as f32 / 255.0;
                    acc_b += (icon.bgra[idx] as f32) * a;
                    acc_g += (icon.bgra[idx + 1] as f32) * a;
                    acc_r += (icon.bgra[idx + 2] as f32) * a;
                    acc_a += a;
                    cnt += 1.0;
                }
            }
            let inv_cnt = if cnt > 0.0 { 1.0 / cnt } else { 1.0 };
            let a = (acc_a * inv_cnt).clamp(0.0, 1.0);
            let inv_a = 1.0 - a;
            let di = ((oy as usize) * (draw_w as usize) + (ox as usize)) * 4;
            out[di] = (acc_b * inv_cnt + bb * inv_a).round().clamp(0.0, 255.0) as u8;
            out[di + 1] = (acc_g * inv_cnt + bg * inv_a).round().clamp(0.0, 255.0) as u8;
            out[di + 2] = (acc_r * inv_cnt + br * inv_a).round().clamp(0.0, 255.0) as u8;
            out[di + 3] = 255;
        }
    }

    let bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: draw_w,
            biHeight: -draw_h,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let _ = StretchDIBits(
        hdc,
        dx,
        dy,
        draw_w,
        draw_h,
        0,
        0,
        draw_w,
        draw_h,
        Some(out.as_ptr() as *const _),
        &bmi,
        DIB_RGB_COLORS,
        SRCCOPY,
    );
    true
}

/// Shows the Price Check popup docked right to the left of the Inventory panel.
pub fn show_price_check_popup(
    item: ParsedItem,
    local_price: Option<LocalPriceMatch>,
    league: String,
    rates: CurrencyRates,
    auto_search_trade2: bool,
    unid_candidates: Vec<UniqueCandidate>,
) {
    // Preserve user's last dropdown choices (default: Instant Buyout Only)
    let prev_opts = PC_STATE
        .lock()
        .ok()
        .and_then(|g| g.as_ref().map(|s| s.opts))
        .unwrap_or_default();

    let initial_preset = if item.rarity == ItemRarity::Unique {
        SearchPreset::ExactMatch
    } else {
        SearchPreset::QuickPrice
    };
    let show_picker = unid_candidates.len() >= 2;
    if show_picker {
        spawn_fetch_candidate_icons(&unid_candidates);
    }
    let state = PopupState {
        item: Some(item),
        local_price,
        league,
        rates,
        opts: prev_opts,
        active_preset: initial_preset,
        open_dd: OpenDropdown::None,
        search: if auto_search_trade2 && !show_picker {
            SearchStatus::Loading
        } else {
            SearchStatus::Idle
        },
        mod_scroll: 0,
        list_scroll: 0,
        mods_split_y: 360,
        copied_flash: false,
        unid_candidates: if show_picker { unid_candidates } else { Vec::new() },
    };
    *PC_STATE.lock().unwrap() = Some(state);

    let raw = PC_HWND.load(Ordering::SeqCst);
    if raw != 0 {
        unsafe {
            let _ = PostMessageW(HWND(raw as *mut _), WM_APP_SHOW_PC, WPARAM(0), LPARAM(0));
        }
    }

    if auto_search_trade2 && !show_picker {
        spawn_trade2_search();
    }
}

fn spawn_trade2_search() {
    if remaining_cooldown_secs() > 0 {
        notify_theme_changed();
        return;
    }
    let (item, league, opts, rates) = {
        let mut guard = PC_STATE.lock().unwrap();
        let Some(ref mut st) = *guard else {
            return;
        };
        let Some(ref it) = st.item else {
            return;
        };
        st.search = SearchStatus::Loading;
        st.list_scroll = 0;
        st.copied_flash = false;
        (it.clone(), st.league.clone(), st.opts, st.rates.clone())
    };
    notify_theme_changed();

    thread::spawn(move || {
        let res = query_trade2_for_item(&item, &league, opts, &rates);
        if let Err(ref e) = res {
            if let Some((secs, _)) = parse_rate_limit_error(e) {
                start_rate_limit_cooldown(secs);
            }
        }
        if let Ok(mut guard) = PC_STATE.lock() {
            if let Some(ref mut st) = *guard {
                st.search = match res {
                    Ok(r) => SearchStatus::Done(r),
                    Err(e) => {
                        let clean = parse_rate_limit_error(&e)
                            .map(|(_, m)| m.to_string())
                            .unwrap_or(e);
                        SearchStatus::Error(clean)
                    }
                };
            }
        }
        notify_theme_changed();
    });
}

fn open_url_in_browser(url: &str) {
    let _ = std::process::Command::new("cmd")
        .args(["/C", "start", "", url])
        .spawn();
}

/// Always docks the popup cleanly to the LEFT of PoE 2's right-hand Inventory panel.
unsafe fn reposition_popup_beside_inventory(hwnd: HWND) {
    let sw = GetSystemMetrics(SM_CXSCREEN).max(800);
    let sh = GetSystemMetrics(SM_CYSCREEN).max(600);
    let pop_h = (sh - 48).clamp(560, POPUP_MAX_H);
    // In PoE 2 (16:9 and 21:9), the right-side Inventory occupies ~0.615 * screen_h pixels
    let inv_w = (sh as f32 * 0.615).round() as i32;
    let x = (sw - inv_w - POPUP_W - 14).max(12);
    let y = ((sh - pop_h) / 2).clamp(16, (sh - pop_h - 16).max(16));
    let _ = SetWindowPos(
        hwnd,
        HWND_TOPMOST,
        x,
        y,
        POPUP_W,
        pop_h,
        SWP_SHOWWINDOW,
    );
    let _ = SetForegroundWindow(hwnd);
}

unsafe fn paint_popup(hwnd: HWND) {
    let mut ps = PAINTSTRUCT::default();
    let hdc_win = BeginPaint(hwnd, &mut ps);
    let mut rc = RECT::default();
    let _ = GetClientRect(hwnd, &mut rc);
    let cw = (rc.right - rc.left).max(1);
    let ch = (rc.bottom - rc.top).max(1);

    let hdc = CreateCompatibleDC(hdc_win);
    let bmp = CreateCompatibleBitmap(hdc_win, cw, ch);
    let old_bmp = SelectObject(hdc, bmp);

    let p = palette();
    if crate::theme::is_exile_oracle_style() {
        crate::vaal_ui::draw_vaal_stone_bg(hdc, cw, ch, 0);
        let pen = CreatePen(PS_SOLID, 1, rgb(p.gold));
        let op = SelectObject(hdc, pen);
        let ob = SelectObject(
            hdc,
            windows::Win32::Graphics::Gdi::GetStockObject(windows::Win32::Graphics::Gdi::NULL_BRUSH),
        );
        let _ = RoundRect(hdc, 0, 0, cw - 1, ch - 1, 4, 4);
        SelectObject(hdc, op);
        SelectObject(hdc, ob);
        let _ = DeleteObject(pen);
    } else {
        let bg_br = CreateSolidBrush(rgb(p.bg));
        FillRect(hdc, &rc, bg_br);
        let _ = DeleteObject(bg_br);
        draw_round(hdc, (0, 0, cw - 1, ch - 1), 10, p.bg, p.gold);
    }

    SetBkMode(hdc, TRANSPARENT);
    let f_title = mk_font(-15, FW_BOLD.0 as i32);
    let f_sub = mk_font(-12, FW_SEMIBOLD.0 as i32);
    let f_body = mk_font(-12, FW_NORMAL.0 as i32);
    let f_small = mk_font(-11, FW_NORMAL.0 as i32);
    let old_font = SelectObject(hdc, f_title);

    let state = PC_STATE.lock().unwrap().clone().unwrap_or_default();
    let hover = *PC_HOVER.lock().unwrap();
    let mut hits: Vec<((i32, i32, i32, i32), HitAction)> = Vec::new();

    // Top-right header buttons: [Abrir ↗] [↻] [×]
    let cooldown_secs = remaining_cooldown_secs();
    let close_r = (cw - 34, 10, cw - 10, 34);
    let ref_r = (cw - 62, 10, cw - 38, 34);
    let open_r = (cw - 146, 10, cw - 66, 34);
    hits.push((close_r, HitAction::Close));
    if cooldown_secs == 0 {
        hits.push((ref_r, HitAction::RefreshTop));
    }

    draw_round(
        hdc,
        close_r,
        6,
        if hover == Some(HitAction::Close) { p.row_hov } else { p.card },
        p.border,
    );
    SelectObject(hdc, f_sub);
    SetTextColor(hdc, rgb(p.text_soft));
    draw_text(hdc, "×", close_r, DT_CENTER.0 | DT_VCENTER.0 | DT_SINGLELINE.0);

    draw_round(
        hdc,
        ref_r,
        6,
        if hover == Some(HitAction::RefreshTop) { p.row_hov } else { p.card },
        p.border,
    );
    draw_text(hdc, "↻", ref_r, DT_CENTER.0 | DT_VCENTER.0 | DT_SINGLELINE.0);

    let has_url = matches!(state.search, SearchStatus::Done(_));
    draw_round(
        hdc,
        open_r,
        6,
        if has_url && hover == Some(HitAction::OpenBrowser) { p.cyan_fill } else { p.card },
        if has_url { p.cyan } else { p.border_subtle },
    );
    SelectObject(hdc, f_small);
    SetTextColor(hdc, rgb(if has_url { p.cyan_bright } else { p.text_faint }));
    draw_text(hdc, "Trade ↗", open_r, DT_CENTER.0 | DT_VCENTER.0 | DT_SINGLELINE.0);
    if has_url {
        hits.push((open_r, HitAction::OpenBrowser));
    }

    let Some(ref item) = state.item else {
        SelectObject(hdc, f_body);
        SetTextColor(hdc, rgb(p.text_muted));
        draw_text(
            hdc,
            "Pon el cursor sobre un objeto en PoE 2 y pulsa Ctrl+D",
            (16, 80, cw - 16, 110),
            DT_CENTER.0 | DT_VCENTER.0 | DT_SINGLELINE.0,
        );
        *PC_HITS.lock().unwrap() = hits;
        let _ = BitBlt(hdc_win, 0, 0, cw, ch, hdc, 0, 0, SRCCOPY);
        SelectObject(hdc, old_font);
        SelectObject(hdc, old_bmp);
        let _ = DeleteObject(f_title);
        let _ = DeleteObject(f_sub);
        let _ = DeleteObject(f_body);
        let _ = DeleteObject(f_small);
        let _ = DeleteObject(bmp);
        let _ = DeleteDC(hdc);
        let _ = EndPaint(hwnd, &ps);
        return;
    };

    // Header: Item Title + League subtitle
    let rarity_col = match item.rarity {
        ItemRarity::Unique => (224, 132, 68),
        ItemRarity::Rare => p.gold_bright,
        ItemRarity::Magic => p.cyan_bright,
        ItemRarity::Currency => p.gold,
        ItemRarity::Gem => p.jade_bright,
        _ => p.text,
    };
    SelectObject(hdc, f_title);
    SetTextColor(hdc, rgb(rarity_col));
    draw_text(
        hdc,
        &item.display_title(),
        (14, 8, cw - 154, 30),
        DT_LEFT.0 | DT_VCENTER.0 | DT_SINGLELINE.0 | DT_END_ELLIPSIS.0,
    );

    SelectObject(hdc, f_small);
    SetTextColor(hdc, rgb(p.text_muted));
    let mut sub = format!("{} · {}", item.rarity.label(), state.league);
    if item.unidentified {
        sub.push_str(&format!(" · {}", crate::i18n::tr("Sin identificar")));
    }
    if let Some(rl) = item.req_level {
        sub.push_str(&format!(" · Req Lv {rl}"));
    }
    if item.mutated {
        sub.push_str(" · VAAL CULTIVATED");
    }
    if item.exceptional {
        sub.push_str(" · EXCEPTIONAL");
    }
    if item.corrupted {
        sub.push_str(" · CORRUPTED");
    }
    draw_text(
        hdc,
        &sub,
        (14, 29, cw - 154, 44),
        DT_LEFT.0 | DT_VCENTER.0 | DT_SINGLELINE.0 | DT_END_ELLIPSIS.0,
    );

    let mut y = 50;

    // Disambiguation picker for Unidentified Uniques with multiple possible items on this base
    if !state.unid_candidates.is_empty() {
        let box_r = (14, y, cw - 14, y + 48);
        draw_round(hdc, box_r, 7, p.gold_fill, p.gold);
        SelectObject(hdc, f_sub);
        SetTextColor(hdc, rgb(p.gold_bright));
        draw_text(
            hdc,
            &crate::i18n::format_which_unid(&item.base_type),
            (box_r.0 + 12, box_r.1 + 5, box_r.2 - 12, box_r.1 + 25),
            DT_LEFT.0 | DT_VCENTER.0 | DT_SINGLELINE.0 | DT_END_ELLIPSIS.0,
        );
        SelectObject(hdc, f_small);
        SetTextColor(hdc, rgb(p.text_soft));
        draw_text(
            hdc,
            crate::i18n::tr("Elige el dibujo del objeto para tasarlo sin identificar"),
            (box_r.0 + 12, box_r.1 + 25, box_r.2 - 12, box_r.3 - 4),
            DT_LEFT.0 | DT_VCENTER.0 | DT_SINGLELINE.0 | DT_END_ELLIPSIS.0,
        );
        y += 56;

        let cols = 2;
        let gap = 8;
        let card_w = (cw - 28 - gap) / cols;
        let card_h = 56;
        let max_rows_fit = ((ch - 64 - y) / (card_h + 8)).max(1) as usize;
        let max_items = max_rows_fit * (cols as usize);
        for (idx, cand) in state.unid_candidates.iter().take(max_items).enumerate() {
            let col = (idx as i32) % cols;
            let row = (idx as i32) / cols;
            let cx = 14 + col * (card_w + gap);
            let cy = y + row * (card_h + 8);
            let cr = (cx, cy, cx + card_w, cy + card_h);
            let act = HitAction::PickUnidCandidate(idx);
            let is_h = hover == Some(act);
            let card_bg = if is_h { p.row_hov } else { p.card };
            draw_round(
                hdc,
                cr,
                7,
                card_bg,
                if is_h { p.gold } else { p.border },
            );
            let icon_bg = (52, 56, 70);
            let icon_r = (cr.0 + 8, cr.1 + 6, cr.0 + 66, cr.3 - 6);
            draw_round(hdc, icon_r, 5, icon_bg, p.border);
            if !draw_cached_icon(
                hdc,
                (icon_r.0 + 2, icon_r.1 + 2, icon_r.2 - 2, icon_r.3 - 2),
                cand.icon_url.as_deref(),
                icon_bg,
            ) {
                SelectObject(hdc, f_small);
                SetTextColor(hdc, rgb(p.text_faint));
                draw_text(hdc, "...", icon_r, DT_CENTER.0 | DT_VCENTER.0 | DT_SINGLELINE.0);
            }
            SelectObject(hdc, f_sub);
            SetTextColor(hdc, rgb((236, 152, 86)));
            draw_text(
                hdc,
                &cand.name,
                (icon_r.2 + 10, cr.1 + 6, cr.2 - 8, cr.3 - 6),
                DT_LEFT.0 | DT_VCENTER.0 | DT_WORDBREAK.0 | DT_END_ELLIPSIS.0,
            );
            hits.push((cr, act));
        }

        let shown_rows = ((state.unid_candidates.len().min(max_items) + 1) / 2) as i32;
        let all_y = y + shown_rows * (card_h + 8) + 4;
        let all_r = (14, all_y, cw - 14, all_y + 32);
        let is_all_h = hover == Some(HitAction::PickUnidAll);
        draw_round(
            hdc,
            all_r,
            7,
            if is_all_h { p.cyan_fill } else { p.input },
            if is_all_h { p.cyan } else { p.border },
        );
        SelectObject(hdc, f_small);
        SetTextColor(hdc, rgb(if is_all_h { p.cyan_bright } else { p.text_soft }));
        draw_text(
            hdc,
            &crate::i18n::format_search_all_unid(&item.base_type),
            all_r,
            DT_CENTER.0 | DT_VCENTER.0 | DT_SINGLELINE.0,
        );
        hits.push((all_r, HitAction::PickUnidAll));

        *PC_HITS.lock().unwrap() = hits.clone();
        if let Some(focused_act) = *PC_FOCUS.lock().unwrap() {
            if let Some((r, _)) = hits.iter().find(|(_, a)| *a == focused_act) {
                let fr = ((r.0 - 2).max(1), (r.1 - 2).max(1), (r.2 + 2).min(cw - 1), (r.3 + 2).min(ch - 1));
                let ring_br = CreateSolidBrush(rgb((255, 224, 110)));
                let _ = FillRect(hdc, &RECT { left: fr.0, top: fr.1, right: fr.2, bottom: fr.1 + 2 }, ring_br);
                let _ = FillRect(hdc, &RECT { left: fr.0, top: fr.3 - 2, right: fr.2, bottom: fr.3 }, ring_br);
                let _ = FillRect(hdc, &RECT { left: fr.0, top: fr.1, right: fr.0 + 2, bottom: fr.3 }, ring_br);
                let _ = FillRect(hdc, &RECT { left: fr.2 - 2, top: fr.1, right: fr.2, bottom: fr.3 }, ring_br);
                let _ = DeleteObject(ring_br);
            }
        }
        let _ = BitBlt(hdc_win, 0, 0, cw, ch, hdc, 0, 0, SRCCOPY);
        SelectObject(hdc, old_font);
        SelectObject(hdc, old_bmp);
        let _ = DeleteObject(f_title);
        let _ = DeleteObject(f_sub);
        let _ = DeleteObject(f_body);
        let _ = DeleteObject(f_small);
        let _ = DeleteObject(bmp);
        let _ = DeleteDC(hdc);
        let _ = EndPaint(hwnd, &ps);
        return;
    }

    // Phase 1: Instant poe.ninja banner (when matched)
    if let Some(ref lp) = state.local_price {
        let banner_r = (14, y, cw - 14, y + 30);
        draw_round(hdc, banner_r, 6, p.gold_fill, p.gold);
        let qty = item.stack_size.max(1) as f64;
        let price_str = if item.stack_size > 1 {
            format!(
                "{}x = {}",
                item.stack_size,
                format_div_ex_cha(lp.div * qty, lp.ex * qty, lp.cha * qty)
            )
        } else {
            format_div_ex_cha(lp.div, lp.ex, lp.cha)
        };
        SelectObject(hdc, f_sub);
        let (price_w, _) = measure_text_size(hdc, &price_str);
        SelectObject(hdc, f_small);
        let mut ninja_lbl = "poe.ninja (instantáneo)";
        let (mut ninja_w, _) = measure_text_size(hdc, ninja_lbl);
        let inner_w = (banner_r.2 - banner_r.0) - 20;
        if ninja_w + price_w + 12 > inner_w {
            ninja_lbl = "poe.ninja";
            ninja_w = measure_text_size(hdc, ninja_lbl).0;
        }
        let split_x = (banner_r.0 + 10 + ninja_w + 6).min(banner_r.2 - 10 - price_w.min(inner_w / 2));
        SetTextColor(hdc, rgb(p.gold_bright));
        draw_text(
            hdc,
            ninja_lbl,
            (banner_r.0 + 10, banner_r.1, split_x, banner_r.3),
            DT_LEFT.0 | DT_VCENTER.0 | DT_SINGLELINE.0 | DT_END_ELLIPSIS.0,
        );
        SelectObject(hdc, f_sub);
        SetTextColor(hdc, rgb(p.text));
        draw_text(
            hdc,
            &price_str,
            (split_x + 4, banner_r.1, banner_r.2 - 10, banner_r.3),
            DT_RIGHT.0 | DT_VCENTER.0 | DT_SINGLELINE.0 | DT_END_ELLIPSIS.0,
        );
        y += 36;
    }

    // Properties toggle pills (wrapping neatly across 1–2 rows)
    let mut prop_pills: Vec<(String, bool, HitAction)> = Vec::new();
    if item.rarity != ItemRarity::Unique && item.rarity != ItemRarity::Currency {
        prop_pills.push((crate::i18n::tr("Base exacta").into(), item.filter_base, HitAction::ToggleBase));
    }
    if let Some(ilvl) = item.ilvl {
        prop_pills.push((format!("iLvL {ilvl}+"), item.filter_ilvl, HitAction::ToggleIlvl));
    }
    if let Some(rs) = item.rune_sockets {
        prop_pills.push((
            format!("Sockets {rs}+"),
            item.filter_sockets,
            HitAction::ToggleSockets,
        ));
    }
    if let Some(q) = item.quality {
        prop_pills.push((
            format!("Q +{q}%"),
            item.filter_quality,
            HitAction::ToggleQuality,
        ));
    }
    if let Some(ar) = item.min_armour.or(item.armour) {
        prop_pills.push((format!("AR {ar}+"), item.filter_armour, HitAction::ToggleArmour));
    }
    if let Some(ev) = item.min_evasion.or(item.evasion) {
        prop_pills.push((
            format!("EV {ev}+"),
            item.filter_evasion,
            HitAction::ToggleEvasion,
        ));
    }
    if let Some(es) = item.min_es.or(item.energy_shield) {
        prop_pills.push((format!("ES {es}+"), item.filter_es, HitAction::ToggleEs));
    }
    if let Some(dps) = item.min_dps.or(item.total_dps) {
        prop_pills.push((format!("DPS {:.0}+", dps), item.filter_dps, HitAction::ToggleDps));
    }
    prop_pills.push((
        crate::i18n::tr(item.filter_corrupted.label()).into(),
        item.filter_corrupted != crate::item_price_check::CorruptedFilter::Any,
        HitAction::CycleCorrupted,
    ));
    if item.unidentified {
        prop_pills.push((
            crate::i18n::tr(item.filter_identified.label()).into(),
            item.filter_identified != crate::item_price_check::IdentifiedFilter::Any,
            HitAction::CycleIdentified,
        ));
    }
    if matches!(
        item.rarity,
        ItemRarity::Normal | ItemRarity::Magic | ItemRarity::Rare
    ) && !item.unidentified
    {
        prop_pills.push((
            item.filter_rarity.label().into(),
            item.filter_rarity != crate::item_price_check::RarityFilter::Any,
            HitAction::CycleRarity,
        ));
    }
    if item.rarity == ItemRarity::Unique {
        prop_pills.push((
            "Vaal Cultivated".into(),
            item.filter_mutated,
            HitAction::ToggleMutated,
        ));
    }
    if matches!(
        item.rarity,
        ItemRarity::Normal | ItemRarity::Magic | ItemRarity::Rare
    ) && !item.unidentified
    {
        let pref_label = if let Some(n) = item.filter_empty_prefixes {
            format!("Pref. libres: {n}+")
        } else if let Some(open) = item.open_prefixes.filter(|&o| o > 0) {
            format!("Pref. libres ({open})")
        } else {
            "Pref. libres".into()
        };
        prop_pills.push((
            pref_label,
            item.filter_empty_prefixes.is_some(),
            HitAction::CycleEmptyPrefixes,
        ));
        let suf_label = if let Some(n) = item.filter_empty_suffixes {
            format!("Suf. libres: {n}+")
        } else if let Some(open) = item.open_suffixes.filter(|&o| o > 0) {
            format!("Suf. libres ({open})")
        } else {
            "Suf. libres".into()
        };
        prop_pills.push((
            suf_label,
            item.filter_empty_suffixes.is_some(),
            HitAction::CycleEmptySuffixes,
        ));
    }

    SelectObject(hdc, f_small);
    let mut px = 14;
    let mut py = y;
    let mut row_h = 22;
    for (label, active, act) in prop_pills {
        let (tw, th) = measure_text_size(hdc, &label);
        let pill_h = (th + 8).max(22);
        row_h = row_h.max(pill_h);
        let pw = (tw + 16).clamp(52, cw - 28);
        if px + pw > cw - 14 {
            px = 14;
            py += row_h + 4;
        }
        let r = (px, py, px + pw, py + pill_h);
        let is_h = hover == Some(act);
        let is_corr_yes = (act == HitAction::CycleCorrupted
            && item.filter_corrupted == crate::item_price_check::CorruptedFilter::Yes)
            || (act == HitAction::ToggleMutated && item.filter_mutated);
        draw_round(
            hdc,
            r,
            5,
            if active {
                if is_corr_yes { (68, 22, 34) } else { p.cyan_fill }
            } else if is_h {
                p.row_hov
            } else {
                p.card
            },
            if active {
                if is_corr_yes { p.red } else { p.cyan }
            } else if is_h {
                p.gold
            } else {
                p.border_subtle
            },
        );
        SelectObject(hdc, f_small);
        SetTextColor(
            hdc,
            rgb(if active {
                if is_corr_yes { p.red } else { p.cyan_bright }
            } else {
                p.text_soft
            }),
        );
        draw_text(hdc, &label, r, DT_CENTER.0 | DT_VCENTER.0 | DT_SINGLELINE.0);
        hits.push((r, act));
        px += pw + 5;
    }
    y = py + row_h + 6;

    // Interactive Mod checkboxes card (with P2/S3/TOT/ENC/SKL/VAL badges & scrollable wheel)
    let mod_rows_vis = item.mods.len().clamp(1, MAX_VISIBLE_MODS) as i32;
    let has_more_mods = item.mods.len() > MAX_VISIBLE_MODS;
    let mod_card_h = mod_rows_vis * MOD_ROW_H + if has_more_mods { 22 } else { 10 };
    let mod_card = (14, y, cw - 14, y + mod_card_h);
    draw_round(hdc, mod_card, 8, p.card, p.border_subtle);

    if item.mods.is_empty() {
        SelectObject(hdc, f_small);
        SetTextColor(hdc, rgb(p.text_muted));
        draw_text(
            hdc,
            crate::i18n::tr("Sin afijos filtrables (búsqueda directa por nombre/tipo)"),
            (mod_card.0 + 10, mod_card.1, mod_card.2 - 10, mod_card.3),
            DT_LEFT.0 | DT_VCENTER.0 | DT_SINGLELINE.0,
        );
    } else {
        let start = state.mod_scroll.min(item.mods.len().saturating_sub(1));
        for (vi, m) in item.mods.iter().enumerate().skip(start).take(MAX_VISIBLE_MODS) {
            let ry = mod_card.1 + 5 + (vi - start) as i32 * MOD_ROW_H;
            let row_r = (mod_card.0 + 6, ry, mod_card.2 - 6, ry + MOD_ROW_H - 2);
            let can_filter = m.stat_id.is_some();
            let is_h = hover == Some(HitAction::ToggleMod(vi));

            if m.enabled || is_h {
                draw_round(
                    hdc,
                    row_r,
                    5,
                    if m.enabled { p.row_alt } else { p.row_hov },
                    if m.enabled { p.border } else { p.border_subtle },
                );
            }

            // Checkbox
            let cb_r = (row_r.0 + 5, ry + 4, row_r.0 + 19, ry + 18);
            draw_round(
                hdc,
                cb_r,
                3,
                if m.enabled { p.gold_fill } else { p.input },
                if m.enabled {
                    p.gold
                } else if can_filter {
                    p.border
                } else {
                    p.border_subtle
                },
            );
            if m.enabled {
                SelectObject(hdc, f_small);
                SetTextColor(hdc, rgb(p.gold_bright));
                draw_text(hdc, "✓", cb_r, DT_CENTER.0 | DT_VCENTER.0 | DT_SINGLELINE.0);
            }

            // Tier / Kind badge (P2, S1, TOT, IMP, RUN)
            let badge = m.tier_label.as_deref().unwrap_or(m.kind.tag());
            let badge_col = if m.kind == ModKind::Pseudo {
                p.gold_bright
            } else if badge.starts_with('P') {
                p.red
            } else if badge.starts_with('S') {
                p.cyan_bright
            } else if can_filter {
                p.jade_bright
            } else {
                p.text_faint
            };
            SelectObject(hdc, f_small);
            SetTextColor(hdc, rgb(badge_col));
            draw_text(
                hdc,
                badge,
                (row_r.0 + 23, ry, row_r.0 + 54, ry + MOD_ROW_H - 2),
                DT_LEFT.0 | DT_VCENTER.0 | DT_SINGLELINE.0,
            );

            // Clean Mod text
            let right_edge = if m.min_filter.is_some() && can_filter {
                row_r.2 - 86
            } else {
                row_r.2 - 8
            };
            SetTextColor(
                hdc,
                rgb(if !can_filter {
                    p.text_faint
                } else if m.kind == ModKind::Pseudo {
                    p.gold_bright
                } else if m.enabled {
                    p.text
                } else {
                    p.text_muted
                }),
            );
            draw_text(
                hdc,
                &m.clean_text,
                (row_r.0 + 56, ry, right_edge, ry + MOD_ROW_H - 2),
                DT_LEFT.0 | DT_VCENTER.0 | DT_SINGLELINE.0 | DT_END_ELLIPSIS.0,
            );

            if can_filter {
                hits.push(((row_r.0, ry, right_edge, ry + MOD_ROW_H - 2), HitAction::ToggleMod(vi)));
            }

            // Min stepper [- 246 +]
            if let Some(min_v) = m.min_filter {
                if can_filter {
                    let dec_r = (row_r.2 - 82, ry + 2, row_r.2 - 62, ry + MOD_ROW_H - 4);
                    let val_r = (row_r.2 - 60, ry + 1, row_r.2 - 24, ry + MOD_ROW_H - 3);
                    let inc_r = (row_r.2 - 22, ry + 2, row_r.2 - 2, ry + MOD_ROW_H - 4);
                    draw_round(hdc, dec_r, 4, p.input, p.border_subtle);
                    draw_round(hdc, inc_r, 4, p.input, p.border_subtle);
                    SelectObject(hdc, f_small);
                    SetTextColor(hdc, rgb(p.text_soft));
                    draw_text(hdc, "-", dec_r, DT_CENTER.0 | DT_VCENTER.0 | DT_SINGLELINE.0);
                    draw_text(hdc, "+", inc_r, DT_CENTER.0 | DT_VCENTER.0 | DT_SINGLELINE.0);
                    SetTextColor(hdc, rgb(if m.enabled { p.gold_bright } else { p.text_muted }));
                    let vtxt = if min_v.fract().abs() < 0.05 {
                        format!("{:.0}", min_v)
                    } else {
                        format!("{:.1}", min_v)
                    };
                    draw_text(hdc, &vtxt, val_r, DT_CENTER.0 | DT_VCENTER.0 | DT_SINGLELINE.0);
                    hits.push((dec_r, HitAction::DecMod(vi)));
                    hits.push((inc_r, HitAction::IncMod(vi)));
                }
            }
        }
        if has_more_mods {
            let end_idx = (start + MAX_VISIBLE_MODS).min(item.mods.len());
            SelectObject(hdc, f_small);
            SetTextColor(hdc, rgb(p.text_faint));
            draw_text(
                hdc,
                &format!(
                    "Mostrando {}–{} de {} afijos (usa la rueda del ratón)",
                    start + 1,
                    end_idx,
                    item.mods.len()
                ),
                (mod_card.0 + 10, mod_card.3 - 16, mod_card.2 - 10, mod_card.3 - 2),
                DT_CENTER.0 | DT_VCENTER.0 | DT_SINGLELINE.0,
            );
        }
    }
    y += mod_card_h + 6;

    // 3 Quick Presets row: Precio rápido | Coincidencia exacta | Amplio (-10%)
    let preset_defs = [
        (SearchPreset::QuickPrice, crate::i18n::tr("◆ Precio rápido")),
        (SearchPreset::ExactMatch, crate::i18n::tr("◆ Coincidencia exacta")),
        (SearchPreset::Broad10, crate::i18n::tr("◆ Amplio (-10%)")),
    ];
    SelectObject(hdc, f_small);
    let avail_pre_w = cw - 28 - 12;
    let raw_ws: [i32; 3] = [
        measure_text_size(hdc, preset_defs[0].1).0 + 14,
        measure_text_size(hdc, preset_defs[1].1).0 + 14,
        measure_text_size(hdc, preset_defs[2].1).0 + 14,
    ];
    let sum_w: i32 = raw_ws.iter().sum();
    let mut pre_ws = [0i32; 3];
    if sum_w <= avail_pre_w {
        let extra = (avail_pre_w - sum_w) / 3;
        for i in 0..3 {
            pre_ws[i] = raw_ws[i] + extra;
        }
        pre_ws[2] += avail_pre_w - pre_ws.iter().sum::<i32>();
    } else {
        for i in 0..3 {
            pre_ws[i] = (raw_ws[i] * avail_pre_w) / sum_w.max(1);
        }
        pre_ws[2] += avail_pre_w - pre_ws.iter().sum::<i32>();
    }
    let mut rx = 14;
    for (pi, (preset, label)) in preset_defs.iter().enumerate() {
        let pw = pre_ws[pi];
        let r = (rx, y, rx + pw, y + 24);
        rx += pw + 6;
        let is_sel = state.active_preset == *preset;
        let is_h = hover == Some(HitAction::Preset(*preset));
        draw_round(
            hdc,
            r,
            5,
            if is_sel { p.gold_fill } else if is_h { p.row_hov } else { p.card },
            if is_sel { p.gold } else { p.border_subtle },
        );
        SelectObject(hdc, f_small);
        SetTextColor(hdc, rgb(if is_sel { p.gold_bright } else { p.text_soft }));
        draw_text(
            hdc,
            label,
            (r.0 + 4, r.1, r.2 - 4, r.3),
            DT_CENTER.0 | DT_VCENTER.0 | DT_SINGLELINE.0 | DT_END_ELLIPSIS.0,
        );
        hits.push((r, HitAction::Preset(*preset)));
    }
    y += 30;

    // Recommended Sale Price Hero Card (left) + Buscar / Copiar precio buttons (right)
    let f_delta = crate::theme::active_font_delta().max(0);
    let est_h = 74 + f_delta * 8;
    let est_r = (14, y, cw - 134, y + est_h);
    let half_h = (est_h - 6) / 2;
    let btn_search = if cooldown_secs > 0 {
        (cw - 126, y + 12, cw - 14, y + half_h)
    } else {
        (cw - 126, y, cw - 14, y + half_h)
    };
    let btn_copy = (cw - 126, y + half_h + 6, cw - 14, y + est_h);
    draw_round(hdc, est_r, 8, p.gold_fill, p.gold);
    match &state.search {
        SearchStatus::Done(res) => {
            if let Some(ref est) = res.estimate {
                let top_h = 15 + f_delta;
                let bot_h = 20 + f_delta * 2;
                SelectObject(hdc, f_small);
                SetTextColor(hdc, rgb(p.text_soft));
                draw_text(
                    hdc,
                    crate::i18n::tr("PRECIO RECOMENDADO DE VENTA"),
                    (est_r.0 + 10, est_r.1 + 3, est_r.2 - 10, est_r.1 + 3 + top_h),
                    DT_LEFT.0 | DT_VCENTER.0 | DT_SINGLELINE.0,
                );
                let f_big = mk_font(-20, FW_BOLD.0 as i32);
                SelectObject(hdc, f_big);
                SetTextColor(hdc, rgb(p.gold_bright));
                draw_text(
                    hdc,
                    &est.recommended_text,
                    (est_r.0 + 10, est_r.1 + 3 + top_h, est_r.0 + 132, est_r.3 - bot_h),
                    DT_LEFT.0 | DT_VCENTER.0 | DT_SINGLELINE.0,
                );
                let _ = DeleteObject(f_big);

                SelectObject(hdc, f_small);
                SetTextColor(hdc, rgb(p.cyan_bright));
                draw_text(
                    hdc,
                    &format!("{} · {} {}", est.cluster_text, crate::i18n::tr("Confianza"), est.confidence),
                    (est_r.0 + 124, est_r.1 + 3 + top_h, est_r.2 - 8, est_r.3 - bot_h),
                    DT_RIGHT.0 | DT_WORDBREAK.0,
                );

                SetTextColor(hdc, rgb(p.text_soft));
                draw_text(
                    hdc,
                    &est.quick_sell_text,
                    (est_r.0 + 10, est_r.3 - bot_h, est_r.2 - 10, est_r.3 - 3),
                    DT_LEFT.0 | DT_VCENTER.0 | DT_SINGLELINE.0 | DT_END_ELLIPSIS.0,
                );
            } else {
                SelectObject(hdc, f_small);
                SetTextColor(hdc, rgb(p.text_muted));
                draw_text(
                    hdc,
                    crate::i18n::tr("Sin suficientes anuncios para estimar"),
                    (est_r.0 + 10, est_r.1, est_r.2 - 10, est_r.3),
                    DT_LEFT.0 | DT_VCENTER.0 | DT_SINGLELINE.0,
                );
            }
        }
        SearchStatus::Loading => {
            SelectObject(hdc, f_sub);
            SetTextColor(hdc, rgb(p.gold_bright));
            draw_text(
                hdc,
                "Consultando Trade 2 en vivo…",
                (est_r.0 + 10, est_r.1, est_r.2 - 10, est_r.3),
                DT_LEFT.0 | DT_VCENTER.0 | DT_SINGLELINE.0,
            );
        }
        SearchStatus::Error(err) => {
            SelectObject(hdc, f_small);
            SetTextColor(hdc, rgb(p.red));
            draw_text(
                hdc,
                err,
                (est_r.0 + 10, est_r.1, est_r.2 - 10, est_r.3),
                DT_LEFT.0 | DT_VCENTER.0 | DT_SINGLELINE.0 | DT_END_ELLIPSIS.0,
            );
        }
        SearchStatus::Idle => {
            if let Some(ref lp) = state.local_price.as_ref().filter(|l| l.is_ange_exchange) {
                SelectObject(hdc, f_small);
                SetTextColor(hdc, rgb(p.cyan_bright));
                draw_text(
                    hdc,
                    crate::i18n::tr("VENTA DIRECTA ANGE · poe.ninja"),
                    (est_r.0 + 10, est_r.1 + 4, est_r.2 - 10, est_r.1 + 18),
                    DT_LEFT.0 | DT_VCENTER.0 | DT_SINGLELINE.0,
                );
                let (u_div, u_ex, u_cha) = crate::theme::active_currency_format().labels();
                let main_p = if lp.div >= 1.0 {
                    format!("{:.2} {u_div}", lp.div)
                } else {
                    format!("{:.1} {u_ex}", lp.ex)
                };
                let f_big = mk_font(-20, FW_BOLD.0 as i32);
                SelectObject(hdc, f_big);
                SetTextColor(hdc, rgb(p.gold_bright));
                draw_text(
                    hdc,
                    &main_p,
                    (est_r.0 + 10, est_r.1 + 18, est_r.2 - 10, est_r.1 + 44 + f_delta),
                    DT_LEFT.0 | DT_VCENTER.0 | DT_SINGLELINE.0 | DT_END_ELLIPSIS.0,
                );
                let _ = DeleteObject(f_big);

                SelectObject(hdc, f_small);
                SetTextColor(hdc, rgb(p.text_soft));
                draw_text(
                    hdc,
                    &format!("{:.2} {u_div} / {:.1} {u_ex} / {:.1} {u_cha}", lp.div, lp.ex, lp.cha),
                    (est_r.0 + 10, est_r.3 - 20 - f_delta, est_r.2 - 10, est_r.3 - 3),
                    DT_LEFT.0 | DT_VCENTER.0 | DT_SINGLELINE.0,
                );
            } else {
                SelectObject(hdc, f_small);
                SetTextColor(hdc, rgb(p.text_muted));
                draw_text(
                    hdc,
                    crate::i18n::tr("Pulsa Buscar para calcular el precio recomendado"),
                    (est_r.0 + 10, est_r.1, est_r.2 - 10, est_r.3),
                    DT_LEFT.0 | DT_VCENTER.0 | DT_SINGLELINE.0,
                );
            }
        }
    }

    if cooldown_secs > 0 {
        SelectObject(hdc, f_small);
        SetTextColor(hdc, rgb(p.red));
        draw_text(
            hdc,
            &format!("Espera {cooldown_secs}s"),
            (btn_search.0, y - 2, btn_search.2, y + 12),
            DT_CENTER.0 | DT_VCENTER.0 | DT_SINGLELINE.0,
        );
        draw_round(hdc, btn_search, 7, p.card, p.border_subtle);
        SelectObject(hdc, f_sub);
        SetTextColor(hdc, rgb(p.text_faint));
        draw_text(hdc, crate::i18n::tr("Buscar"), btn_search, DT_CENTER.0 | DT_VCENTER.0 | DT_SINGLELINE.0);
    } else {
        draw_round(
            hdc,
            btn_search,
            7,
            if hover == Some(HitAction::RefreshSearch) { p.gold } else { p.card },
            p.gold,
        );
        SelectObject(hdc, f_sub);
        SetTextColor(
            hdc,
            rgb(if hover == Some(HitAction::RefreshSearch) { p.bg } else { p.gold_bright }),
        );
        draw_text(hdc, crate::i18n::tr("Buscar"), btn_search, DT_CENTER.0 | DT_VCENTER.0 | DT_SINGLELINE.0);
        hits.push((btn_search, HitAction::RefreshSearch));
    }

    let has_est = matches!(&state.search, SearchStatus::Done(r) if r.estimate.is_some());
    draw_round(
        hdc,
        btn_copy,
        7,
        if has_est && hover == Some(HitAction::CopyPrice) {
            p.cyan
        } else if has_est {
            p.cyan_fill
        } else {
            p.card
        },
        if has_est { p.cyan } else { p.border_subtle },
    );
    SelectObject(hdc, f_small);
    SetTextColor(
        hdc,
        rgb(if !has_est {
            p.text_faint
        } else if hover == Some(HitAction::CopyPrice) {
            p.bg
        } else {
            p.cyan_bright
        }),
    );
    draw_text(
        hdc,
        if state.copied_flash { crate::i18n::tr("¡Copiado!") } else { crate::i18n::tr("Copiar precio") },
        btn_copy,
        DT_CENTER.0 | DT_VCENTER.0 | DT_SINGLELINE.0,
    );
    if has_est {
        hits.push((btn_copy, HitAction::CopyPrice));
    }
    y += est_h + 6;

    // 3 Dropdown filter triggers: [Moneda ▾] [Compra ▾] [Antigüedad ▾]
    let dd_y = y;
    let dd_w = (cw - 28 - 12) / 3;
    let dd1_r = (14, dd_y, 14 + dd_w, dd_y + 26);
    let dd2_r = (14 + dd_w + 6, dd_y, 14 + dd_w * 2 + 6, dd_y + 26);
    let dd3_r = (14 + (dd_w + 6) * 2, dd_y, cw - 14, dd_y + 26);

    for (r, dd_kind, lbl) in [
        (dd1_r, OpenDropdown::Currency, format!("{} ▾", state.opts.currency.short_label())),
        (dd2_r, OpenDropdown::Mode, format!("{} ▾", state.opts.mode.short_label())),
        (dd3_r, OpenDropdown::Indexed, format!("{} ▾", state.opts.indexed.short_label())),
    ] {
        let is_open = state.open_dd == dd_kind;
        let is_h = hover == Some(HitAction::ToggleDropdown(dd_kind));
        draw_round(
            hdc,
            r,
            5,
            if is_open { p.cyan_fill } else if is_h { p.row_hov } else { p.input },
            if is_open { p.cyan } else { p.border },
        );
        SelectObject(hdc, f_small);
        SetTextColor(hdc, rgb(if is_open { p.cyan_bright } else { p.text }));
        draw_text(hdc, &lbl, (r.0 + 6, r.1, r.2 - 6, r.3), DT_CENTER.0 | DT_VCENTER.0 | DT_SINGLELINE.0 | DT_END_ELLIPSIS.0);
        hits.push((r, HitAction::ToggleDropdown(dd_kind)));
    }
    y += 32;

    if let Ok(mut g) = PC_STATE.lock() {
        if let Some(ref mut st) = *g {
            st.mods_split_y = y;
        }
    }

    // Results table card
    let res_r = (14, y, cw - 14, ch - 14);
    draw_round(hdc, res_r, 8, p.card, p.border_subtle);

    // Table column headers
    let hdr_y = res_r.1 + 4;
    SelectObject(hdc, f_small);
    SetTextColor(hdc, rgb(p.text_muted));
    draw_text(hdc, crate::i18n::tr("Precio"), (res_r.0 + 36, hdr_y, res_r.0 + 124, hdr_y + 18), DT_LEFT.0 | DT_VCENTER.0 | DT_SINGLELINE.0);
    draw_text(hdc, "iLvL", (res_r.0 + 124, hdr_y, res_r.0 + 158, hdr_y + 18), DT_CENTER.0 | DT_VCENTER.0 | DT_SINGLELINE.0);
    draw_text(hdc, "Q%", (res_r.0 + 158, hdr_y, res_r.0 + 190, hdr_y + 18), DT_CENTER.0 | DT_VCENTER.0 | DT_SINGLELINE.0);
    draw_text(hdc, crate::i18n::tr("Equiv."), (res_r.0 + 194, hdr_y, res_r.2 - 78, hdr_y + 18), DT_LEFT.0 | DT_VCENTER.0 | DT_SINGLELINE.0);
    draw_text(hdc, crate::i18n::tr("Listado"), (res_r.2 - 76, hdr_y, res_r.2 - 10, hdr_y + 18), DT_RIGHT.0 | DT_VCENTER.0 | DT_SINGLELINE.0);

    if let SearchStatus::Done(ref res) = state.search {
        if res.listings.is_empty() {
            SelectObject(hdc, f_body);
            SetTextColor(hdc, rgb(p.text_soft));
            draw_text(
                hdc,
                crate::i18n::tr("Sin anuncios con estos filtros. Prueba Amplio (-10%) o desmarca un afijo."),
                (res_r.0 + 12, hdr_y + 28, res_r.2 - 12, hdr_y + 54),
                DT_LEFT.0 | DT_VCENTER.0 | DT_SINGLELINE.0 | DT_END_ELLIPSIS.0,
            );
        } else {
            let row_h = 22 + f_delta * 2;
            let max_rows = ((res_r.3 - (hdr_y + 24)) / row_h).max(1) as usize;
            let start = state.list_scroll.min(res.listings.len().saturating_sub(1));
            for (ri, lst) in res.listings.iter().skip(start).take(max_rows).enumerate() {
                let abs_idx = start + ri;
                let ly = hdr_y + 22 + ri as i32 * row_h;
                let is_eye_h = hover == Some(HitAction::EyePreview(abs_idx));
                if ri % 2 == 1 || is_eye_h {
                    let row_bg = if is_eye_h { p.row_hov } else { p.row_alt };
                    draw_round(hdc, (res_r.0 + 6, ly, res_r.2 - 6, ly + row_h - 2), 4, row_bg, row_bg);
                }

                // Eye icon button at left of every row (hover to inspect exact Trade 2 item)
                let eye_r = (res_r.0 + 9, ly + 2, res_r.0 + 31, ly + row_h - 4);
                draw_eye_icon(
                    hdc,
                    eye_r,
                    is_eye_h,
                    if is_eye_h { p.gold_bright } else { p.text_muted },
                    if is_eye_h { p.gold_fill } else { p.input },
                );
                hits.push((eye_r, HitAction::EyePreview(abs_idx)));

                SelectObject(hdc, f_sub);
                SetTextColor(hdc, rgb(p.gold_bright));
                let unit_disp = crate::theme::fmt_cur_unit(&lst.price_currency);
                let p_str = if lst.price_amount.fract().abs() < 0.05 {
                    format!("{:.0}× {}", lst.price_amount, unit_disp)
                } else {
                    format!("{:.1}× {}", lst.price_amount, unit_disp)
                };
                draw_text(hdc, &p_str, (res_r.0 + 36, ly, res_r.0 + 124, ly + row_h - 2), DT_LEFT.0 | DT_VCENTER.0 | DT_SINGLELINE.0 | DT_END_ELLIPSIS.0);

                SelectObject(hdc, f_small);
                SetTextColor(hdc, rgb(p.text_soft));
                let ilvl_s = lst.ilvl.map(|v| v.to_string()).unwrap_or_else(|| "-".into());
                draw_text(hdc, &ilvl_s, (res_r.0 + 124, ly, res_r.0 + 158, ly + row_h - 2), DT_CENTER.0 | DT_VCENTER.0 | DT_SINGLELINE.0);

                let q_s = lst.quality.map(|v| format!("{v}%")).unwrap_or_else(|| "-".into());
                draw_text(hdc, &q_s, (res_r.0 + 158, ly, res_r.0 + 190, ly + row_h - 2), DT_CENTER.0 | DT_VCENTER.0 | DT_SINGLELINE.0);

                let eq_str = format_other_two_currencies(lst.price_amount, &lst.price_currency, &state.rates);
                SetTextColor(hdc, rgb(p.text_muted));
                draw_text(hdc, &eq_str, (res_r.0 + 194, ly, res_r.2 - 78, ly + row_h - 2), DT_LEFT.0 | DT_VCENTER.0 | DT_SINGLELINE.0 | DT_END_ELLIPSIS.0);

                SetTextColor(hdc, rgb(p.text_muted));
                draw_text(hdc, &format!("hace {}", lst.indexed_ago), (res_r.2 - 76, ly, res_r.2 - 10, ly + row_h - 2), DT_RIGHT.0 | DT_VCENTER.0 | DT_SINGLELINE.0);
            }
        }
    } else if matches!(state.search, SearchStatus::Idle) {
        if let Some(ref lp) = state.local_price.as_ref().filter(|l| l.is_ange_exchange) {
            let cy = (res_r.1 + res_r.3) / 2;
            let banner = (res_r.0 + 28, (cy - 68).max(res_r.1 + 14), res_r.2 - 28, (cy + 68).min(res_r.3 - 14));
            draw_round(hdc, banner, 10, p.gold_fill, p.gold);

            let badge = (banner.0 + 96, banner.1 + 12, banner.2 - 96, banner.1 + 34);
            draw_round(hdc, badge, 6, p.cyan_fill, p.cyan);
            SelectObject(hdc, f_small);
            SetTextColor(hdc, rgb(p.cyan_bright));
            draw_text(hdc, crate::i18n::tr("VENTA DIRECTA ANGE"), badge, DT_CENTER.0 | DT_VCENTER.0 | DT_SINGLELINE.0);

            let (u_div, u_ex, u_cha) = crate::theme::active_currency_format().labels();
            let main_p = if lp.div >= 1.0 {
                format!("{:.2} {u_div}", lp.div)
            } else {
                format!("{:.1} {u_ex}", lp.ex)
            };
            let f_hero = mk_font(-30, FW_BOLD.0 as i32);
            SelectObject(hdc, f_hero);
            SetTextColor(hdc, rgb(p.gold_bright));
            draw_text(
                hdc,
                &main_p,
                (banner.0 + 16, banner.1 + 40, banner.2 - 16, banner.1 + 78 + f_delta),
                DT_CENTER.0 | DT_VCENTER.0 | DT_SINGLELINE.0,
            );
            let _ = DeleteObject(f_hero);

            let stack = state.item.as_ref().map(|i| i.stack_size.max(1)).unwrap_or(1);
            if stack > 1 {
                SelectObject(hdc, f_small);
                SetTextColor(hdc, rgb(p.text_soft));
                draw_text(
                    hdc,
                    &format!("Unidad: {:.2} {u_div} · {:.1} {u_ex} · {:.1} {u_cha}", lp.div, lp.ex, lp.cha),
                    (banner.0 + 12, banner.1 + 82, banner.2 - 12, banner.1 + 102),
                    DT_CENTER.0 | DT_VCENTER.0 | DT_SINGLELINE.0 | DT_END_ELLIPSIS.0,
                );
                SelectObject(hdc, f_sub);
                SetTextColor(hdc, rgb(p.gold_bright));
                draw_text(
                    hdc,
                    &format!("Stack ×{}: {:.2} {u_div} / {:.0} {u_ex}", stack, lp.div * stack as f64, lp.ex * stack as f64),
                    (banner.0 + 12, banner.1 + 102, banner.2 - 12, banner.3 - 8),
                    DT_CENTER.0 | DT_VCENTER.0 | DT_SINGLELINE.0 | DT_END_ELLIPSIS.0,
                );
            } else {
                SelectObject(hdc, f_sub);
                SetTextColor(hdc, rgb(p.text));
                draw_text(
                    hdc,
                    &format!("{:.2} {u_div}  ·  {:.1} {u_ex}  ·  {:.1} {u_cha}   (poe.ninja)", lp.div, lp.ex, lp.cha),
                    (banner.0 + 12, banner.1 + 86, banner.2 - 12, banner.3 - 12),
                    DT_CENTER.0 | DT_VCENTER.0 | DT_SINGLELINE.0 | DT_END_ELLIPSIS.0,
                );
            }
        }
    }

    // Floating dropdown menu overlay (drawn LAST so it sits cleanly on top of the table!)
    if state.open_dd != OpenDropdown::None {
        // Put dropdown hits FIRST by replacing/prepending so clicks hit the menu, not rows behind
        let mut dd_hits: Vec<((i32, i32, i32, i32), HitAction)> = Vec::new();
        let (menu_x, menu_w, items): (i32, i32, Vec<(String, bool, HitAction)>) = match state.open_dd {
            OpenDropdown::Currency => (
                dd1_r.0,
                206,
                CurrencyFilter::ALL
                    .iter()
                    .enumerate()
                    .map(|(i, &c)| (c.label().to_string(), state.opts.currency == c, HitAction::PickCurrency(i)))
                    .collect(),
            ),
            OpenDropdown::Mode => (
                dd2_r.0 - 20,
                218,
                SearchMode::ALL
                    .iter()
                    .enumerate()
                    .map(|(i, &m)| (m.label().to_string(), state.opts.mode == m, HitAction::PickMode(i)))
                    .collect(),
            ),
            OpenDropdown::Indexed => (
                (cw - 14 - 196).max(14),
                196,
                IndexedFilter::ALL
                    .iter()
                    .enumerate()
                    .map(|(i, &ix)| (ix.label().to_string(), state.opts.indexed == ix, HitAction::PickIndexed(i)))
                    .collect(),
            ),
            OpenDropdown::None => (0, 0, Vec::new()),
        };
        let item_h = 24;
        let menu_r = (menu_x, dd_y + 28, menu_x + menu_w, dd_y + 34 + items.len() as i32 * item_h);
        draw_round(hdc, menu_r, 6, p.sidebar, p.gold);
        for (idx, (lbl, is_sel, act)) in items.into_iter().enumerate() {
            let ir = (menu_r.0 + 4, menu_r.1 + 3 + idx as i32 * item_h, menu_r.2 - 4, menu_r.1 + 3 + (idx as i32 + 1) * item_h - 1);
            let is_h = hover == Some(act);
            if is_sel || is_h {
                draw_round(hdc, ir, 4, if is_h { p.row_hov } else { p.gold_fill }, if is_sel { p.gold } else { p.border_subtle });
            }
            SelectObject(hdc, f_small);
            SetTextColor(hdc, rgb(if is_sel { p.gold_bright } else { p.text }));
            let text_lbl = if is_sel { format!("✓ {lbl}") } else { format!("   {lbl}") };
            draw_text(hdc, &text_lbl, (ir.0 + 6, ir.1, ir.2 - 6, ir.3), DT_LEFT.0 | DT_VCENTER.0 | DT_SINGLELINE.0);
            dd_hits.push((ir, act));
        }
        dd_hits.extend(hits);
        hits = dd_hits;
    }

    *PC_HITS.lock().unwrap() = hits.clone();

    if let Some(focused_act) = *PC_FOCUS.lock().unwrap() {
        if let Some((r, _)) = hits.iter().find(|(_, a)| *a == focused_act) {
            let fr = (
                (r.0 - 2).max(1),
                (r.1 - 2).max(1),
                (r.2 + 2).min(cw - 1),
                (r.3 + 2).min(ch - 1),
            );
            let ring_br = CreateSolidBrush(rgb((255, 224, 110)));
            let top = RECT { left: fr.0, top: fr.1, right: fr.2, bottom: fr.1 + 2 };
            let bot = RECT { left: fr.0, top: fr.3 - 2, right: fr.2, bottom: fr.3 };
            let lft = RECT { left: fr.0, top: fr.1, right: fr.0 + 2, bottom: fr.3 };
            let rgt = RECT { left: fr.2 - 2, top: fr.1, right: fr.2, bottom: fr.3 };
            let _ = FillRect(hdc, &top, ring_br);
            let _ = FillRect(hdc, &bot, ring_br);
            let _ = FillRect(hdc, &lft, ring_br);
            let _ = FillRect(hdc, &rgt, ring_br);
            let _ = DeleteObject(ring_br);
        }
    }

    let _ = BitBlt(hdc_win, 0, 0, cw, ch, hdc, 0, 0, SRCCOPY);
    SelectObject(hdc, old_font);
    SelectObject(hdc, old_bmp);
    let _ = DeleteObject(f_title);
    let _ = DeleteObject(f_sub);
    let _ = DeleteObject(f_body);
    let _ = DeleteObject(f_small);
    let _ = DeleteObject(bmp);
    let _ = DeleteDC(hdc);
    let _ = EndPaint(hwnd, &ps);
}

unsafe extern "system" fn pc_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_APP_SHOW_PC => {
            hide_preview_window();
            *PC_FOCUS.lock().unwrap() = None;
            *PC_OPENED_AT.lock().unwrap() = Some(std::time::Instant::now());
            reposition_popup_beside_inventory(hwnd);
            PC_VISIBLE.store(true, Ordering::SeqCst);
            let _ = InvalidateRect(hwnd, None, false);
            LRESULT(0)
        }
        WM_APP_HIDE_PC => {
            let had_dd = PC_STATE
                .lock()
                .ok()
                .and_then(|mut g| {
                    g.as_mut().map(|s| {
                        let open = s.open_dd != OpenDropdown::None;
                        s.open_dd = OpenDropdown::None;
                        open
                    })
                })
                .unwrap_or(false);
            if had_dd {
                *PC_FOCUS.lock().unwrap() = None;
                let _ = InvalidateRect(hwnd, None, false);
            } else {
                hide_preview_window();
                *PC_FOCUS.lock().unwrap() = None;
                PC_VISIBLE.store(false, Ordering::SeqCst);
                let _ = ShowWindow(hwnd, SW_HIDE);
            }
            LRESULT(0)
        }
        WM_APP_PAD_NAV => {
            step_gamepad_focus(hwnd, wparam.0 as u8);
            LRESULT(0)
        }
        WM_APP_PAD_ACTIVATE => {
            let focused = *PC_FOCUS.lock().unwrap();
            if let Some(act) = focused {
                execute_hit_action(hwnd, act, true)
            } else {
                step_gamepad_focus(hwnd, 2);
                LRESULT(0)
            }
        }
        WM_APP_REFRESH_PC => {
            let _ = InvalidateRect(hwnd, None, false);
            let pv_raw = PREVIEW_HWND.load(Ordering::SeqCst);
            if pv_raw != 0 {
                let _ = InvalidateRect(HWND(pv_raw as *mut _), None, false);
            }
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            paint_popup(hwnd);
            LRESULT(0)
        }
        WM_KEYDOWN => {
            if wparam.0 == 0x1B {
                let had_dd = PC_STATE
                    .lock()
                    .ok()
                    .and_then(|mut g| {
                        g.as_mut().map(|s| {
                            let open = s.open_dd != OpenDropdown::None;
                            s.open_dd = OpenDropdown::None;
                            open
                        })
                    })
                    .unwrap_or(false);
                if had_dd {
                    let _ = InvalidateRect(hwnd, None, false);
                } else {
                    hide_preview_window();
                    PC_VISIBLE.store(false, Ordering::SeqCst);
                    let _ = ShowWindow(hwnd, SW_HIDE);
                }
            }
            LRESULT(0)
        }
        WM_SETCURSOR => {
            if PC_HOVER.lock().unwrap().is_some() {
                if let Ok(cur) = LoadCursorW(None, IDC_HAND) {
                    SetCursor(cur);
                    return LRESULT(1);
                }
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_MOUSEMOVE => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let found = PC_HITS
                .lock()
                .unwrap()
                .iter()
                .find(|(r, _)| pt_in(x, y, *r))
                .map(|(_, a)| *a);
            let mut hv = PC_HOVER.lock().unwrap();
            if *hv != found {
                *hv = found;
                drop(hv);
                *PC_FOCUS.lock().unwrap() = None;
                if let Some(HitAction::EyePreview(idx)) = found {
                    show_preview_for_listing(hwnd, idx);
                } else {
                    hide_preview_window();
                }
                let _ = InvalidateRect(hwnd, None, false);
            }
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) as u16) as i16;
            let mut pt = windows::Win32::Foundation::POINT {
                x: (lparam.0 & 0xFFFF) as i16 as i32,
                y: ((lparam.0 >> 16) & 0xFFFF) as i16 as i32,
            };
            let _ = windows::Win32::Graphics::Gdi::ScreenToClient(hwnd, &mut pt);
            if let Ok(mut guard) = PC_STATE.lock() {
                if let Some(ref mut st) = *guard {
                    if pt.y >= st.mods_split_y {
                        if let SearchStatus::Done(ref res) = st.search {
                            let max_sc = res.listings.len().saturating_sub(5);
                            if delta < 0 && st.list_scroll < max_sc {
                                st.list_scroll += 1;
                            } else if delta > 0 && st.list_scroll > 0 {
                                st.list_scroll -= 1;
                            }
                        }
                    } else if let Some(ref it) = st.item {
                        let max_sc = it.mods.len().saturating_sub(MAX_VISIBLE_MODS);
                        if delta < 0 && st.mod_scroll < max_sc {
                            st.mod_scroll += 1;
                        } else if delta > 0 && st.mod_scroll > 0 {
                            st.mod_scroll -= 1;
                        }
                    }
                }
            }
            let _ = InvalidateRect(hwnd, None, false);
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let act = PC_HITS
                .lock()
                .unwrap()
                .iter()
                .find(|(r, _)| pt_in(x, y, *r))
                .map(|(_, a)| *a);

            let Some(action) = act else {
                // Grabbing the top header bar drags the popup smoothly
                if y <= 46 {
                    hide_preview_window();
                    let _ = ReleaseCapture();
                    let _ = SendMessageW(hwnd, WM_NCLBUTTONDOWN, WPARAM(HTCAPTION as usize), LPARAM(0));
                    return LRESULT(0);
                }
                // Clicking outside open dropdown closes it
                if let Ok(mut guard) = PC_STATE.lock() {
                    if let Some(ref mut st) = *guard {
                        if st.open_dd != OpenDropdown::None {
                            st.open_dd = OpenDropdown::None;
                            drop(guard);
                            let _ = InvalidateRect(hwnd, None, false);
                        }
                    }
                }
                return LRESULT(0);
            };

            *PC_FOCUS.lock().unwrap() = None;
            execute_hit_action(hwnd, action, false)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

/// Pure 2D spatial focus selector for WCAG-style D-Pad / joystick navigation.
pub fn spatial_next_focus(rects: &[(i32, i32, i32, i32)], cur_idx: usize, dir: u8) -> usize {
    if rects.is_empty() || cur_idx >= rects.len() {
        return 0;
    }
    let cur = rects[cur_idx];
    let cur_cx = (cur.0 + cur.2) as f64 * 0.5;
    let cur_cy = (cur.1 + cur.3) as f64 * 0.5;

    let mut best: Option<(usize, f64)> = None;
    for (i, &(l, t, r, b)) in rects.iter().enumerate() {
        if i == cur_idx {
            continue;
        }
        let cx = (l + r) as f64 * 0.5;
        let cy = (t + b) as f64 * 0.5;
        let dx = cx - cur_cx;
        let dy = cy - cur_cy;
        let score = match dir {
            1 if cy < cur_cy - 4.0 => Some(-dy + 2.5 * dx.abs()),
            2 if cy > cur_cy + 4.0 => Some(dy + 2.5 * dx.abs()),
            3 if dy.abs() <= 16.0 && cx < cur_cx - 4.0 => Some(-dx + 3.0 * dy.abs()),
            4 if dy.abs() <= 16.0 && cx > cur_cx + 4.0 => Some(dx + 3.0 * dy.abs()),
            _ => None,
        };
        if let Some(sc) = score {
            if best.map_or(true, |(_, b_sc)| sc < b_sc) {
                best = Some((i, sc));
            }
        }
    }
    if let Some((idx, _)) = best {
        return idx;
    }
    match dir {
        1 | 3 => {
            if cur_idx == 0 {
                rects.len() - 1
            } else {
                cur_idx - 1
            }
        }
        _ => (cur_idx + 1) % rects.len(),
    }
}

unsafe fn step_gamepad_focus(hwnd: HWND, dir: u8) {
    let hits = PC_HITS.lock().unwrap().clone();
    if hits.is_empty() {
        return;
    }
    let open_dd = PC_STATE
        .lock()
        .ok()
        .and_then(|g| g.as_ref().map(|s| s.open_dd))
        .unwrap_or(OpenDropdown::None);

    if open_dd != OpenDropdown::None {
        let dd_items: Vec<HitAction> = hits
            .iter()
            .filter_map(|(_, a)| match a {
                HitAction::PickCurrency(_) | HitAction::PickMode(_) | HitAction::PickIndexed(_) => {
                    Some(*a)
                }
                _ => None,
            })
            .collect();
        if !dd_items.is_empty() {
            let cur = *PC_FOCUS.lock().unwrap();
            let pos = cur.and_then(|c| dd_items.iter().position(|&a| a == c));
            let next = match pos {
                None => dd_items[0],
                Some(i) => {
                    if dir == 1 || dir == 3 {
                        dd_items[if i == 0 { dd_items.len() - 1 } else { i - 1 }]
                    } else {
                        dd_items[(i + 1) % dd_items.len()]
                    }
                }
            };
            *PC_FOCUS.lock().unwrap() = Some(next);
            hide_preview_window();
            let _ = InvalidateRect(hwnd, None, false);
            return;
        }
    }

    let cur_opt = *PC_FOCUS.lock().unwrap();

    // Auto-scroll visible mods or listings when stepping past the edge
    if let Some(cur_act) = cur_opt {
        if dir == 1 || dir == 2 {
            if let Ok(mut guard) = PC_STATE.lock() {
                if let Some(ref mut st) = *guard {
                    match cur_act {
                        HitAction::ToggleMod(idx) | HitAction::DecMod(idx) | HitAction::IncMod(idx) => {
                            if let Some(ref it) = st.item {
                                let max_sc = it.mods.len().saturating_sub(MAX_VISIBLE_MODS);
                                if dir == 1 && idx == st.mod_scroll && st.mod_scroll > 0 {
                                    st.mod_scroll -= 1;
                                    let next_idx = idx - 1;
                                    let next_act = match cur_act {
                                        HitAction::ToggleMod(_) => HitAction::ToggleMod(next_idx),
                                        HitAction::DecMod(_) => HitAction::DecMod(next_idx),
                                        _ => HitAction::IncMod(next_idx),
                                    };
                                    *PC_FOCUS.lock().unwrap() = Some(next_act);
                                    hide_preview_window();
                                    drop(guard);
                                    let _ = InvalidateRect(hwnd, None, false);
                                    return;
                                }
                                let last_vis = (st.mod_scroll + MAX_VISIBLE_MODS).min(it.mods.len()).saturating_sub(1);
                                if dir == 2 && idx == last_vis && st.mod_scroll < max_sc {
                                    st.mod_scroll += 1;
                                    let next_idx = idx + 1;
                                    let next_act = match cur_act {
                                        HitAction::ToggleMod(_) => HitAction::ToggleMod(next_idx),
                                        HitAction::DecMod(_) => HitAction::DecMod(next_idx),
                                        _ => HitAction::IncMod(next_idx),
                                    };
                                    *PC_FOCUS.lock().unwrap() = Some(next_act);
                                    hide_preview_window();
                                    drop(guard);
                                    let _ = InvalidateRect(hwnd, None, false);
                                    return;
                                }
                            }
                        }
                        HitAction::EyePreview(idx) => {
                            if let SearchStatus::Done(ref res) = st.search {
                                let max_sc = res.listings.len().saturating_sub(5);
                                if dir == 1 && idx == st.list_scroll && st.list_scroll > 0 {
                                    st.list_scroll -= 1;
                                    let next_act = HitAction::EyePreview(idx - 1);
                                    *PC_FOCUS.lock().unwrap() = Some(next_act);
                                    drop(guard);
                                    show_preview_for_listing(hwnd, idx - 1);
                                    let _ = InvalidateRect(hwnd, None, false);
                                    return;
                                }
                                let last_vis = (st.list_scroll + 5).min(res.listings.len()).saturating_sub(1);
                                if dir == 2 && idx == last_vis && st.list_scroll < max_sc {
                                    st.list_scroll += 1;
                                    let next_act = HitAction::EyePreview(idx + 1);
                                    *PC_FOCUS.lock().unwrap() = Some(next_act);
                                    drop(guard);
                                    show_preview_for_listing(hwnd, idx + 1);
                                    let _ = InvalidateRect(hwnd, None, false);
                                    return;
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
    }

    let next_act = match cur_opt.and_then(|c| hits.iter().position(|(_, a)| *a == c)) {
        None => hits
            .iter()
            .find(|(_, a)| matches!(a, HitAction::ToggleMod(_)))
            .map(|(_, a)| *a)
            .unwrap_or(hits[0].1),
        Some(cur_idx) => {
            let rects: Vec<(i32, i32, i32, i32)> = hits.iter().map(|(r, _)| *r).collect();
            let next_idx = spatial_next_focus(&rects, cur_idx, dir);
            hits[next_idx].1
        }
    };

    *PC_FOCUS.lock().unwrap() = Some(next_act);
    if let HitAction::EyePreview(idx) = next_act {
        show_preview_for_listing(hwnd, idx);
    } else {
        hide_preview_window();
    }
    let _ = InvalidateRect(hwnd, None, false);
}

unsafe fn execute_hit_action(hwnd: HWND, action: HitAction, from_gamepad: bool) -> LRESULT {

            let mut trigger_search = false;
            match action {
                HitAction::Close => {
                    hide_preview_window();
                    *PC_FOCUS.lock().unwrap() = None;
                    PC_VISIBLE.store(false, Ordering::SeqCst);
                    let _ = ShowWindow(hwnd, SW_HIDE);
                    return LRESULT(0);
                }
                HitAction::RefreshTop | HitAction::RefreshSearch => {
                    hide_preview_window();
                    trigger_search = true;
                }
                HitAction::CopyPrice => {
                    let note = PC_STATE.lock().ok().and_then(|mut g| {
                        g.as_mut().and_then(|s| match &s.search {
                            SearchStatus::Done(r) => {
                                let t = r.estimate.as_ref().map(|e| e.copy_price_text.clone());
                                if t.is_some() {
                                    s.copied_flash = true;
                                }
                                t
                            }
                            _ => None,
                        })
                    });
                    if let Some(txt) = note {
                        let _ = copy_text_to_clipboard(&txt);
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                    return LRESULT(0);
                }
                HitAction::OpenBrowser => {
                    let url = PC_STATE.lock().ok().and_then(|g| {
                        g.as_ref().and_then(|s| match &s.search {
                            SearchStatus::Done(r) => Some(r.trade_url.clone()),
                            _ => None,
                        })
                    });
                    if let Some(u) = url {
                        open_url_in_browser(&u);
                    }
                    return LRESULT(0);
                }
                other => {
                    if let Ok(mut guard) = PC_STATE.lock() {
                        if let Some(ref mut st) = *guard {
                            match other {
                                HitAction::ToggleDropdown(dd) => {
                                    let opening = st.open_dd != dd;
                                    st.open_dd = if opening { dd } else { OpenDropdown::None };
                                    if from_gamepad && opening {
                                        let first_item = match dd {
                                            OpenDropdown::Currency => HitAction::PickCurrency(0),
                                            OpenDropdown::Mode => HitAction::PickMode(0),
                                            OpenDropdown::Indexed => HitAction::PickIndexed(0),
                                            OpenDropdown::None => HitAction::ToggleDropdown(dd),
                                        };
                                        *PC_FOCUS.lock().unwrap() = Some(first_item);
                                    }
                                }
                                HitAction::PickCurrency(i) => {
                                    if let Some(&c) = CurrencyFilter::ALL.get(i) {
                                        st.opts.currency = c;
                                        st.open_dd = OpenDropdown::None;
                                        if from_gamepad {
                                            *PC_FOCUS.lock().unwrap() = Some(HitAction::ToggleDropdown(OpenDropdown::Currency));
                                        }
                                        trigger_search = true;
                                    }
                                }
                                HitAction::PickMode(i) => {
                                    if let Some(&m) = SearchMode::ALL.get(i) {
                                        st.opts.mode = m;
                                        st.open_dd = OpenDropdown::None;
                                        if from_gamepad {
                                            *PC_FOCUS.lock().unwrap() = Some(HitAction::ToggleDropdown(OpenDropdown::Mode));
                                        }
                                        trigger_search = true;
                                    }
                                }
                                HitAction::PickIndexed(i) => {
                                    if let Some(&ix) = IndexedFilter::ALL.get(i) {
                                        st.opts.indexed = ix;
                                        st.open_dd = OpenDropdown::None;
                                        if from_gamepad {
                                            *PC_FOCUS.lock().unwrap() = Some(HitAction::ToggleDropdown(OpenDropdown::Indexed));
                                        }
                                        trigger_search = true;
                                    }
                                }
                                HitAction::PickUnidCandidate(idx) => {
                                    if let Some(cand) = st.unid_candidates.get(idx).cloned() {
                                        st.unid_candidates.clear();
                                        if let Some(ref mut it) = st.item {
                                            it.selected_unique_name = Some(cand.name.clone());
                                            it.selected_unique_icon_key = cand.icon_key.clone();
                                        }
                                        *PC_FOCUS.lock().unwrap() = None;
                                        trigger_search = true;
                                    }
                                }
                                HitAction::PickUnidAll => {
                                    st.unid_candidates.clear();
                                    *PC_FOCUS.lock().unwrap() = None;
                                    trigger_search = true;
                                }
                                HitAction::Preset(pr) => {
                                    st.active_preset = pr;
                                    st.open_dd = OpenDropdown::None;
                                    if let Some(ref mut it) = st.item {
                                        it.apply_preset(pr);
                                    }
                                }
                                HitAction::ToggleBase => {
                                    if let Some(ref mut it) = st.item {
                                        it.filter_base = !it.filter_base;
                                    }
                                }
                                HitAction::ToggleIlvl => {
                                    if let Some(ref mut it) = st.item {
                                        it.filter_ilvl = !it.filter_ilvl;
                                    }
                                }
                                HitAction::ToggleSockets => {
                                    if let Some(ref mut it) = st.item {
                                        it.filter_sockets = !it.filter_sockets;
                                    }
                                }
                                HitAction::ToggleQuality => {
                                    if let Some(ref mut it) = st.item {
                                        it.filter_quality = !it.filter_quality;
                                    }
                                }
                                HitAction::ToggleArmour => {
                                    if let Some(ref mut it) = st.item {
                                        it.filter_armour = !it.filter_armour;
                                    }
                                }
                                HitAction::ToggleEvasion => {
                                    if let Some(ref mut it) = st.item {
                                        it.filter_evasion = !it.filter_evasion;
                                    }
                                }
                                HitAction::ToggleEs => {
                                    if let Some(ref mut it) = st.item {
                                        it.filter_es = !it.filter_es;
                                    }
                                }
                                HitAction::ToggleDps => {
                                    if let Some(ref mut it) = st.item {
                                        it.filter_dps = !it.filter_dps;
                                    }
                                }
                                HitAction::CycleCorrupted => {
                                    if let Some(ref mut it) = st.item {
                                        it.filter_corrupted = it.filter_corrupted.next();
                                    }
                                }
                                HitAction::CycleIdentified => {
                                    if let Some(ref mut it) = st.item {
                                        it.filter_identified = it.filter_identified.next();
                                    }
                                }
                                HitAction::CycleRarity => {
                                    if let Some(ref mut it) = st.item {
                                        it.filter_rarity = it.filter_rarity.next();
                                    }
                                }
                                HitAction::ToggleMutated => {
                                    if let Some(ref mut it) = st.item {
                                        it.filter_mutated = !it.filter_mutated;
                                    }
                                }
                                HitAction::CycleEmptyPrefixes => {
                                    if let Some(ref mut it) = st.item {
                                        let max_s = crate::item_price_check::max_affix_slots_for_class(&it.item_class);
                                        it.filter_empty_prefixes = match it.filter_empty_prefixes {
                                            None => Some(1),
                                            Some(n) if n < max_s => Some(n + 1),
                                            _ => None,
                                        };
                                    }
                                }
                                HitAction::CycleEmptySuffixes => {
                                    if let Some(ref mut it) = st.item {
                                        let max_s = crate::item_price_check::max_affix_slots_for_class(&it.item_class);
                                        it.filter_empty_suffixes = match it.filter_empty_suffixes {
                                            None => Some(1),
                                            Some(n) if n < max_s => Some(n + 1),
                                            _ => None,
                                        };
                                    }
                                }
                                HitAction::ToggleMod(idx) => {
                                    if let Some(ref mut it) = st.item {
                                        if let Some(m) = it.mods.get_mut(idx) {
                                            m.enabled = !m.enabled;
                                        }
                                    }
                                }
                                HitAction::DecMod(idx) => {
                                    if let Some(ref mut it) = st.item {
                                        if let Some(m) = it.mods.get_mut(idx) {
                                            if let Some(ref mut v) = m.min_filter {
                                                let step = (*v * 0.05).abs().max(1.0).round();
                                                *v = (*v - step).max(0.0);
                                            }
                                        }
                                    }
                                }
                                HitAction::IncMod(idx) => {
                                    if let Some(ref mut it) = st.item {
                                        if let Some(m) = it.mods.get_mut(idx) {
                                            if let Some(ref mut v) = m.min_filter {
                                                let step = (*v * 0.05).abs().max(1.0).round();
                                                *v += step;
                                            }
                                        }
                                    }
                                }
                                _ => {}
                            }
                        }
                    }
                }
            }

            if trigger_search {
                spawn_trade2_search();
            } else {
                let _ = InvalidateRect(hwnd, None, false);
            }
            LRESULT(0)
}

#[cfg(test)]
mod tests {
    use super::spatial_next_focus;

    #[test]
    fn test_spatial_next_focus_navigation() {
        // Two rows of 3 controls each:
        // Row 1: [0] (10,10,90,30), [1] (100,10,180,30), [2] (190,10,270,30)
        // Row 2: [3] (10,50,90,70), [4] (100,50,180,70), [5] (190,50,270,70)
        let rects = vec![
            (10, 10, 90, 30),
            (100, 10, 180, 30),
            (190, 10, 270, 30),
            (10, 50, 90, 70),
            (100, 50, 180, 70),
            (190, 50, 270, 70),
        ];
        // Right from [0] -> [1]
        assert_eq!(spatial_next_focus(&rects, 0, 4), 1);
        // Down from [1] -> [4]
        assert_eq!(spatial_next_focus(&rects, 1, 2), 4);
        // Left from [4] -> [3]
        assert_eq!(spatial_next_focus(&rects, 4, 3), 3);
        // Up from [5] -> [2]
        assert_eq!(spatial_next_focus(&rects, 5, 1), 2);
    }
}
