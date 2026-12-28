//! Interactive Win32 GDI floating popup for `Ctrl+D` single-item Price Check (Exiled Exchange 2 style).
//! Respects the active RunePOE2 theme (Obsidian or Sakura Kawaii Dark).

use crate::item_price_check::{
    query_trade2_for_item, ItemRarity, LocalPriceMatch, ParsedItem, SearchMode, TradeSearchResult,
};
use crate::prices::format_div_ex_cha;
use crate::theme::palette;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::Mutex;
use std::thread;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, CreateFontW, CreatePen,
    CreateSolidBrush, DeleteDC, DeleteObject, DrawTextW, EndPaint, FillRect, InvalidateRect,
    RoundRect, SelectObject, SetBkMode, SetTextColor, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS,
    DEFAULT_CHARSET, DEFAULT_PITCH, DT_CENTER, DT_END_ELLIPSIS, DT_LEFT, DT_NOPREFIX, DT_RIGHT,
    DT_SINGLELINE, DT_VCENTER, FF_DONTCARE, FW_BOLD, FW_NORMAL, FW_SEMIBOLD, HDC, HFONT,
    OUT_DEFAULT_PRECIS, PAINTSTRUCT, PS_SOLID, SRCCOPY, TRANSPARENT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, GetClientRect, GetCursorPos, GetSystemMetrics, LoadCursorW,
    PostMessageW, RegisterClassExW, SetCursor, SetForegroundWindow, SetWindowPos, ShowWindow,
    HWND_TOPMOST, IDC_HAND, SM_CXSCREEN, SM_CYSCREEN, SWP_SHOWWINDOW, SW_HIDE, WM_APP,
    WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDOWN, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_PAINT, WM_SETCURSOR,
    WNDCLASSEXW, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

const WM_APP_SHOW_PC: u32 = WM_APP + 30;
const WM_APP_REFRESH_PC: u32 = WM_APP + 31;

const POPUP_W: i32 = 456;
const POPUP_H: i32 = 548;
const MAX_VISIBLE_MODS: usize = 6;
const MOD_ROW_H: i32 = 28;
const MAX_VISIBLE_LISTINGS: usize = 6;

#[derive(Debug, Clone)]
enum SearchStatus {
    Idle,
    Loading,
    Done(TradeSearchResult),
    Error(String),
}

#[derive(Debug, Clone)]
struct PopupState {
    item: Option<ParsedItem>,
    local_price: Option<LocalPriceMatch>,
    league: String,
    mode: SearchMode,
    search: SearchStatus,
    mod_scroll: usize,
    anchor_x: i32,
    anchor_y: i32,
}

impl Default for PopupState {
    fn default() -> Self {
        Self {
            item: None,
            local_price: None,
            league: "Standard".to_string(),
            mode: SearchMode::Available,
            search: SearchStatus::Idle,
            mod_scroll: 0,
            anchor_x: 300,
            anchor_y: 200,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HitAction {
    Close,
    ToggleBase,
    ToggleIlvl,
    ToggleDps,
    CycleMode,
    SearchTrade,
    OpenBrowser,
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
    CreateFontW(
        h,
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
        w!("Segoe UI"),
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
            200,
            POPUP_W,
            POPUP_H,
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

/// Shows the Price Check popup near the current cursor with the parsed item and Phase 1 local price,
/// and automatically launches a Phase 2 Trade 2 search for Uniques/Rares/Gems.
pub fn show_price_check_popup(
    item: ParsedItem,
    local_price: Option<LocalPriceMatch>,
    league: String,
    auto_search_trade2: bool,
) {
    let mut pt = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut pt);
    }
    let state = PopupState {
        item: Some(item),
        local_price,
        league,
        mode: SearchMode::Available,
        search: if auto_search_trade2 {
            SearchStatus::Loading
        } else {
            SearchStatus::Idle
        },
        mod_scroll: 0,
        anchor_x: pt.x,
        anchor_y: pt.y,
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
    let (item, league, mode) = {
        let mut guard = PC_STATE.lock().unwrap();
        let Some(ref mut st) = *guard else {
            return;
        };
        let Some(ref it) = st.item else {
            return;
        };
        st.search = SearchStatus::Loading;
        (it.clone(), st.league.clone(), st.mode)
    };
    notify_theme_changed();

    thread::spawn(move || {
        let res = query_trade2_for_item(&item, &league, mode);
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

unsafe fn reposition_popup(hwnd: HWND) {
    let (ax, ay) = PC_STATE
        .lock()
        .ok()
        .and_then(|g| g.as_ref().map(|s| (s.anchor_x, s.anchor_y)))
        .unwrap_or((300, 200));
    let sw = GetSystemMetrics(SM_CXSCREEN).max(800);
    let sh = GetSystemMetrics(SM_CYSCREEN).max(600);
    let mut x = ax + 24;
    if x + POPUP_W > sw - 12 {
        x = (ax - POPUP_W - 24).max(12);
    }
    let y = (ay - 40).clamp(12, (sh - POPUP_H - 12).max(12));
    let _ = SetWindowPos(
        hwnd,
        HWND_TOPMOST,
        x,
        y,
        POPUP_W,
        POPUP_H,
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

    // Close button [×]
    let close_r = (cw - 34, 10, cw - 10, 34);
    hits.push((close_r, HitAction::Close));
    draw_round(
        hdc,
        close_r,
        6,
        if hover == Some(HitAction::Close) {
            p.row_hov
        } else {
            p.card
        },
        p.border,
    );
    SelectObject(hdc, f_sub);
    SetTextColor(hdc, rgb(p.text_soft));
    draw_text(
        hdc,
        "×",
        close_r,
        DT_CENTER.0 | DT_VCENTER.0 | DT_SINGLELINE.0,
    );

    let Some(ref item) = state.item else {
        SelectObject(hdc, f_body);
        SetTextColor(hdc, rgb(p.text_muted));
        draw_text(
            hdc,
            "Pon el cursor sobre un objeto en PoE 2 y pulsa Ctrl+D",
            (16, 60, cw - 16, 90),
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

    // Header: Item title + rarity accent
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
        (14, 10, cw - 42, 32),
        DT_LEFT.0 | DT_VCENTER.0 | DT_SINGLELINE.0 | DT_END_ELLIPSIS.0,
    );

    // Subtitle: rarity, ilvl, DPS / defenses
    let mut sub_parts = vec![item.rarity.label().to_string()];
    if let Some(ilvl) = item.ilvl {
        sub_parts.push(format!("ilvl {ilvl}"));
    }
    if let Some(dps) = item.total_dps {
        sub_parts.push(format!("DPS {:.0}", dps));
    }
    if let Some(es) = item.energy_shield {
        sub_parts.push(format!("ES {es}"));
    }
    if let Some(ar) = item.armour {
        sub_parts.push(format!("AR {ar}"));
    }
    if let Some(ev) = item.evasion {
        sub_parts.push(format!("EV {ev}"));
    }
    if item.corrupted {
        sub_parts.push("Corrupto".to_string());
    }
    SelectObject(hdc, f_small);
    SetTextColor(hdc, rgb(p.text_muted));
    draw_text(
        hdc,
        &sub_parts.join(" · "),
        (14, 32, cw - 42, 48),
        DT_LEFT.0 | DT_VCENTER.0 | DT_SINGLELINE.0 | DT_END_ELLIPSIS.0,
    );

    let mut y = 54;

    // Phase 1: Instant poe.ninja banner
    if let Some(ref lp) = state.local_price {
        let banner_r = (14, y, cw - 14, y + 34);
        draw_round(hdc, banner_r, 7, p.gold_fill, p.gold);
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
        y += 42;
    }

    // Filter pills row
    let mut px = 14;
    let mut draw_pill = |label: &str, active: bool, act: HitAction| {
        let pw = (label.chars().count() as i32 * 6 + 20).clamp(62, 130);
        let r = (px, y, px + pw, y + 24);
        let is_h = hover == Some(act);
        draw_round(
            hdc,
            r,
            6,
            if active {
                p.cyan_fill
            } else if is_h {
                p.row_hov
            } else {
                p.card
            },
            if active {
                p.cyan
            } else if is_h {
                p.gold
            } else {
                p.border_subtle
            },
        );
        SelectObject(hdc, f_small);
        SetTextColor(hdc, rgb(if active { p.cyan_bright } else { p.text_soft }));
        draw_text(hdc, label, r, DT_CENTER.0 | DT_VCENTER.0 | DT_SINGLELINE.0);
        hits.push((r, act));
        px += pw + 6;
    };

    if item.rarity != ItemRarity::Unique && item.rarity != ItemRarity::Currency {
        draw_pill("Base exacta", item.filter_base, HitAction::ToggleBase);
    }
    if let Some(ilvl) = item.ilvl {
        draw_pill(&format!("ilvl {ilvl}+"), item.filter_ilvl, HitAction::ToggleIlvl);
    }
    if let Some(dps) = item.total_dps {
        draw_pill(
            &format!("DPS {:.0}+", (dps * 0.85).floor()),
            item.filter_dps,
            HitAction::ToggleDps,
        );
    }
    draw_pill(
        &format!("Modo: {}", state.mode.label()),
        true,
        HitAction::CycleMode,
    );
    y += 32;

    // Interactive Mod checkboxes card
    let mod_card_h = if item.mods.is_empty() {
        38
    } else {
        (item.mods.len().min(MAX_VISIBLE_MODS) as i32) * MOD_ROW_H + 10
    };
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
            let cb_r = (row_r.0 + 6, ry + 5, row_r.0 + 20, ry + 19);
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

            // Tag
            SelectObject(hdc, f_small);
            SetTextColor(hdc, rgb(if can_filter { p.cyan } else { p.text_faint }));
            draw_text(
                hdc,
                m.kind.tag(),
                (row_r.0 + 25, ry, row_r.0 + 54, ry + MOD_ROW_H - 2),
                DT_LEFT.0 | DT_VCENTER.0 | DT_SINGLELINE.0,
            );

            // Mod text
            let right_edge = if m.min_filter.is_some() && can_filter {
                row_r.2 - 84
            } else {
                row_r.2 - 8
            };
            SelectObject(hdc, f_small);
            SetTextColor(
                hdc,
                rgb(if !can_filter {
                    p.text_faint
                } else if m.enabled {
                    p.text
                } else {
                    p.text_muted
                }),
            );
            draw_text(
                hdc,
                &m.raw_text,
                (row_r.0 + 56, ry, right_edge, ry + MOD_ROW_H - 2),
                DT_LEFT.0 | DT_VCENTER.0 | DT_SINGLELINE.0 | DT_END_ELLIPSIS.0,
            );

            if can_filter {
                hits.push(((row_r.0, ry, right_edge, ry + MOD_ROW_H - 2), HitAction::ToggleMod(vi)));
            }

            // Min value stepper [- 71 +]
            if let Some(min_v) = m.min_filter {
                if can_filter {
                    let dec_r = (row_r.2 - 80, ry + 3, row_r.2 - 60, ry + MOD_ROW_H - 5);
                    let val_r = (row_r.2 - 58, ry + 2, row_r.2 - 24, ry + MOD_ROW_H - 4);
                    let inc_r = (row_r.2 - 22, ry + 3, row_r.2 - 2, ry + MOD_ROW_H - 5);
                    draw_round(hdc, dec_r, 4, p.input, p.border_subtle);
                    draw_round(hdc, inc_r, 4, p.input, p.border_subtle);
                    SelectObject(hdc, f_small);
                    SetTextColor(hdc, rgb(p.text_soft));
                    draw_text(hdc, "-", dec_r, DT_CENTER.0 | DT_VCENTER.0 | DT_SINGLELINE.0);
                    draw_text(hdc, "+", inc_r, DT_CENTER.0 | DT_VCENTER.0 | DT_SINGLELINE.0);
                    SetTextColor(hdc, rgb(if m.enabled { p.gold_bright } else { p.text_muted }));
                    let vtxt = if (min_v.fract()).abs() < 0.05 {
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
    y += mod_card_h + 10;

    // Action buttons: [Buscar en Trade 2] [Abrir en navegador]
    let btn_search = (14, y, cw - 154, y + 32);
    let btn_open = (cw - 146, y, cw - 14, y + 32);
    draw_round(
        hdc,
        btn_search,
        7,
        if hover == Some(HitAction::SearchTrade) {
            p.gold
        } else {
            p.gold_fill
        },
        p.gold,
    );
    SelectObject(hdc, f_sub);
    SetTextColor(
        hdc,
        rgb(if hover == Some(HitAction::SearchTrade) {
            p.bg
        } else {
            p.gold_bright
        }),
    );
    draw_text(
        hdc,
        "Buscar en Trade 2",
        btn_search,
        DT_CENTER.0 | DT_VCENTER.0 | DT_SINGLELINE.0,
    );
    hits.push((btn_search, HitAction::SearchTrade));

    let has_url = matches!(state.search, SearchStatus::Done(_));
    draw_round(
        hdc,
        btn_open,
        7,
        if has_url && hover == Some(HitAction::OpenBrowser) {
            p.cyan_fill
        } else {
            p.card
        },
        if has_url { p.cyan } else { p.border_subtle },
    );
    SelectObject(hdc, f_small);
    SetTextColor(hdc, rgb(if has_url { p.cyan_bright } else { p.text_faint }));
    draw_text(
        hdc,
        "Abrir en Trade ↗",
        btn_open,
        DT_CENTER.0 | DT_VCENTER.0 | DT_SINGLELINE.0,
    );
    if has_url {
        hits.push((btn_open, HitAction::OpenBrowser));
    }
    y += 40;

    // Results box
    let res_r = (14, y, cw - 14, ch - 12);
    draw_round(hdc, res_r, 8, p.card, p.border_subtle);
    match &state.search {
        SearchStatus::Idle => {
            SelectObject(hdc, f_small);
            SetTextColor(hdc, rgb(p.text_muted));
            draw_text(
                hdc,
                "Pulsa \"Buscar en Trade 2\" para ver anuncios en vivo.",
                (res_r.0 + 12, res_r.1 + 10, res_r.2 - 12, res_r.1 + 36),
                DT_LEFT.0 | DT_VCENTER.0 | DT_SINGLELINE.0,
            );
        }
        SearchStatus::Loading => {
            SelectObject(hdc, f_sub);
            SetTextColor(hdc, rgb(p.gold_bright));
            draw_text(
                hdc,
                "Consultando Trade 2 en vivo…",
                (res_r.0 + 12, res_r.1 + 10, res_r.2 - 12, res_r.1 + 36),
                DT_LEFT.0 | DT_VCENTER.0 | DT_SINGLELINE.0,
            );
        }
        SearchStatus::Error(err) => {
            SelectObject(hdc, f_small);
            SetTextColor(hdc, rgb(p.red));
            draw_text(
                hdc,
                err,
                (res_r.0 + 12, res_r.1 + 10, res_r.2 - 12, res_r.1 + 36),
                DT_LEFT.0 | DT_VCENTER.0 | DT_SINGLELINE.0 | DT_END_ELLIPSIS.0,
            );
        }
        SearchStatus::Done(res) => {
            SelectObject(hdc, f_small);
            SetTextColor(hdc, rgb(p.text_muted));
            draw_text(
                hdc,
                &format!(
                    "Trade 2 ({}) · {} resultados · Esc para cerrar",
                    state.league, res.total
                ),
                (res_r.0 + 10, res_r.1 + 6, res_r.2 - 10, res_r.1 + 24),
                DT_LEFT.0 | DT_VCENTER.0 | DT_SINGLELINE.0,
            );
            if res.listings.is_empty() {
                SelectObject(hdc, f_body);
                SetTextColor(hdc, rgb(p.text_soft));
                draw_text(
                    hdc,
                    "Sin anuncios con estos filtros. Desmarca algún afijo y vuelve a buscar.",
                    (res_r.0 + 10, res_r.1 + 34, res_r.2 - 10, res_r.1 + 62),
                    DT_LEFT.0 | DT_VCENTER.0 | DT_SINGLELINE.0 | DT_END_ELLIPSIS.0,
                );
            } else {
                for (i, lst) in res.listings.iter().take(MAX_VISIBLE_LISTINGS).enumerate() {
                    let ly = res_r.1 + 28 + i as i32 * 23;
                    if ly + 22 > res_r.3 - 4 {
                        break;
                    }
                    if i % 2 == 1 {
                        draw_round(
                            hdc,
                            (res_r.0 + 6, ly, res_r.2 - 6, ly + 21),
                            4,
                            p.row_alt,
                            p.row_alt,
                        );
                    }
                    SelectObject(hdc, f_sub);
                    SetTextColor(hdc, rgb(p.gold_bright));
                    let p_str = if (lst.price_amount.fract()).abs() < 0.05 {
                        format!("{:.0} {}", lst.price_amount, lst.price_currency)
                    } else {
                        format!("{:.1} {}", lst.price_amount, lst.price_currency)
                    };
                    draw_text(
                        hdc,
                        &p_str,
                        (res_r.0 + 14, ly, res_r.0 + 130, ly + 21),
                        DT_LEFT.0 | DT_VCENTER.0 | DT_SINGLELINE.0,
                    );

                    SelectObject(hdc, f_small);
                    SetTextColor(hdc, rgb(if lst.is_ange { p.cyan_bright } else { p.green }));
                    draw_text(
                        hdc,
                        if lst.is_ange { "Ange (Instant)" } else { "Online" },
                        (res_r.0 + 140, ly, res_r.0 + 250, ly + 21),
                        DT_LEFT.0 | DT_VCENTER.0 | DT_SINGLELINE.0,
                    );

                    SetTextColor(hdc, rgb(p.text_soft));
                    let ilvl_str = lst.ilvl.map(|v| format!("ilvl {v}")).unwrap_or_default();
                    draw_text(
                        hdc,
                        &ilvl_str,
                        (res_r.0 + 255, ly, res_r.0 + 330, ly + 21),
                        DT_LEFT.0 | DT_VCENTER.0 | DT_SINGLELINE.0,
                    );

                    SetTextColor(hdc, rgb(p.text_muted));
                    draw_text(
                        hdc,
                        &format!("hace {}", lst.indexed_ago),
                        (res_r.0 + 330, ly, res_r.2 - 12, ly + 21),
                        DT_RIGHT.0 | DT_VCENTER.0 | DT_SINGLELINE.0,
                    );
                }
            }
        }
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
            reposition_popup(hwnd);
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
                // ESC closes popup
                let _ = ShowWindow(hwnd, SW_HIDE);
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
            if let Ok(mut guard) = PC_STATE.lock() {
                if let Some(ref mut st) = *guard {
                    if let Some(ref it) = st.item {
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

            if let Some(action) = act {
                match action {
                    HitAction::Close => {
                        let _ = ShowWindow(hwnd, SW_HIDE);
                    }
                    HitAction::SearchTrade => {
                        spawn_trade2_search();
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
                    }
                    other => {
                        if let Ok(mut guard) = PC_STATE.lock() {
                            if let Some(ref mut st) = *guard {
                                match other {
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
                                    HitAction::ToggleDps => {
                                        if let Some(ref mut it) = st.item {
                                            it.filter_dps = !it.filter_dps;
                                        }
                                    }
                                    HitAction::CycleMode => {
                                        st.mode = st.mode.next();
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
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                }
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
