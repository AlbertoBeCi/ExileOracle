#![cfg_attr(not(test), windows_subsystem = "windows")]

mod capture;
mod charts;
mod config;
mod currency_tab;
mod essence_tab;
mod gui;
mod i18n;
mod item_price_check;
mod ocr;
mod overlay;
mod parser;
mod price_check_ui;
mod prices;
mod ritual_vision;
mod rumours;
mod runeshape_items;
mod stash_api;
mod stash_history;
mod temple_guide;
mod temple_solver;
mod temple_vision;
mod theme;
mod updater;
mod vaal_ui;

use crate::config::{cache_path, Config};
use crate::gui::{set_status_and_log, GuiShared, GuiState, StatusKind};
use crate::overlay::{notify_overlay_update, HotkeyBindings, OverlayShared, OverlayState};
use crate::prices::{format_price, format_unit_price, PriceDb};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::thread;
use std::time::{Duration, Instant};
use windows::Win32::System::Console::{AttachConsole, ATTACH_PARENT_PROCESS};

fn load_or_refresh_db(cfg: &Config, force: bool) -> Result<PriceDb, String> {
    let cpath = cache_path();
    if !force && cpath.exists() {
        if let Ok(db) = PriceDb::load_from_file(&cpath) {
            if !db.is_stale(cfg.refresh_interval_secs) {
                return Ok(db);
            }
            println!(
                "[Precios] Caché expirado ({}), actualizando desde poe.ninja...",
                db.age_label()
            );
        }
    }

    match prices::fetch_and_save(&cfg.league, &cpath) {
        Ok(cache) => Ok(PriceDb::from_cache(cache)),
        Err(err) => {
            if cpath.exists() {
                eprintln!("[Precios] Error al actualizar ({err}), usando caché local.");
                PriceDb::load_from_file(&cpath)
            } else {
                Err(err)
            }
        }
    }
}

fn run_test_image(cfg: &Config, img_path: &PathBuf) -> Result<(), String> {
    let db = load_or_refresh_db(cfg, false)?;
    println!(
        "[DB] Liga: {} | {} ítems | 1 div = {:.1} ex / {:.1} chaos",
        db.cache.league,
        db.cache.items.len(),
        db.cache.rates.exalted_per_divine,
        db.cache.rates.chaos_per_divine
    );

    let lines = ocr::ocr_from_file(img_path)?;
    println!("[OCR] {} líneas detectadas:", lines.len());
    for l in &lines {
        println!(
            "  [{:>4},{:>4} -> {:>4}, +{:>2}] {}",
            l.x,
            l.y,
            l.right_x(),
            l.height,
            l.text
        );
    }

    match parser::detect_panel(&lines, &db) {
        Some(panel) => {
            println!(
                "\n[Panel] anchor_right_x={}, top_y={}, filas={}:",
                panel.anchor_right_x,
                panel.top_y,
                panel.rows.len()
            );
            for r in &panel.rows {
                let total_str = format_price(
                    r.total_divine,
                    r.total_exalted,
                    r.total_chaos,
                    &cfg.primary_currency,
                );
                let unit_str = format_unit_price(r.unit_exalted, r.unit_divine);
                let best_tag = if r.is_best { " [BEST]" } else { "" };
                println!(
                    "  y={:<4} | {}x {} -> {} ({}){}",
                    r.y, r.quantity, r.item_name, total_str, unit_str, best_tag
                );
            }
        }
        None => {
            println!("\n[Panel] No se detectó el panel de Runeshape Combinations.");
        }
    }
    Ok(())
}

fn main() {
    updater::cleanup_old_binary();
    capture::enable_per_monitor_dpi();
    let cfg = Config::load_or_create();

    let args: Vec<String> = std::env::args().collect();
    let is_cli = args.iter().any(|a| {
        matches!(
            a.as_str(),
            "--check-update" | "--refresh-only" | "--test-image" | "--test-temple"
        )
    });
    if is_cli {
        unsafe {
            let _ = AttachConsole(ATTACH_PARENT_PROCESS);
        }
    }

    if args.iter().any(|a| a == "--check-update") {
        println!(
            "RunePolle v{} — comprobando actualizaciones en {}...",
            updater::CURRENT_VERSION,
            cfg.update_repo
        );
        match updater::check_and_apply_update(&cfg.update_repo, true) {
            Ok(true) => {}
            Ok(false) => println!("Ya tienes la última versión (v{}).", updater::CURRENT_VERSION),
            Err(e) => {
                eprintln!("Error comprobando actualizaciones: {e}");
                std::process::exit(1);
            }
        }
        return;
    }
    if args.iter().any(|a| a == "--refresh-only") {
        match load_or_refresh_db(&cfg, true) {
            Ok(db) => {
                println!(
                    "OK: {} ítems guardados en {} (Liga: {}, 1 div = {:.1} ex, {:.1} chaos)",
                    db.cache.items.len(),
                    cache_path().display(),
                    db.cache.league,
                    db.cache.rates.exalted_per_divine,
                    db.cache.rates.chaos_per_divine
                );
            }
            Err(e) => {
                eprintln!("Error: {e}");
                std::process::exit(1);
            }
        }
        return;
    }

    if let Some(pos) = args.iter().position(|a| a == "--test-temple") {
        let Some(path_str) = args.get(pos + 1) else {
            eprintln!("Uso: runepolle --test-temple <ruta_imagen>");
            std::process::exit(1);
        };
        match temple_vision::analyze_temple_file(&PathBuf::from(path_str)) {
            Ok(plan) => {
                println!(
                    "[Templo] Atziri=({}, {}), pasos restantes={}, cartas recomendadas={}:",
                    plan.atziri_x,
                    plan.atziri_y,
                    plan.remaining_steps_to_atziri,
                    plan.steps.len()
                );
                for s in &plan.steps {
                    println!(
                        "  Paso {}: Carta #{} ({}) [{},{}] -> Casilla ({},{}) [{},{}]",
                        s.step_num,
                        s.card_slot + 1,
                        s.card_name,
                        s.card_x,
                        s.card_y,
                        s.target_u,
                        s.target_v,
                        s.target_x,
                        s.target_y
                    );
                }
            }
            Err(e) => {
                eprintln!("Error: {e}");
                std::process::exit(1);
            }
        }
        return;
    }

    if let Some(pos) = args.iter().position(|a| a == "--test-image") {
        let Some(path_str) = args.get(pos + 1) else {
            eprintln!("Uso: runepolle --test-image <ruta_imagen>");
            std::process::exit(1);
        };
        if let Err(e) = run_test_image(&cfg, &PathBuf::from(path_str)) {
            eprintln!("Error: {e}");
            std::process::exit(1);
        }
        return;
    }

    println!("=== RunePolle v{} ===", updater::CURRENT_VERSION);
    match updater::check_and_apply_update(&cfg.update_repo, cfg.auto_update) {
        Ok(true) => return,
        Ok(false) => {}
        Err(e) => eprintln!("[Update] Aviso: {e}"),
    }
    println!("Cargando base de precios (poe.ninja)...");
    let db = match load_or_refresh_db(&cfg, false) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("No se pudo inicializar la base de precios: {e}");
            std::process::exit(1);
        }
    };

    let shared_db = Arc::new(RwLock::new(db));
    theme::register_bundled_fonts();
    i18n::set_language_by_code(&cfg.language);
    theme::set_active_theme_by_name(&cfg.theme);
    theme::set_font_settings(&cfg.font_family, cfg.font_bold, cfg.font_size_delta);
    theme::set_currency_format_by_name(&cfg.currency_format);
    let force_scan_flag = Arc::new(AtomicBool::new(false));
    let force_scan_all_flag = Arc::new(AtomicBool::new(false));
    let force_refresh_flag = Arc::new(AtomicBool::new(false));
    let check_update_flag = Arc::new(AtomicBool::new(false));
    let price_check_flag = Arc::new(AtomicBool::new(false));
    let hideout_flag = Arc::new(AtomicBool::new(false));

    let (init_league, init_age, init_updated_short, init_updated_full, init_count, init_rates) = {
        let g = shared_db.read().unwrap();
        (
            g.cache.league.clone(),
            g.age_label(),
            g.updated_at_local_str(false),
            g.updated_at_local_str(true),
            g.cache.items.len(),
            format!(
                "1 div = {:.1} ex · {:.1} c",
                g.cache.rates.exalted_per_divine, g.cache.rates.chaos_per_divine
            ),
        )
    };

    let overlay_state = Arc::new(Mutex::new(OverlayState {
        panel: None,
        temple: None,
        stash: None,
        league: init_league.clone(),
        cache_age: init_age,
        last_updated: init_updated_short,
        pinned: false,
        primary_currency: cfg.primary_currency.clone(),
    }));

    let mut init_logs = VecDeque::new();
    init_logs.push_back(format!(
        "Iniciado v{} ({init_count} ítems de Runeshape)",
        updater::CURRENT_VERSION
    ));
    init_logs.push_back(format!(
        "Listo: pulsa {} con Runeshape Combinations abierto",
        cfg.hotkey_scan
    ));

    let init_history = stash_history::load_history();
    let init_cache = stash_history::load_stash_cache();
    let mut init_daily = stash_history::load_daily_balance();
    if !init_cache.tabs.is_empty() {
        init_daily.sync_from_cache(&init_cache);
    }
    let (init_last_stash, init_breakdown, init_stash_count) = {
        let g = shared_db.read().unwrap();
        let combined = init_cache.to_combined_valuation(
            &g.cache.rates,
            &cfg.account_name,
            &init_league,
        );
        let bd = combined
            .as_ref()
            .map(|v| stash_history::compute_category_breakdown(v, &g))
            .unwrap_or_default();
        (combined, bd, g.cache.stash_items.len())
    };
    let gui_state = Arc::new(Mutex::new(GuiState {
        league: init_league,
        item_count: init_count,
        stash_item_count: init_stash_count,
        rates_text: init_rates,
        last_updated: init_updated_full,
        status_text: i18n::format_ready_status(&cfg.hotkey_scan),
        status_kind: StatusKind::Ready,
        last_rows: Vec::new(),
        last_stash: init_last_stash,
        stash_history: init_history,
        stash_cache: init_cache,
        daily_balance: init_daily,
        stash_breakdown: init_breakdown,
        logs: init_logs,
    }));

    let hotkeys = Arc::new(Mutex::new(HotkeyBindings {
        scan: cfg.hotkey_scan.clone(),
        refresh: cfg.hotkey_refresh.clone(),
        update: cfg.hotkey_update.clone(),
        price_check: cfg.hotkey_price_check.clone(),
        hideout: cfg.hotkey_hideout.clone(),
    }));
    let shared_cfg = Arc::new(Mutex::new(cfg.clone()));

    // Independent instant /hideout macro worker
    {
        let ho_flag = Arc::clone(&hideout_flag);
        thread::spawn(move || loop {
            thread::sleep(Duration::from_millis(15));
            if ho_flag.swap(false, Ordering::Relaxed) {
                send_hideout_command();
            }
        });
    }

    // Independent global Ctrl+D Price Check worker (always available regardless of active tab/mode)
    {
        let db_ref = Arc::clone(&shared_db);
        let gui_ref = Arc::clone(&gui_state);
        let pc_flag = Arc::clone(&price_check_flag);
        let stats_db = Arc::new(RwLock::new(item_price_check::Trade2StatsDb::default()));
        let items_db = Arc::new(RwLock::new(item_price_check::Trade2ItemsDb::default()));
        let stats_loader = Arc::clone(&stats_db);
        let items_loader = Arc::clone(&items_db);
        thread::spawn(move || {
            let loaded = item_price_check::Trade2StatsDb::load_or_fetch();
            if let Ok(mut w) = stats_loader.write() {
                *w = loaded;
            }
            let loaded_items = item_price_check::Trade2ItemsDb::load_or_fetch();
            if let Ok(mut w) = items_loader.write() {
                *w = loaded_items;
            }
        });
        thread::spawn(move || loop {
            thread::sleep(Duration::from_millis(25));
            if !pc_flag.swap(false, Ordering::Relaxed) {
                continue;
            }
            let Some(clip) = item_price_check::copy_item_under_cursor() else {
                set_status_and_log(
                    &gui_ref,
                    StatusKind::Error,
                    "Price Check: pon el cursor sobre un objeto en PoE 2 y pulsa Ctrl+D",
                    None,
                );
                continue;
            };
            let Some(mut item) = item_price_check::parse_poe2_clipboard(&clip) else {
                set_status_and_log(
                    &gui_ref,
                    StatusKind::Error,
                    "Price Check: el portapapeles no contiene un objeto válido de PoE 2",
                    None,
                );
                continue;
            };
            if let Ok(idb) = items_db.read() {
                idb.resolve_magic_item(&mut item);
            }
            if let Ok(sdb) = stats_db.read() {
                sdb.bind_item_mods(&mut item);
            }
            let (local_price, league, rates, unid_candidates) = {
                let g = db_ref.read().unwrap();
                let cands = if item.rarity == item_price_check::ItemRarity::Unique
                    && item.unidentified
                {
                    g.find_uniques_by_base(&item.base_type)
                } else {
                    Vec::new()
                };
                (
                    item_price_check::lookup_local_price(&item, &g),
                    g.cache.league.clone(),
                    g.cache.rates.clone(),
                    cands,
                )
            };
            let title = item.display_title();
            let is_ange_ex = local_price.as_ref().map_or(false, |lp| lp.is_ange_exchange);
            let is_tablet = item.item_class.to_ascii_lowercase().contains("tablet")
                || item.base_type.to_ascii_lowercase().contains("tablet");
            let auto_search = !is_ange_ex
                && (is_tablet
                    || matches!(
                        item.rarity,
                        item_price_check::ItemRarity::Unique
                            | item_price_check::ItemRarity::Rare
                            | item_price_check::ItemRarity::Gem
                    )
                    || local_price.is_none());

            price_check_ui::show_price_check_popup(
                item,
                local_price,
                league,
                rates,
                auto_search,
                unid_candidates,
            );
            set_status_and_log(
                &gui_ref,
                StatusKind::Ready,
                format!("Price Check: {title}"),
                Some(format!("Ctrl+D Price Check: {title}")),
            );
        });
    }

    // Background price refresher & F10 update thread
    {
        let db_ref = Arc::clone(&shared_db);
        let state_ref = Arc::clone(&overlay_state);
        let gui_ref = Arc::clone(&gui_state);
        let force_ref = Arc::clone(&force_refresh_flag);
        let check_upd = Arc::clone(&check_update_flag);
        let cfg_clone = cfg.clone();

        thread::spawn(move || loop {
            thread::sleep(Duration::from_millis(500));
            if check_upd.swap(false, Ordering::Relaxed) {
                set_status_and_log(
                    &gui_ref,
                    StatusKind::Busy,
                    "Comprobando actualizaciones en GitHub...",
                    None,
                );
                match updater::check_and_apply_update(&cfg_clone.update_repo, true) {
                    Ok(true) => {
                        overlay::request_overlay_quit();
                        break;
                    }
                    Ok(false) => {
                        set_status_and_log(
                            &gui_ref,
                            StatusKind::Ready,
                            format!("Ya tienes la última versión (v{})", updater::CURRENT_VERSION),
                            Some(format!("Sin actualizaciones (v{} al día)", updater::CURRENT_VERSION)),
                        );
                    }
                    Err(e) => {
                        set_status_and_log(
                            &gui_ref,
                            StatusKind::Error,
                            "Error al comprobar actualización",
                            Some(format!("Update error: {e}")),
                        );
                    }
                }
            }
            let forced = force_ref.swap(false, Ordering::Relaxed);
            let stale = db_ref
                .read()
                .map(|d| {
                    d.is_stale(cfg_clone.refresh_interval_secs)
                        || d.cache.unique_bases.is_empty()
                })
                .unwrap_or(true);

            if forced || stale {
                set_status_and_log(
                    &gui_ref,
                    StatusKind::Busy,
                    "Actualizando precios desde poe.ninja...",
                    None,
                );
                match prices::fetch_and_save(&cfg_clone.league, &cache_path()) {
                    Ok(cache) => {
                        let new_db = PriceDb::from_cache(cache);
                        let league = new_db.cache.league.clone();
                        let count = new_db.cache.items.len();
                        let stash_count = new_db.cache.stash_items.len();
                        let age = new_db.age_label();
                        let updated_short = new_db.updated_at_local_str(false);
                        let updated_full = new_db.updated_at_local_str(true);
                        let rates_text = format!(
                            "1 div = {:.1} ex · {:.1} c",
                            new_db.cache.rates.exalted_per_divine,
                            new_db.cache.rates.chaos_per_divine
                        );
                        if let Ok(mut w) = db_ref.write() {
                            *w = new_db;
                        }
                        if let Ok(mut st) = state_ref.lock() {
                            st.league = league.clone();
                            st.cache_age = age;
                            st.last_updated = updated_short;
                        }
                        if let Ok(mut gst) = gui_ref.lock() {
                            gst.league = league.clone();
                            gst.item_count = count;
                            gst.stash_item_count = stash_count;
                            gst.rates_text = rates_text;
                            gst.last_updated = updated_full.clone();
                            gst.status_kind = StatusKind::Ready;
                            gst.status_text = format!(
                                "Precios actualizados ({count} runas · {stash_count} alijo)"
                            );
                            gst.push_log(format!(
                                "Precios: {count} runas / {stash_count} alijo ({updated_full})"
                            ));
                        }
                        crate::gui::notify_gui_update();
                        notify_overlay_update();
                    }
                    Err(e) => {
                        set_status_and_log(
                            &gui_ref,
                            StatusKind::Error,
                            "Error al actualizar poe.ninja",
                            Some(format!("Error poe.ninja: {e}")),
                        );
                    }
                }
            }
        });
    }

    // On-demand screen capture + OCR scanner thread (only scans when hotkey/button is pressed)
    {
        let db_ref = Arc::clone(&shared_db);
        let state_ref = Arc::clone(&overlay_state);
        let gui_ref = Arc::clone(&gui_state);
        let force_scan = Arc::clone(&force_scan_flag);
        let force_scan_all = Arc::clone(&force_scan_all_flag);
        let force_refresh = Arc::clone(&force_refresh_flag);
        let check_update = Arc::clone(&check_update_flag);
        let force_price_check = Arc::clone(&price_check_flag);
        let force_hideout = Arc::clone(&hideout_flag);
        let hotkeys_ref = Arc::clone(&hotkeys);
        let cfg_ref = Arc::clone(&shared_cfg);
        let debug_ocr = cfg.debug_ocr;
        let primary_currency = cfg.primary_currency.clone();

        thread::spawn(move || {
            ocr::init_winrt();
            let mut pinned_until_click = false;
            let mut pinned_is_temple = false;
            let mut pinned_at = Instant::now();
            let mut prev_input_down = false;
            let mut prev_pc_lbtn = false;
            let mut prev_lbutton_down = false;
            let mut last_card_ys: Vec<i32> = Vec::new();
            let mut pending_card_check_at: Option<Instant> = None;
            let mut prev_mods = capture::modifier_states();
            let mut prev_pad = capture::gamepad_buttons_mask();
            let mut prev_nav = capture::gamepad_nav_mask();
            let mut held_nav_dir: u8 = 0;
            let mut held_nav_since = Instant::now();
            let mut last_nav_repeat = Instant::now();

            loop {
                let cur_mods = capture::modifier_states();
                let cur_pad = capture::gamepad_buttons_mask();
                let newly_pad = cur_pad & !prev_pad;
                let cur_nav = capture::gamepad_nav_mask();
                let newly_nav = cur_nav & !prev_nav;

                if gui::capturing_slot().is_some() {
                    if newly_pad != 0 {
                        if let Some(name) = config::gamepad_button_to_name(newly_pad) {
                            gui::complete_external_capture(name.to_string());
                        }
                    }
                } else if !gui::is_editing_text() {
                    let hk = hotkeys_ref.lock().unwrap().clone();
                    if price_check_ui::is_price_check_visible() {
                        let nav_dir = if (cur_nav & 0x0001) != 0 {
                            1
                        } else if (cur_nav & 0x0002) != 0 {
                            2
                        } else if (cur_nav & 0x0004) != 0 {
                            3
                        } else if (cur_nav & 0x0008) != 0 {
                            4
                        } else {
                            0
                        };
                        if nav_dir != 0 {
                            let new_edge = (newly_nav & 0x000F) != 0 || nav_dir != held_nav_dir;
                            if new_edge {
                                held_nav_dir = nav_dir;
                                held_nav_since = Instant::now();
                                last_nav_repeat = Instant::now();
                                price_check_ui::navigate_price_check(nav_dir);
                            } else if held_nav_since.elapsed() >= Duration::from_millis(320)
                                && last_nav_repeat.elapsed() >= Duration::from_millis(110)
                            {
                                last_nav_repeat = Instant::now();
                                price_check_ui::navigate_price_check(nav_dir);
                            }
                        } else {
                            held_nav_dir = 0;
                        }
                        if (newly_nav & 0x1000) != 0 {
                            price_check_ui::activate_price_check_focus();
                        }
                        if (newly_nav & 0x2000) != 0 {
                            price_check_ui::hide_price_check_popup();
                        }
                        // Allow re-triggering Price Check (e.g. L3) on another item while popup is open
                        if let Some(mask) = config::parse_gamepad_button(&hk.price_check) {
                            if (newly_pad & mask) != 0 {
                                force_price_check.store(true, Ordering::Relaxed);
                            }
                        }
                    } else {
                        held_nav_dir = 0;
                        let check_binding = |spec: &str, flag: &Arc<AtomicBool>| {
                            if let Some(mask) = config::parse_gamepad_button(spec) {
                                if (newly_pad & mask) != 0 {
                                    flag.store(true, Ordering::Relaxed);
                                }
                                return;
                            }
                            if let Some(parsed) = config::parse_hotkey(spec) {
                                if parsed.modifiers == 0 && config::is_solo_modifier_vk(parsed.vk) {
                                    let fired = match parsed.vk {
                                        0x11 => cur_mods.0 && !prev_mods.0 && !cur_mods.1 && !cur_mods.2,
                                        0x12 => cur_mods.1 && !prev_mods.1 && !cur_mods.0 && !cur_mods.2,
                                        0x10 => cur_mods.2 && !prev_mods.2 && !cur_mods.0 && !cur_mods.1,
                                        _ => false,
                                    };
                                    if fired {
                                        flag.store(true, Ordering::Relaxed);
                                    }
                                }
                            }
                        };
                        check_binding(&hk.scan, &force_scan);
                        check_binding(&hk.refresh, &force_refresh);
                        check_binding(&hk.update, &check_update);
                        check_binding(&hk.hideout, &force_hideout);
                        check_binding(&hk.price_check, &force_price_check);
                    }
                }

                prev_mods = cur_mods;
                prev_pad = cur_pad;
                prev_nav = cur_nav;

                let cur_pc_lbtn = capture::is_lbutton_down();
                if cur_pc_lbtn
                    && !prev_pc_lbtn
                    && price_check_ui::should_dismiss_on_outside_click()
                {
                    price_check_ui::hide_price_check_popup();
                }
                prev_pc_lbtn = cur_pc_lbtn;

                if pinned_until_click {
                    thread::sleep(Duration::from_millis(30));
                    if !force_scan.load(Ordering::Relaxed)
                        && !force_scan_all.load(Ordering::Relaxed)
                    {
                        let input_down = if pinned_is_temple {
                            capture::is_escape_down()
                        } else {
                            capture::is_dismiss_input_down()
                        };
                        if pinned_at.elapsed() >= Duration::from_millis(250)
                            && input_down
                            && !prev_input_down
                        {
                            pinned_until_click = false;
                            pinned_is_temple = false;
                            pending_card_check_at = None;
                            last_card_ys.clear();
                            if let Ok(mut st) = state_ref.lock() {
                                st.panel = None;
                                st.temple = None;
                                st.stash = None;
                                st.pinned = false;
                            }
                            notify_overlay_update();
                            set_status_and_log(
                                &gui_ref,
                                StatusKind::Ready,
                                "Overlay cerrado — pulsa F7 para escanear",
                                None,
                            );
                            prev_input_down = input_down;
                            continue;
                        }
                        prev_input_down = input_down;

                        // While pinned in Temple mode, check the left card strip shortly after a mouse click
                        // so badges move smoothly as PoE 2 re-centers the remaining Room Cards.
                        let mut auto_rescan = false;
                        if pinned_is_temple {
                            let lb_down = capture::is_lbutton_down();
                            if !lb_down
                                && prev_lbutton_down
                                && pinned_at.elapsed() >= Duration::from_millis(250)
                            {
                                pending_card_check_at =
                                    Some(Instant::now() + Duration::from_millis(260));
                            }
                            prev_lbutton_down = lb_down;

                            if let Some(due) = pending_card_check_at {
                                if Instant::now() >= due {
                                    pending_card_check_at = None;
                                    let (sw, sh) = unsafe {
                                        (
                                            windows::Win32::UI::WindowsAndMessaging::GetSystemMetrics(
                                                windows::Win32::UI::WindowsAndMessaging::SM_CXSCREEN,
                                            )
                                            .max(1) as u32,
                                            windows::Win32::UI::WindowsAndMessaging::GetSystemMetrics(
                                                windows::Win32::UI::WindowsAndMessaging::SM_CYSCREEN,
                                            )
                                            .max(1) as u32,
                                        )
                                    };
                                    let (rx, ry, rw, rh) =
                                        temple_vision::card_diamond_strip_rect(sw, sh);
                                    if let Ok(strip) = capture::capture_region_bgra(rx, ry, rw, rh) {
                                        let cur_ys = temple_vision::detect_card_ys_in_strip(
                                            &strip.bgra,
                                            strip.width,
                                            strip.height,
                                            sh,
                                            ry,
                                        );
                                        if temple_vision::card_ys_changed(&last_card_ys, &cur_ys) {
                                            auto_rescan = true;
                                        }
                                    }
                                }
                            }
                        } else {
                            prev_lbutton_down = false;
                            pending_card_check_at = None;
                        }

                        if !auto_rescan {
                            continue;
                        }
                        // Fall through to re-scan the Temple screen cleanly
                    }
                } else {
                    thread::sleep(Duration::from_millis(50));
                    if !force_scan.load(Ordering::Relaxed)
                        && !force_scan_all.load(Ordering::Relaxed)
                    {
                        continue;
                    }
                }

                let scan_all_public = force_scan_all.swap(false, Ordering::Relaxed);
                force_scan.store(false, Ordering::Relaxed);
                let (mut scan_mode, account_name, poesessid, excluded_tabs, league_now) = {
                    let c = cfg_ref.lock().unwrap();
                    let lg = db_ref
                        .read()
                        .map(|d| d.cache.league.clone())
                        .unwrap_or_else(|_| "Standard".to_string());
                    (
                        c.scan_mode.clone(),
                        c.account_name.clone(),
                        c.poesessid.clone(),
                        c.excluded_stash_tabs.clone(),
                        lg,
                    )
                };
                if scan_all_public {
                    scan_mode = "stash".to_string();
                }

                if scan_mode == "stash" {
                    let needs_catalog = db_ref
                        .read()
                        .map(|d| {
                            d.cache.stash_items.is_empty()
                                || !d
                                    .cache
                                    .stash_items
                                    .iter()
                                    .any(|i| i.category.starts_with("Unique:"))
                                || !d
                                    .cache
                                    .stash_items
                                    .iter()
                                    .any(|i| i.category == "LineageSupportGems")
                        })
                        .unwrap_or(true);
                    if needs_catalog {
                        set_status_and_log(
                            &gui_ref,
                            StatusKind::Busy,
                            "Ampliando catálogo de precios (poe.ninja)…",
                            None,
                        );
                        let cfg_league = cfg_ref
                            .lock()
                            .map(|c| c.league.clone())
                            .unwrap_or_else(|_| "auto".to_string());
                        if let Ok(cache) = prices::fetch_and_save(&cfg_league, &cache_path()) {
                            let new_db = PriceDb::from_cache(cache);
                            let count = new_db.cache.items.len();
                            let stash_count = new_db.cache.stash_items.len();
                            let updated_full = new_db.updated_at_local_str(true);
                            let rates_text = format!(
                                "1 div = {:.1} ex · {:.1} c",
                                new_db.cache.rates.exalted_per_divine,
                                new_db.cache.rates.chaos_per_divine
                            );
                            if let Ok(mut w) = db_ref.write() {
                                *w = new_db;
                            }
                            if let Ok(mut gst) = gui_ref.lock() {
                                gst.item_count = count;
                                gst.stash_item_count = stash_count;
                                gst.rates_text = rates_text;
                                gst.last_updated = updated_full;
                                gst.push_log(format!("Catálogo alijo listo ({stash_count} ítems)"));
                            }
                        }
                    }

                    set_status_and_log(
                        &gui_ref,
                        StatusKind::Busy,
                        if scan_all_public {
                            "Consultando pestañas públicas (Trade 2)…".to_string()
                        } else {
                            "Analizando pestaña abierta en local (poe.ninja)…".to_string()
                        },
                        None,
                    );
                    let was_vis = state_ref
                        .lock()
                        .map(|s| s.panel.is_some() || s.temple.is_some() || s.stash.is_some())
                        .unwrap_or(false);
                    if was_vis {
                        if let Ok(mut st) = state_ref.lock() {
                            st.panel = None;
                            st.temple = None;
                            st.stash = None;
                            st.pinned = false;
                        }
                        notify_overlay_update();
                        thread::sleep(Duration::from_millis(40));
                    }

                    // 1) Unless explicitly running "Valorar todo (públicas)", check private Currency / Essence Tabs locally
                    let private_local = if scan_all_public {
                        None
                    } else {
                        (|| -> Option<stash_api::StashValuation> {
                            let cap = capture::capture_primary_screen().ok()?;
                            let ocr_lines =
                                ocr::ocr_from_bgra(&cap.bgra, cap.width, cap.height).ok()?;
                            let db_guard = db_ref.read().unwrap();
                            if currency_tab::is_currency_tab_open(
                                &cap.bgra,
                                cap.width,
                                cap.height,
                                &ocr_lines,
                            ) {
                                currency_tab::analyze_currency_tab_bgra(
                                    &cap.bgra,
                                    cap.width,
                                    cap.height,
                                    &db_guard,
                                )
                            } else if essence_tab::is_essence_tab_open(
                                &cap.bgra,
                                cap.width,
                                cap.height,
                                &ocr_lines,
                            ) {
                                essence_tab::analyze_essence_tab_bgra(
                                    &cap.bgra,
                                    cap.width,
                                    cap.height,
                                    &db_guard,
                                )
                            } else if ritual_vision::is_ritual_favours_open(
                                &ocr_lines,
                                cap.width,
                                cap.height,
                            ) {
                                ritual_vision::analyze_ritual_favours_bgra(
                                    &cap.bgra,
                                    cap.width,
                                    cap.height,
                                    &ocr_lines,
                                    &db_guard,
                                )
                            } else {
                                None
                            }
                        })()
                    };

                    let res = if scan_all_public {
                        let db_guard = db_ref.read().unwrap();
                        let gui_prog = Arc::clone(&gui_ref);
                        stash_api::fetch_and_value_all_public_stashes(
                            &account_name,
                            &poesessid,
                            &league_now,
                            &excluded_tabs,
                            &db_guard,
                            |msg| {
                                set_status_and_log(&gui_prog, StatusKind::Busy, msg, None);
                            },
                        )
                    } else {
                        match private_local {
                            Some(val) => Ok(val),
                            None => Err(
                                "Abre Currency o Essences para valorar en local con F7 (o usa \"Valorar todo (públicas)\")."
                                    .to_string(),
                            ),
                        }
                    };
                    match res {
                        Ok(val) => {
                            let tot_fmt = val.total_formatted();
                            let tab_disp = if val.tab_filter.is_empty() {
                                "todas".to_string()
                            } else {
                                val.tab_filter.clone()
                            };
                            let mut summary_rows = vec![format!(
                                "Total ({tab_disp}): {tot_fmt}  |  {} val. / {} sin precio",
                                val.priced_count, val.unpriced_count
                            )];
                            for it in &val.items {
                                let qty = if it.stack_size > 1 {
                                    format!("{}x ", it.stack_size)
                                } else {
                                    String::new()
                                };
                                if it.has_price {
                                    summary_rows.push(format!(
                                        "[VAL] {qty}{} -> {}",
                                        it.name,
                                        prices::format_div_ex_cha(
                                            it.total_div,
                                            it.total_ex,
                                            it.total_cha
                                        )
                                    ));
                                } else {
                                    let kind = if it.rarity.eq_ignore_ascii_case("rare") {
                                        "raro"
                                    } else {
                                        "sin precio"
                                    };
                                    summary_rows.push(format!("[SIN] {qty}{} ({kind})", it.name));
                                }
                            }
                            if val.items.is_empty() {
                                summary_rows.push(format!(
                                    "No hay ítems públicos sin precio en \"{tab_disp}\". Pon la pestaña pública sin precio."
                                ));
                            }
                            let val_for_gui = val.clone();
                            if scan_all_public {
                                // Show Trade 2 public scan results directly inside the GUI window
                                // instead of popping up the floating in-game overlay on top of it.
                                pinned_until_click = false;
                                pinned_is_temple = false;
                                if let Ok(mut st) = state_ref.lock() {
                                    st.panel = None;
                                    st.temple = None;
                                    st.stash = None;
                                    st.pinned = false;
                                }
                                notify_overlay_update();
                            } else {
                                pinned_until_click = true;
                                pinned_is_temple = false;
                                pinned_at = Instant::now();
                                prev_input_down = capture::is_dismiss_input_down();

                                if let Ok(mut st) = state_ref.lock() {
                                    st.panel = None;
                                    st.temple = None;
                                    st.stash = Some(val);
                                    st.pinned = true;
                                }
                                notify_overlay_update();
                            }

                            let is_ritual = val_for_gui.tab_filter == "Ritual Favours";
                            let rates_now = db_ref.read().unwrap().cache.rates.clone();
                            if let Ok(mut gst) = gui_ref.lock() {
                                if is_ritual {
                                    gst.last_rows = summary_rows;
                                    gst.status_kind = StatusKind::Ready;
                                    gst.status_text = format!(
                                        "Ritual Omens: {} detectados  |  Total: {tot_fmt}",
                                        val_for_gui.items.len()
                                    );
                                    gst.push_log(format!(
                                        "Ritual Favours: {} omens ({tot_fmt})",
                                        val_for_gui.items.len()
                                    ));
                                } else {
                                    let diff = gst
                                        .stash_cache
                                        .apply_valuation(&val_for_gui, scan_all_public);
                                    let _ = stash_history::save_stash_cache(&gst.stash_cache);
                                    let cache_copy = gst.stash_cache.clone();
                                    gst.daily_balance.sync_from_cache(&cache_copy);
                                    let _ = stash_history::save_daily_balance(&gst.daily_balance);
                                    stash_history::record_snapshot_from_cache(
                                        &mut gst.stash_history,
                                        &cache_copy,
                                        &diff,
                                    );
                                    let (day_div, _, _, _) = cache_copy.totals();
                                    let merged_val = cache_copy
                                        .to_combined_valuation(&rates_now, &account_name, &league_now)
                                        .unwrap_or(val_for_gui);
                                    let merged_breakdown = {
                                        let db_guard = db_ref.read().unwrap();
                                        stash_history::compute_category_breakdown(&merged_val, &db_guard)
                                    };
                                    gst.last_stash = Some(merged_val);
                                    gst.stash_breakdown = merged_breakdown;
                                    gst.last_rows = summary_rows;
                                    gst.status_kind = StatusKind::Ready;
                                    if scan_all_public {
                                        gst.status_text = format!(
                                            "Públicas (Trade 2): {tot_fmt}  |  Hoy: {day_div:.2} div"
                                        );
                                        gst.push_log(format!(
                                            "Trade 2 públicas ({tab_disp}): {tot_fmt} (hoy {day_div:.2}d)"
                                        ));
                                    } else {
                                        gst.status_text = format!(
                                            "Alijo local ({tab_disp}): {tot_fmt}  |  Hoy: {day_div:.2} div"
                                        );
                                        gst.push_log(format!(
                                            "Alijo local \"{tab_disp}\": {tot_fmt} (hoy {day_div:.2}d)"
                                        ));
                                    }
                                }
                            }
                            if scan_all_public {
                                crate::gui::reset_tab_filter();
                            }
                            crate::gui::reset_main_scroll();
                            crate::gui::notify_gui_update();
                        }
                        Err(e) => {
                            pinned_until_click = false;
                            set_status_and_log(
                                &gui_ref,
                                StatusKind::Error,
                                e.clone(),
                                Some(format!("Alijo error: {e}")),
                            );
                        }
                    }
                    continue;
                }

                // F7 pressed: clear any existing overlay first so it is not captured in OCR
                set_status_and_log(
                    &gui_ref,
                    StatusKind::Busy,
                    "Analizando pantalla (OCR)…",
                    None,
                );
                let was_visible = state_ref
                    .lock()
                    .map(|s| s.panel.is_some() || s.temple.is_some() || s.stash.is_some())
                    .unwrap_or(false);
                if was_visible {
                    if let Ok(mut st) = state_ref.lock() {
                        st.panel = None;
                        st.temple = None;
                        st.stash = None;
                        st.pinned = false;
                    }
                    notify_overlay_update();
                    thread::sleep(Duration::from_millis(40));
                }

                let cap = match capture::capture_primary_screen() {
                    Ok(c) => c,
                    Err(e) => {
                        set_status_and_log(
                            &gui_ref,
                            StatusKind::Error,
                            "Error al capturar pantalla",
                            Some(format!("Captura error: {e}")),
                        );
                        pinned_until_click = false;
                        continue;
                    }
                };

                let lines = match ocr::ocr_from_bgra(&cap.bgra, cap.width, cap.height) {
                    Ok(l) => l,
                    Err(e) => {
                        set_status_and_log(
                            &gui_ref,
                            StatusKind::Error,
                            "Error en Windows OCR",
                            Some(format!("OCR error: {e}")),
                        );
                        pinned_until_click = false;
                        continue;
                    }
                };

                if scan_mode == "ritual" {
                    let ritual_val = {
                        let db_guard = db_ref.read().unwrap();
                        ritual_vision::analyze_ritual_favours_bgra(
                            &cap.bgra,
                            cap.width,
                            cap.height,
                            &lines,
                            &db_guard,
                        )
                    };
                    if let Some(val) = ritual_val {
                        let max_cha = val
                            .items
                            .iter()
                            .map(|i| i.total_cha)
                            .fold(0.0f64, f64::max);
                        let mut summary_rows: Vec<String> = val
                            .items
                            .iter()
                            .map(|it| {
                                let is_best = max_cha > 0.01 && (it.total_cha - max_cha).abs() < 1e-6;
                                let tag = if is_best { "[BEST] " } else { "" };
                                format!("{tag}{} -> {:.1}c", it.name, it.total_cha)
                            })
                            .collect();
                        summary_rows.sort_by(|a, b| b.starts_with("[BEST]").cmp(&a.starts_with("[BEST]")));
                        let n_omens = val.items.len();
                        let tot_fmt = val.total_formatted();
                        pinned_until_click = true;
                        pinned_is_temple = false;
                        pinned_at = Instant::now();
                        prev_input_down = capture::is_dismiss_input_down();

                        if let Ok(mut st) = state_ref.lock() {
                            st.panel = None;
                            st.temple = None;
                            st.stash = Some(val);
                            st.pinned = true;
                        }
                        notify_overlay_update();
                        if let Ok(mut gst) = gui_ref.lock() {
                            gst.last_rows = summary_rows;
                            gst.status_kind = StatusKind::Ready;
                            gst.status_text = format!(
                                "Ritual Omens: {n_omens} detectados  |  Total: {tot_fmt}"
                            );
                            gst.push_log(format!("Ritual Favours: {n_omens} omens ({tot_fmt})"));
                        }
                        crate::gui::notify_gui_update();
                    } else {
                        pinned_until_click = false;
                        set_status_and_log(
                            &gui_ref,
                            StatusKind::Error,
                            "No se detectó la ventana Favours de Ritual",
                            Some("F7: Ritual Favours no encontrado en pantalla".to_string()),
                        );
                    }
                    continue;
                }

                if scan_mode == "temple" {
                    if temple_vision::is_temple_console(&lines) {
                        if let Some(plan) =
                            temple_vision::analyze_temple_bgra(&cap.bgra, cap.width, cap.height, &lines)
                        {
                            let mut summary_rows: Vec<String> = if plan.steps.is_empty() {
                                vec![format!(
                                    "Sin cartas compatibles para avanzar (faltan {} pasos hasta Atziri)",
                                    plan.remaining_steps_to_atziri
                                )]
                            } else {
                                plan.steps
                                    .iter()
                                    .map(|s| {
                                        let kind_tag = if s.is_side_room { "Sala lateral" } else { "Camino" };
                                        format!(
                                            "{}. [{}] {} (Carta #{}) -> Casilla ({},{})",
                                            s.step_num,
                                            kind_tag,
                                            s.card_name,
                                            s.card_slot + 1,
                                            s.target_u,
                                            s.target_v
                                        )
                                    })
                                    .collect()
                            };
                            for tip in &plan.synergy_tips {
                                summary_rows.push(format!("• {tip}"));
                            }
                            let rem = plan.remaining_steps_to_atziri;
                            let placed = plan.steps.len();

                            pinned_until_click = true;
                            pinned_is_temple = true;
                            pinned_at = Instant::now();
                            prev_input_down = capture::is_escape_down();
                            prev_lbutton_down = capture::is_lbutton_down();
                            pending_card_check_at = None;
                            let (rx, ry, rw, rh) =
                                temple_vision::card_diamond_strip_rect(cap.width, cap.height);
                            let mut strip_buf =
                                vec![0u8; (rw as usize) * (rh as usize) * 4];
                            let full_stride = (cap.width as usize) * 4;
                            let strip_stride = (rw as usize) * 4;
                            for row in 0..rh as usize {
                                let src_off = ((ry as usize) + row) * full_stride + (rx as usize) * 4;
                                let dst_off = row * strip_stride;
                                if src_off + strip_stride <= cap.bgra.len() {
                                    strip_buf[dst_off..dst_off + strip_stride]
                                        .copy_from_slice(&cap.bgra[src_off..src_off + strip_stride]);
                                }
                            }
                            last_card_ys = temple_vision::detect_card_ys_in_strip(
                                &strip_buf,
                                rw as u32,
                                rh as u32,
                                cap.height,
                                ry,
                            );

                            if let Ok(mut st) = state_ref.lock() {
                                st.panel = None;
                                st.temple = Some(plan);
                                st.pinned = true;
                            }
                            notify_overlay_update();

                            if let Ok(mut gst) = gui_ref.lock() {
                                gst.last_rows = summary_rows;
                                gst.status_kind = StatusKind::Ready;
                                gst.status_text = if placed == 0 {
                                    format!("Templo: ninguna Path en mano avanza ({rem} pasos)")
                                } else {
                                    format!("Templo: {placed} pasos listos ({rem} restantes a Atziri)")
                                };
                                gst.push_log(format!("Templo analizado ({rem} pasos a Atziri)"));
                            }
                            crate::gui::notify_gui_update();
                        }
                    } else {
                        pinned_until_click = false;
                        pinned_is_temple = false;
                        set_status_and_log(
                            &gui_ref,
                            StatusKind::Error,
                            "No se detectó Temple Console",
                            Some("Modo Templo: consola no encontrada en pantalla".to_string()),
                        );
                    }
                    continue;
                }

                let (detected, league, age, updated_short) = {
                    let db_guard = db_ref.read().unwrap();
                    let pass1 = parser::detect_panel(&lines, &db_guard);

                    let (crop_x, crop_y, crop_r, crop_b) = if let Some(ref p1) = pass1 {
                        let min_row_x = p1.rows.iter().map(|r| r.x).min().unwrap_or(0);
                        let cx = (min_row_x - 60)
                            .min(p1.anchor_right_x - 620)
                            .max(0) as u32;
                        let cr = (p1.anchor_right_x + 48).min(cap.width as i32) as u32;
                        let cy = (p1.top_y - 160).max(0) as u32;
                        let last_bottom = p1
                            .rows
                            .last()
                            .map(|r| r.y + r.height)
                            .unwrap_or(p1.top_y + 200);
                        let cb = (last_bottom + 240).min(cap.height as i32) as u32;
                        (cx, cy, cr, cb)
                    } else {
                        (0, 0, (cap.width / 2).max(1), ((cap.height * 3) / 4).max(1))
                    };

                    let (pass2, pass3) = if crop_r > crop_x + 40 && crop_b > crop_y + 40 {
                        let cropped = capture::crop_and_upscale_2x(
                            &cap,
                            crop_x,
                            crop_y,
                            crop_r - crop_x,
                            crop_b - crop_y,
                        );
                        let p2 = if let Ok(crop_lines) =
                            ocr::ocr_from_bgra(&cropped.bgra, cropped.width, cropped.height)
                        {
                            let mapped: Vec<ocr::OcrLine> = crop_lines
                                .into_iter()
                                .map(|l| ocr::OcrLine {
                                    text: l.text,
                                    x: crop_x as i32 + (l.x / 2),
                                    y: crop_y as i32 + (l.y / 2),
                                    width: (l.width / 2).max(1),
                                    height: (l.height / 2).max(1),
                                })
                                .collect();
                            if debug_ocr {
                                println!("[Debug OCR Pass 2] {} líneas:", mapped.len());
                                for l in &mapped {
                                    println!("  [y={:<4}] {}", l.y, l.text);
                                }
                            }
                            parser::detect_panel(&mapped, &db_guard)
                        } else {
                            None
                        };

                        let hc = capture::to_high_contrast(&cropped);
                        let p3 = if let Ok(hc_lines) =
                            ocr::ocr_from_bgra(&hc.bgra, hc.width, hc.height)
                        {
                            let mapped: Vec<ocr::OcrLine> = hc_lines
                                .into_iter()
                                .map(|l| ocr::OcrLine {
                                    text: l.text,
                                    x: crop_x as i32 + (l.x / 2),
                                    y: crop_y as i32 + (l.y / 2),
                                    width: (l.width / 2).max(1),
                                    height: (l.height / 2).max(1),
                                })
                                .collect();
                            if debug_ocr {
                                println!("[Debug OCR Pass 3 HC] {} líneas:", mapped.len());
                                for l in &mapped {
                                    println!("  [y={:<4}] {}", l.y, l.text);
                                }
                            }
                            parser::detect_panel(&mapped, &db_guard)
                        } else {
                            None
                        };

                        (p2, p3)
                    } else {
                        (None, None)
                    };

                    (
                        parser::merge_panels(parser::merge_panels(pass1, pass2), pass3),
                        db_guard.cache.league.clone(),
                        db_guard.age_label(),
                        db_guard.updated_at_local_str(false),
                    )
                };

                if let Some(panel) = detected {
                    let summary_rows: Vec<String> = panel
                        .rows
                        .iter()
                        .map(|r| {
                            let p = if r.has_price {
                                format_price(
                                    r.total_divine,
                                    r.total_exalted,
                                    r.total_chaos,
                                    &primary_currency,
                                )
                            } else {
                                "Sin precio".to_string()
                            };
                            let tag = if r.is_best { " [BEST]" } else { "" };
                            format!("{}x {} -> {}{}", r.quantity, r.item_name, p, tag)
                        })
                        .collect();
                    let n = panel.rows.len();

                    pinned_until_click = true;
                    pinned_is_temple = false;
                    pinned_at = Instant::now();
                    prev_input_down = capture::is_dismiss_input_down();

                    if let Ok(mut st) = state_ref.lock() {
                        st.panel = Some(panel);
                        st.temple = None;
                        st.league = league;
                        st.cache_age = age;
                        st.last_updated = updated_short;
                        st.pinned = true;
                    }
                    notify_overlay_update();

                    if let Ok(mut gst) = gui_ref.lock() {
                        gst.last_rows = summary_rows;
                        gst.status_kind = StatusKind::Ready;
                        gst.status_text = format!("{n} filas detectadas (fijo hasta clic/Esc)");
                        gst.push_log(format!("F7: detectadas {n} filas"));
                    }
                    crate::gui::notify_gui_update();
                } else {
                    pinned_until_click = false;
                    pinned_is_temple = false;
                    set_status_and_log(
                        &gui_ref,
                        StatusKind::Error,
                        "No se detectó Runeshape Combinations",
                        Some("F7: panel no encontrado en pantalla".to_string()),
                    );
                }
            }
        });
    }

    let shared = OverlayShared {
        state: overlay_state,
        force_scan_flag: Arc::clone(&force_scan_flag),
        force_refresh_flag: Arc::clone(&force_refresh_flag),
        check_update_flag: Arc::clone(&check_update_flag),
        price_check_flag: Arc::clone(&price_check_flag),
        hideout_flag: Arc::clone(&hideout_flag),
        hotkeys: Arc::clone(&hotkeys),
        offset_x: cfg.overlay_offset_x,
    };

    let gui_shared = GuiShared {
        state: gui_state,
        force_scan_flag,
        force_scan_all_flag,
        force_refresh_flag,
        check_update_flag,
        hotkeys,
        config: shared_cfg,
    };

    if let Err(e) = overlay::run_app_loop(shared, gui_shared, &cfg) {
        eprintln!("Error en UI/overlay: {e}");
        std::process::exit(1);
    }
}

/// Instantly opens PoE 2 chat, types `/hideout` (layout-independent via Unicode), and presses Enter.
fn send_hideout_command() {
    use windows::core::{w, PCWSTR};
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE,
        VIRTUAL_KEY, VK_CONTROL, VK_MENU, VK_RETURN, VK_SHIFT,
    };
    use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, SetForegroundWindow};

    unsafe {
        if !capture::is_poe2_foreground() {
            let poe_hwnd = FindWindowW(PCWSTR::null(), w!("Path of Exile 2"))
                .ok()
                .filter(|h| h.0 as isize != 0)
                .or_else(|| {
                    FindWindowW(PCWSTR::null(), w!("Path of Exile"))
                        .ok()
                        .filter(|h| h.0 as isize != 0)
                });
            let Some(h) = poe_hwnd else {
                return;
            };
            let _ = SetForegroundWindow(h);
            thread::sleep(Duration::from_millis(25));
        }

        let mk_vk = |vk: u16, up: bool| INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VIRTUAL_KEY(vk),
                    wScan: 0,
                    dwFlags: if up { KEYEVENTF_KEYUP } else { Default::default() },
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        };
        let mk_uni = |ch: u16, up: bool| INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VIRTUAL_KEY(0),
                    wScan: ch,
                    dwFlags: if up {
                        KEYEVENTF_UNICODE | KEYEVENTF_KEYUP
                    } else {
                        KEYEVENTF_UNICODE
                    },
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        };

        // Release any modifier keys from the hotkey and open chat with Enter
        let open_inputs = [
            mk_vk(VK_CONTROL.0, true),
            mk_vk(VK_MENU.0, true),
            mk_vk(VK_SHIFT.0, true),
            mk_vk(VK_RETURN.0, false),
            mk_vk(VK_RETURN.0, true),
        ];
        let _ = SendInput(&open_inputs, std::mem::size_of::<INPUT>() as i32);
        thread::sleep(Duration::from_millis(18));

        // Type `/hideout` using layout-independent Unicode events
        let mut msg_inputs = Vec::with_capacity(18);
        for ch in "/hideout".encode_utf16() {
            msg_inputs.push(mk_uni(ch, false));
            msg_inputs.push(mk_uni(ch, true));
        }
        let _ = SendInput(&msg_inputs, std::mem::size_of::<INPUT>() as i32);
        thread::sleep(Duration::from_millis(10));

        let submit_inputs = [mk_vk(VK_RETURN.0, false), mk_vk(VK_RETURN.0, true)];
        let _ = SendInput(&submit_inputs, std::mem::size_of::<INPUT>() as i32);
    }
}
