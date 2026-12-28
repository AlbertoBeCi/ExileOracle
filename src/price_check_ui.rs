//! Interactive Win32 GDI floating popup for `Ctrl+D` single-item Price Check (PoE Overlay II style).
//! - Always docks cleanly to the left of the in-game Inventory panel (never covers inventory slots).
//! - Supports clickable property filters, P/S tier badges, pseudo-stats, 3 search presets,
//!   Estimated Value box, 3 dropdowns (Currency, Buy Mode [default: Instant Buyout Only], Indexed Time),
//!   and a scrollable 20-listing results table (Precio, iLvL, Q%, Cuenta, Listado).
//! - Fully themed (Obsidiana Clásica & Sakura Kawaii Dark).

use crate::item_price_check::{
    copy_text_to_clipboard, query_trade2_for_item, CurrencyFilter, IndexedFilter, ItemRarity,
    LocalPriceMatch, ModKind, ParsedItem, SearchMode, SearchOptions, SearchPreset,
    TradeSearchResult,
};
use crate::prices::{format_div_ex_cha, CurrencyRates};
use crate::theme::{active_font_family, apply_font_weight, palette, scale_font_height};
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::Mutex;
use std::thread;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, CreateFontW, CreatePen,
    CreateSolidBrush, DeleteDC, DeleteObject, DrawTextW, EndPaint, FillRect, InvalidateRect,
    RoundRect, SelectObject, SetBkMode, SetTextColor, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS,
    DEFAULT_CHARSET, DEFAULT_PITCH, DT_CENTER, DT_END_ELLIPSIS, DT_LEFT, DT_NOPREFIX, DT_RIGHT,
    DT_SINGLELINE, DT_VCENTER, DT_WORDBREAK, FF_DONTCARE, FW_BOLD, FW_NORMAL, FW_SEMIBOLD, HDC,
    HFONT, OUT_DEFAULT_PRECIS, PAINTSTRUCT, PS_SOLID, SRCCOPY, TRANSPARENT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, GetClientRect, GetSystemMetrics, LoadCursorW, PostMessageW,
    RegisterClassExW, SendMessageW, SetCursor, SetForegroundWindow, SetWindowPos, ShowWindow,
    HTCAPTION, HWND_TOPMOST, IDC_HAND, SM_CXSCREEN, SM_CYSCREEN, SWP_SHOWWINDOW, SW_HIDE, WM_APP,
    WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDOWN, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_NCLBUTTONDOWN,
    WM_PAINT, WM_SETCURSOR, WNDCLASSEXW, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

const WM_APP_SHOW_PC: u32 = WM_APP + 30;
const WM_APP_REFRESH_PC: u32 = WM_APP + 31;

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
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HitAction {
    Close,
    OpenBrowser,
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
    Preset(SearchPreset),
    ToggleDropdown(OpenDropdown),
    PickCurrency(usize),
    PickMode(usize),
    PickIndexed(usize),
    ToggleMod(usize),
    DecMod(usize),
    IncMod(usize),
}

static PC_HWND: AtomicIsize = AtomicIsize::new(0);
static PC_STATE: Mutex<Option<PopupState>> = Mutex::new(None);
static PC_HITS: Mutex<Vec<((i32, i32, i32, i32), HitAction)>> = Mutex::new(Vec::new());
static PC_HOVER: Mutex<Option<HitAction>> = Mutex::new(None);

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
    let br = CreateSolidBrush(rgb(fill));
    let pen = CreatePen(PS_SOLID, 1, rgb(border));
    let ob = SelectObject(hdc, br);
    let op = SelectObject(hdc, pen);
    let _ = RoundRect(hdc, r.0, r.1, r.2, r.3, rad, rad);
    SelectObject(hdc, ob);
    SelectObject(hdc, op);
    let _ = DeleteObject(br);
    let _ = DeleteObject(pen);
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
            w!("RunePOE2 Price Check"),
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
        Ok(())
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

/// Shows the Price Check popup docked right to the left of the Inventory panel.
pub fn show_price_check_popup(
    item: ParsedItem,
    local_price: Option<LocalPriceMatch>,
    league: String,
    rates: CurrencyRates,
    auto_search_trade2: bool,
) {
    // Preserve user's last dropdown choices (default: Instant Buyout Only)
    let prev_opts = PC_STATE
        .lock()
        .ok()
        .and_then(|g| g.as_ref().map(|s| s.opts))
        .unwrap_or_default();

    let state = PopupState {
        item: Some(item),
        local_price,
        league,
        rates,
        opts: prev_opts,
        active_preset: SearchPreset::QuickPrice,
        open_dd: OpenDropdown::None,
        search: if auto_search_trade2 {
            SearchStatus::Loading
        } else {
            SearchStatus::Idle
        },
        mod_scroll: 0,
        list_scroll: 0,
        mods_split_y: 360,
        copied_flash: false,
    };
    *PC_STATE.lock().unwrap() = Some(state);

    let raw = PC_HWND.load(Ordering::SeqCst);
    if raw != 0 {
        unsafe {
            let _ = PostMessageW(HWND(raw as *mut _), WM_APP_SHOW_PC, WPARAM(0), LPARAM(0));
        }
    }

    if auto_search_trade2 {
        spawn_trade2_search();
    }
}

fn spawn_trade2_search() {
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
        if let Ok(mut guard) = PC_STATE.lock() {
            if let Some(ref mut st) = *guard {
                st.search = match res {
                    Ok(r) => SearchStatus::Done(r),
                    Err(e) => SearchStatus::Error(e),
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
    let bg_br = CreateSolidBrush(rgb(p.bg));
    FillRect(hdc, &rc, bg_br);
    let _ = DeleteObject(bg_br);
    draw_round(hdc, (0, 0, cw - 1, ch - 1), 10, p.bg, p.gold);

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
    let close_r = (cw - 34, 10, cw - 10, 34);
    let ref_r = (cw - 62, 10, cw - 38, 34);
    let open_r = (cw - 146, 10, cw - 66, 34);
    hits.push((close_r, HitAction::Close));
    hits.push((ref_r, HitAction::RefreshSearch));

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
        if hover == Some(HitAction::RefreshSearch) { p.row_hov } else { p.card },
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
    if let Some(rl) = item.req_level {
        sub.push_str(&format!(" · Req Lv {rl}"));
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

    // Phase 1: Instant poe.ninja banner (when matched)
    if let Some(ref lp) = state.local_price {
        let banner_r = (14, y, cw - 14, y + 30);
        draw_round(hdc, banner_r, 6, p.gold_fill, p.gold);
        SelectObject(hdc, f_small);
        SetTextColor(hdc, rgb(p.gold_bright));
        draw_text(
            hdc,
            "poe.ninja (instantáneo)",
            (banner_r.0 + 10, banner_r.1, banner_r.0 + 150, banner_r.3),
            DT_LEFT.0 | DT_VCENTER.0 | DT_SINGLELINE.0,
        );
        SelectObject(hdc, f_sub);
        SetTextColor(hdc, rgb(p.text));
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
        draw_text(
            hdc,
            &price_str,
            (banner_r.0 + 150, banner_r.1, banner_r.2 - 10, banner_r.3),
            DT_RIGHT.0 | DT_VCENTER.0 | DT_SINGLELINE.0,
        );
        y += 36;
    }

    // Properties toggle pills (wrapping neatly across 1–2 rows)
    let mut prop_pills: Vec<(String, bool, HitAction)> = Vec::new();
    if item.rarity != ItemRarity::Unique && item.rarity != ItemRarity::Currency {
        prop_pills.push(("Base exacta".into(), item.filter_base, HitAction::ToggleBase));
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
        item.filter_corrupted.label().into(),
        item.filter_corrupted != crate::item_price_check::CorruptedFilter::Any,
        HitAction::CycleCorrupted,
    ));

    let mut px = 14;
    let mut py = y;
    for (label, active, act) in prop_pills {
        let pw = (label.chars().count() as i32 * 6 + 18).clamp(58, 126);
        if px + pw > cw - 14 {
            px = 14;
            py += 26;
        }
        let r = (px, py, px + pw, py + 22);
        let is_h = hover == Some(act);
        let is_corr_yes = act == HitAction::CycleCorrupted
            && item.filter_corrupted == crate::item_price_check::CorruptedFilter::Yes;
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
    y = py + 28;

    // Interactive Mod checkboxes card (with P2/S3/TOT badges & scrollable wheel)
    let mod_rows_vis = item.mods.len().clamp(1, MAX_VISIBLE_MODS) as i32;
    let mod_card_h = mod_rows_vis * MOD_ROW_H + 10;
    let mod_card = (14, y, cw - 14, y + mod_card_h);
    draw_round(hdc, mod_card, 8, p.card, p.border_subtle);

    if item.mods.is_empty() {
        SelectObject(hdc, f_small);
        SetTextColor(hdc, rgb(p.text_muted));
        draw_text(
            hdc,
            "Sin afijos filtrables (búsqueda directa por nombre/tipo)",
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
    }
    y += mod_card_h + 6;

    // 3 Quick Presets row: Precio rápido | Coincidencia exacta | Amplio (-10%)
    let preset_w = (cw - 28 - 12) / 3;
    for (pi, (preset, label)) in [
        (SearchPreset::QuickPrice, "◆ Precio rápido"),
        (SearchPreset::ExactMatch, "◆ Coincidencia exacta"),
        (SearchPreset::Broad10, "◆ Amplio (-10%)"),
    ]
    .iter()
    .enumerate()
    {
        let rx = 14 + pi as i32 * (preset_w + 6);
        let r = (rx, y, rx + preset_w, y + 24);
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
        draw_text(hdc, label, r, DT_CENTER.0 | DT_VCENTER.0 | DT_SINGLELINE.0);
        hits.push((r, HitAction::Preset(*preset)));
    }
    y += 30;

    // Recommended Sale Price Hero Card (left) + Buscar / Copiar precio buttons (right)
    let est_h = 74;
    let est_r = (14, y, cw - 134, y + est_h);
    let btn_search = (cw - 126, y, cw - 14, y + 34);
    let btn_copy = (cw - 126, y + 40, cw - 14, y + est_h);
    draw_round(hdc, est_r, 8, p.gold_fill, p.gold);
    match &state.search {
        SearchStatus::Done(res) => {
            if let Some(ref est) = res.estimate {
                SelectObject(hdc, f_small);
                SetTextColor(hdc, rgb(p.text_soft));
                draw_text(
                    hdc,
                    "PRECIO RECOMENDADO DE VENTA",
                    (est_r.0 + 10, est_r.1 + 3, est_r.2 - 10, est_r.1 + 17),
                    DT_LEFT.0 | DT_VCENTER.0 | DT_SINGLELINE.0,
                );
                let f_big = mk_font(-20, FW_BOLD.0 as i32);
                SelectObject(hdc, f_big);
                SetTextColor(hdc, rgb(p.gold_bright));
                draw_text(
                    hdc,
                    &est.recommended_text,
                    (est_r.0 + 10, est_r.1 + 16, est_r.0 + 130, est_r.1 + 42),
                    DT_LEFT.0 | DT_VCENTER.0 | DT_SINGLELINE.0,
                );
                let _ = DeleteObject(f_big);

                SelectObject(hdc, f_small);
                SetTextColor(hdc, rgb(p.cyan_bright));
                draw_text(
                    hdc,
                    &format!(
                        "{} comp. · Clúster {} · {}",
                        est.comparables, est.cluster_text, est.confidence
                    ),
                    (est_r.0 + 126, est_r.1 + 20, est_r.2 - 8, est_r.1 + 40),
                    DT_RIGHT.0 | DT_VCENTER.0 | DT_SINGLELINE.0 | DT_END_ELLIPSIS.0,
                );

                SetTextColor(hdc, rgb(p.text_soft));
                draw_text(
                    hdc,
                    &est.quick_sell_text,
                    (est_r.0 + 10, est_r.1 + 48, est_r.2 - 10, est_r.3 - 4),
                    DT_LEFT.0 | DT_VCENTER.0 | DT_SINGLELINE.0 | DT_END_ELLIPSIS.0,
                );
            } else {
                SelectObject(hdc, f_small);
                SetTextColor(hdc, rgb(p.text_muted));
                draw_text(
                    hdc,
                    "Sin suficientes anuncios para estimar",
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
            SelectObject(hdc, f_small);
            SetTextColor(hdc, rgb(p.text_muted));
            draw_text(
                hdc,
                "Pulsa Buscar para calcular el precio recomendado",
                (est_r.0 + 10, est_r.1, est_r.2 - 10, est_r.3),
                DT_LEFT.0 | DT_VCENTER.0 | DT_SINGLELINE.0,
            );
        }
    }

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
    draw_text(hdc, "Buscar", btn_search, DT_CENTER.0 | DT_VCENTER.0 | DT_SINGLELINE.0);
    hits.push((btn_search, HitAction::RefreshSearch));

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
        if state.copied_flash { "¡Copiado!" } else { "Copiar precio" },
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

    // Results table card (leaving 52px at bottom for "Por qué no vale más" critique box)
    let why_h = 46;
    let res_r = (14, y, cw - 14, ch - why_h - 16);
    draw_round(hdc, res_r, 8, p.card, p.border_subtle);

    // Table column headers
    let hdr_y = res_r.1 + 4;
    SelectObject(hdc, f_small);
    SetTextColor(hdc, rgb(p.text_muted));
    draw_text(hdc, "Precio", (res_r.0 + 12, hdr_y, res_r.0 + 112, hdr_y + 18), DT_LEFT.0 | DT_VCENTER.0 | DT_SINGLELINE.0);
    draw_text(hdc, "iLvL", (res_r.0 + 116, hdr_y, res_r.0 + 160, hdr_y + 18), DT_CENTER.0 | DT_VCENTER.0 | DT_SINGLELINE.0);
    draw_text(hdc, "Q%", (res_r.0 + 164, hdr_y, res_r.0 + 210, hdr_y + 18), DT_CENTER.0 | DT_VCENTER.0 | DT_SINGLELINE.0);
    draw_text(hdc, "Cuenta", (res_r.0 + 218, hdr_y, res_r.2 - 92, hdr_y + 18), DT_LEFT.0 | DT_VCENTER.0 | DT_SINGLELINE.0);
    draw_text(hdc, "Listado", (res_r.2 - 90, hdr_y, res_r.2 - 10, hdr_y + 18), DT_RIGHT.0 | DT_VCENTER.0 | DT_SINGLELINE.0);

    if let SearchStatus::Done(ref res) = state.search {
        if res.listings.is_empty() {
            SelectObject(hdc, f_body);
            SetTextColor(hdc, rgb(p.text_soft));
            draw_text(
                hdc,
                "Sin anuncios con estos filtros. Prueba Amplio (-10%) o desmarca un afijo.",
                (res_r.0 + 12, hdr_y + 28, res_r.2 - 12, hdr_y + 54),
                DT_LEFT.0 | DT_VCENTER.0 | DT_SINGLELINE.0 | DT_END_ELLIPSIS.0,
            );
        } else {
            let row_h = 22;
            let max_rows = ((res_r.3 - (hdr_y + 24)) / row_h).max(1) as usize;
            let start = state.list_scroll.min(res.listings.len().saturating_sub(1));
            for (ri, lst) in res.listings.iter().skip(start).take(max_rows).enumerate() {
                let ly = hdr_y + 22 + ri as i32 * row_h;
                if ri % 2 == 1 {
                    draw_round(hdc, (res_r.0 + 6, ly, res_r.2 - 6, ly + row_h - 2), 4, p.row_alt, p.row_alt);
                }
                SelectObject(hdc, f_sub);
                SetTextColor(hdc, rgb(if lst.is_bait { p.red } else { p.gold_bright }));
                let p_str = if lst.price_amount.fract().abs() < 0.05 {
                    format!("{:.0}× {}", lst.price_amount, lst.price_currency)
                } else {
                    format!("{:.1}× {}", lst.price_amount, lst.price_currency)
                };
                draw_text(hdc, &p_str, (res_r.0 + 12, ly, res_r.0 + 112, ly + row_h - 2), DT_LEFT.0 | DT_VCENTER.0 | DT_SINGLELINE.0);

                SelectObject(hdc, f_small);
                SetTextColor(hdc, rgb(if lst.is_bait { p.red } else { p.text_soft }));
                let ilvl_s = lst.ilvl.map(|v| v.to_string()).unwrap_or_else(|| "-".into());
                draw_text(hdc, &ilvl_s, (res_r.0 + 116, ly, res_r.0 + 160, ly + row_h - 2), DT_CENTER.0 | DT_VCENTER.0 | DT_SINGLELINE.0);

                let q_s = lst.quality.map(|v| format!("{v}%")).unwrap_or_else(|| "-".into());
                draw_text(hdc, &q_s, (res_r.0 + 164, ly, res_r.0 + 210, ly + row_h - 2), DT_CENTER.0 | DT_VCENTER.0 | DT_SINGLELINE.0);

                let acct_disp = if lst.is_bait {
                    "Precio cebo ignorado".to_string()
                } else {
                    lst.account.clone()
                };
                SetTextColor(hdc, rgb(if lst.is_bait { p.red } else if lst.is_ange { p.cyan_bright } else { p.text_muted }));
                draw_text(hdc, &acct_disp, (res_r.0 + 218, ly, res_r.2 - 92, ly + row_h - 2), DT_LEFT.0 | DT_VCENTER.0 | DT_SINGLELINE.0 | DT_END_ELLIPSIS.0);

                SetTextColor(hdc, rgb(if lst.is_bait { p.red } else { p.text_muted }));
                draw_text(hdc, &format!("hace {}", lst.indexed_ago), (res_r.2 - 90, ly, res_r.2 - 10, ly + row_h - 2), DT_RIGHT.0 | DT_VCENTER.0 | DT_SINGLELINE.0);
            }
        }
    }

    // "Por qué no vale más" critique card at the bottom
    let why_r = (14, ch - why_h - 10, cw - 14, ch - 10);
    draw_round(hdc, why_r, 7, p.row_alt, p.border);
    let why_txt = match &state.search {
        SearchStatus::Done(res) => res
            .estimate
            .as_ref()
            .map(|e| e.why_not_more.clone())
            .unwrap_or_else(|| "Sin análisis disponible hasta encontrar comparables.".into()),
        _ => "Arrastra desde la barra superior para mover · Esc para cerrar".into(),
    };
    SelectObject(hdc, f_small);
    SetTextColor(hdc, rgb(p.text_soft));
    draw_text(
        hdc,
        &why_txt,
        (why_r.0 + 10, why_r.1 + 5, why_r.2 - 10, why_r.3 - 4),
        DT_LEFT.0 | DT_WORDBREAK.0,
    );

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
}

unsafe extern "system" fn pc_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_APP_SHOW_PC => {
            reposition_popup_beside_inventory(hwnd);
            let _ = InvalidateRect(hwnd, None, false);
            LRESULT(0)
        }
        WM_APP_REFRESH_PC => {
            let _ = InvalidateRect(hwnd, None, false);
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

            let mut trigger_search = false;
            match action {
                HitAction::Close => {
                    let _ = ShowWindow(hwnd, SW_HIDE);
                    return LRESULT(0);
                }
                HitAction::RefreshSearch => {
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
                                    st.open_dd = if st.open_dd == dd {
                                        OpenDropdown::None
                                    } else {
                                        dd
                                    };
                                }
                                HitAction::PickCurrency(i) => {
                                    if let Some(&c) = CurrencyFilter::ALL.get(i) {
                                        st.opts.currency = c;
                                        st.open_dd = OpenDropdown::None;
                                        trigger_search = true;
                                    }
                                }
                                HitAction::PickMode(i) => {
                                    if let Some(&m) = SearchMode::ALL.get(i) {
                                        st.opts.mode = m;
                                        st.open_dd = OpenDropdown::None;
                                        trigger_search = true;
                                    }
                                }
                                HitAction::PickIndexed(i) => {
                                    if let Some(&ix) = IndexedFilter::ALL.get(i) {
                                        st.opts.indexed = ix;
                                        st.open_dd = OpenDropdown::None;
                                        trigger_search = true;
                                    }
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
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
