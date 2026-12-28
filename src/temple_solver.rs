use std::collections::{HashSet, VecDeque};

pub const DIR_NE: u8 = 1; // +u
pub const DIR_SW: u8 = 2; // -u
pub const DIR_NW: u8 = 4; // +v
pub const DIR_SE: u8 = 8; // -v
pub const DIR_ALL: u8 = DIR_NE | DIR_SW | DIR_NW | DIR_SE;

pub fn opp_dir(d: u8) -> u8 {
    match d {
        DIR_NE => DIR_SW,
        DIR_SW => DIR_NE,
        DIR_NW => DIR_SE,
        DIR_SE => DIR_NW,
        _ => 0,
    }
}

pub fn dir_delta(d: u8) -> (i32, i32) {
    match d {
        DIR_NE => (1, 0),
        DIR_SW => (-1, 0),
        DIR_NW => (0, 1),
        DIR_SE => (0, -1),
        _ => (0, 0),
    }
}

pub fn doors_label(doors: u8) -> String {
    let mut parts = Vec::new();
    if (doors & DIR_NE) != 0 {
        parts.push("NE");
    }
    if (doors & DIR_SW) != 0 {
        parts.push("SO");
    }
    if (doors & DIR_NW) != 0 {
        parts.push("NO");
    }
    if (doors & DIR_SE) != 0 {
        parts.push("SE");
    }
    if parts.is_empty() {
        "-".to_string()
    } else {
        parts.join("+")
    }
}

/// Vaal Temple placement rules ported from PoE 2 game behavior and cross-checked with
/// HonorCodes/a-temple-solver (MPL-2.0, https://github.com/HonorCodes/a-temple-solver).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RoomKind {
    Path,
    Guardhouse,
    Commander,
    Armoury,
    Bronzeworks,
    Generator,
    Spymaster,
    LegionBarracks,
    Synthflesh,
    TranscendentBarracks,
    FleshSurgeon,
    GolemWorks,
    Alchemy,
    Thaumaturge,
    Corruption,
    Sacrificial,
    RoyalAccess,
    Extraction,
    KisharaVault,
    TabletVault,
    SealedVault,
    Other,
}

pub fn is_restricted_room(k: RoomKind) -> bool {
    matches!(
        k,
        RoomKind::RoyalAccess
            | RoomKind::Extraction
            | RoomKind::KisharaVault
            | RoomKind::TabletVault
    )
}

pub fn classify_room_card(name: &str, is_path: bool) -> RoomKind {
    if is_path {
        return RoomKind::Path;
    }
    let l = name.to_lowercase();
    if l.contains("royal access") || l.contains("access chamber") {
        RoomKind::RoyalAccess
    } else if l.contains("extraction") {
        RoomKind::Extraction
    } else if l.contains("kishara") {
        RoomKind::KisharaVault
    } else if l.contains("tablet research")
        || l.contains("research vault")
        || l.contains("resfarch")
        || l.contains("research")
    {
        RoomKind::TabletVault
    } else if l.contains("legion") {
        RoomKind::LegionBarracks
    } else if l.contains("transcendent") {
        RoomKind::TranscendentBarracks
    } else if l.contains("guardhouse") || l.contains("uardhouse") || l.contains("guard") || l.contains("garrison") || l.contains("barracks") || l.contains("hall of war") {
        RoomKind::Guardhouse
    } else if l.contains("commander") || l.contains("ommander") {
        RoomKind::Commander
    } else if l.contains("armoury") || l.contains("armory") || l.contains("foundry") || l.contains("depot") {
        RoomKind::Armoury
    } else if l.contains("bronzeworks") || l.contains("bronzlworks") || l.contains("bronziworks") || l.contains("smithy") || l.contains("forge") {
        RoomKind::Bronzeworks
    } else if l.contains("generator") || l.contains("dynamo") || l.contains("solar nexus") {
        RoomKind::Generator
    } else if l.contains("spymaster") {
        RoomKind::Spymaster
    } else if l.contains("prosthetic") || l.contains("synthflesh") || l.contains("synth lab") {
        RoomKind::Synthflesh
    } else if l.contains("surgeon") {
        RoomKind::FleshSurgeon
    } else if l.contains("golem") || l.contains("workshop") {
        RoomKind::GolemWorks
    } else if l.contains("alchemy") || l.contains("chamber of souls") {
        RoomKind::Alchemy
    } else if l.contains("thaumaturge") {
        RoomKind::Thaumaturge
    } else if l.contains("corruption") || l.contains("crimson hall") {
        RoomKind::Corruption
    } else if l.contains("sacrific") || l.contains("altar") {
        RoomKind::Sacrificial
    } else if l.contains("sealed vault")
        || l.contains("treasure vault")
        || l.contains("vault")
        || l.contains("valilt")
        || l.contains("vauit")
    {
        RoomKind::SealedVault
    } else {
        RoomKind::Other
    }
}

/// Official PoE 2 Vaal Temple direct-neighbor compatibility matrix (cross-checked with
/// HonorCodes/a-temple-solver rooms.mjs).
pub fn is_neighbor_allowed(a: RoomKind, b: RoomKind) -> bool {
    use RoomKind::*;
    if a == Path || b == Path || is_restricted_room(a) || is_restricted_room(b) {
        return true;
    }
    if a == b {
        return false; // No identical Content Rooms directly adjacent
    }
    let (x, y) = if (a as u8) <= (b as u8) { (a, b) } else { (b, a) };
    matches!(
        (x, y),
        (Guardhouse, Commander)
            | (Guardhouse, Armoury)
            | (Guardhouse, Spymaster)
            | (Guardhouse, Synthflesh)
            | (Commander, TranscendentBarracks)
            | (Armoury, Bronzeworks)
            | (Armoury, LegionBarracks)
            | (Armoury, Alchemy)
            | (Bronzeworks, GolemWorks)
            | (Generator, Thaumaturge)
            | (Generator, Sacrificial)
            | (Spymaster, LegionBarracks)
            | (LegionBarracks, Synthflesh)
            | (Synthflesh, TranscendentBarracks)
            | (Synthflesh, FleshSurgeon)
            | (Alchemy, Thaumaturge)
            | (Thaumaturge, Corruption)
            | (Thaumaturge, Sacrificial)
            | (Corruption, Sacrificial)
    )
}

/// Rooms that upgrade `target` directly by adjacency (from HonorCodes/a-temple-solver rooms.mjs).
fn upgrades_room(target: RoomKind, source: RoomKind) -> bool {
    use RoomKind::*;
    match target {
        Guardhouse => matches!(source, Commander | Armoury),
        Commander => matches!(source, Guardhouse | TranscendentBarracks),
        Armoury => matches!(source, Bronzeworks | Alchemy),
        Bronzeworks => source == GolemWorks,
        LegionBarracks => source == Armoury,
        Synthflesh => source == FleshSurgeon,
        FleshSurgeon => source == Synthflesh,
        Alchemy => source == Thaumaturge,
        Thaumaturge => source == Sacrificial,
        Corruption => matches!(source, Thaumaturge | Sacrificial),
        Generator => matches!(source, Thaumaturge | Sacrificial),
        _ => false,
    }
}

/// Rooms that convert `target` directly by adjacency (Garrison <-> Spymaster / Synthflesh).
fn converts_room(target: RoomKind, source: RoomKind) -> bool {
    use RoomKind::*;
    matches!(
        (target, source),
        (Guardhouse, Spymaster | Synthflesh)
            | (Spymaster, Guardhouse)
            | (Synthflesh, Guardhouse | LegionBarracks)
    )
}

fn paired_room(r: RoomKind) -> Option<RoomKind> {
    use RoomKind::*;
    match r {
        Alchemy => Some(Armoury),
        Armoury => Some(Alchemy),
        Thaumaturge => Some(Corruption),
        Corruption => Some(Thaumaturge),
        _ => None,
    }
}

fn resolve_tile_room(
    grid: &[[TempleTile; 9]; 9],
    placed_kinds: &[[Option<RoomKind>; 9]; 9],
    ru: usize,
    rv: usize,
) -> Option<RoomKind> {
    placed_kinds[ru][rv].or_else(|| match grid[ru][rv].kind {
        TileKind::Guardhouse => Some(RoomKind::Guardhouse),
        TileKind::Commander => Some(RoomKind::Commander),
        TileKind::Path => Some(RoomKind::Path),
        TileKind::ContentRoom => Some(RoomKind::Other),
        _ => None,
    })
}

/// Returns true if a `Commander` is reachable from `(start_u, start_v)` walking through
/// non-Path Content Rooms (mirrors `commanderInChain` in HonorCodes/a-temple-solver).
fn commander_in_chain(
    grid: &[[TempleTile; 9]; 9],
    placed_kinds: &[[Option<RoomKind>; 9]; 9],
    start_u: usize,
    start_v: usize,
) -> bool {
    let mut visited = [[false; 9]; 9];
    let mut q = VecDeque::new();
    visited[start_u][start_v] = true;
    q.push_back((start_u, start_v));
    while let Some((cu, cv)) = q.pop_front() {
        let Some(rk) = resolve_tile_room(grid, placed_kinds, cu, cv) else {
            continue;
        };
        if rk == RoomKind::Commander {
            return true;
        }
        if rk == RoomKind::Path {
            continue;
        }
        for &d in &ALL_DIRS {
            let (du, dv) = dir_delta(d);
            let nu = cu as i32 + du;
            let nv = cv as i32 + dv;
            if (0..9).contains(&nu) && (0..9).contains(&nv) {
                let (nu, nv) = (nu as usize, nv as usize);
                if visited[nu][nv] {
                    continue;
                }
                if let Some(nr) = resolve_tile_room(grid, placed_kinds, nu, nv) {
                    if is_neighbor_allowed(rk, nr) {
                        visited[nu][nv] = true;
                        q.push_back((nu, nv));
                    }
                }
            }
        }
    }
    false
}

/// Away from a Path, a room can only attach to `source` if one upgrades/converts the other
/// and `source` still has an open upgrade slot (mirrors `gainsNothing` in a-temple-solver).
pub fn gains_nothing(
    grid: &[[TempleTile; 9]; 9],
    placed_kinds: &[[Option<RoomKind>; 9]; 9],
    from_u: usize,
    from_v: usize,
    cand: RoomKind,
) -> bool {
    let Some(source) = resolve_tile_room(grid, placed_kinds, from_u, from_v) else {
        return true;
    };
    if source == RoomKind::Path
        || source == RoomKind::RoyalAccess
        || upgrades_room(cand, source)
        || converts_room(cand, source)
    {
        return false;
    }
    if !upgrades_room(source, cand) {
        return true;
    }
    let slot_limit = if source == RoomKind::Alchemy { 2 } else { 1 };
    let mut existing = 0usize;
    for &d in &ALL_DIRS {
        let (du, dv) = dir_delta(d);
        let nu = from_u as i32 + du;
        let nv = from_v as i32 + dv;
        if (0..9).contains(&nu) && (0..9).contains(&nv) {
            let (nu, nv) = (nu as usize, nv as usize);
            if let Some(nr) = resolve_tile_room(grid, placed_kinds, nu, nv) {
                if nr == cand && is_neighbor_allowed(source, nr) {
                    existing += 1;
                }
            }
        }
    }
    existing >= slot_limit
}

/// Checks PoE 2's hard illegal placement rules (Unique room, pairedRoom bidirectional,
/// Synthflesh Tier-I Guardhouse, Spymaster/Commander chain, Generator exit, and same-type rules).
pub fn violates_trt_or_unique(
    grid: &[[TempleTile; 9]; 9],
    u: usize,
    v: usize,
    cand: RoomKind,
    placed_kinds: &[[Option<RoomKind>; 9]; 9],
) -> bool {
    use RoomKind::*;
    // Sacrificial Chamber is UNIQUE: max 1 per temple
    if cand == Sacrificial {
        for r in 0..9 {
            for c in 0..9 {
                if placed_kinds[r][c] == Some(Sacrificial) {
                    return true;
                }
            }
        }
    }

    let tile_room = |ru: usize, rv: usize| resolve_tile_room(grid, placed_kinds, ru, rv);

    let mut neighbors = Vec::with_capacity(4);
    for &d in &ALL_DIRS {
        let (du, dv) = dir_delta(d);
        let nu = u as i32 + du;
        let nv = v as i32 + dv;
        if (0..9).contains(&nu) && (0..9).contains(&nv) {
            neighbors.push((nu as usize, nv as usize, d));
        }
    }

    let count_around = |ru: usize, rv: usize, target: RoomKind| -> usize {
        let mut cnt = 0;
        for &d in &ALL_DIRS {
            let (du, dv) = dir_delta(d);
            let nu = ru as i32 + du;
            let nv = rv as i32 + dv;
            if (0..9).contains(&nu) && (0..9).contains(&nv) {
                if tile_room(nu as usize, nv as usize) == Some(target) {
                    cnt += 1;
                }
            }
        }
        cnt
    };

    // Generator requires at least one ORIGINAL (non-converted) Path with a door pointing into it
    if cand == Generator {
        let has_path_exit = neighbors.iter().any(|&(nu, nv, d)| {
            tile_room(nu, nv) == Some(Path)
                && !grid[nu][nv].converted
                && (grid[nu][nv].doors & opp_dir(d)) != 0
        });
        if !has_path_exit {
            return true;
        }
    }

    // Bidirectional pairedRoom check (Alchemy<->Armoury, Thaumaturge<->Corruption)
    if let Some(blocked) = paired_room(cand) {
        let adj_blocked = neighbors
            .iter()
            .filter(|&&(nu, nv, _)| tile_room(nu, nv) == Some(blocked))
            .count();
        if adj_blocked > 1 {
            return true;
        }
        for &(nu, nv, _) in &neighbors {
            if tile_room(nu, nv) == Some(blocked) && count_around(nu, nv, cand) >= 1 {
                return true;
            }
        }
    }

    for &(nu, nv, _) in &neighbors {
        let Some(nr) = tile_room(nu, nv) else { continue };
        // Same room directly touching is forbidden
        if nr == cand && cand != Path {
            return true;
        }
        // T-R-T & conversion rules verified from PoE 2 & HonorCodes/a-temple-solver
        match (cand, nr) {
            // Synthflesh Lab can ONLY convert a Tier I Guardhouse
            (Synthflesh, Guardhouse) if grid[nu][nv].tier > 1 => return true,
            // Spymaster cannot touch a Guardhouse that is in a chain with a Commander
            (Spymaster, Guardhouse)
                if count_around(nu, nv, Spymaster) >= 1
                    || count_around(nu, nv, Commander) >= 1
                    || commander_in_chain(grid, placed_kinds, nu, nv) =>
            {
                return true
            }
            (Guardhouse, Spymaster)
                if neighbors.iter().any(|&(au, av, _)| {
                    matches!(tile_room(au, av), Some(Synthflesh | Commander))
                }) =>
            {
                return true
            }
            (Armoury, Guardhouse)
                if count_around(nu, nv, Armoury) >= 1
                    || count_around(nu, nv, Synthflesh) >= 1 =>
            {
                return true
            }
            (Synthflesh, Guardhouse)
                if count_around(nu, nv, Synthflesh) >= 1
                    || count_around(nu, nv, Armoury) >= 1 =>
            {
                return true
            }
            (Commander, Guardhouse) if count_around(nu, nv, Spymaster) >= 1 => return true,
            _ => {}
        }
    }
    false
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TileKind {
    Empty,
    Path,
    Guardhouse,
    Commander,
    ContentRoom,
    Architect,
}

#[derive(Debug, Clone, Copy)]
#[allow(dead_code)]
pub struct TempleTile {
    pub kind: TileKind,
    pub doors: u8,
    /// PoE 2 live placement highlight: 0 = none/blocked, 1 = dim green valid, 2 = bright green synergy
    pub valid_green: u8,
    /// True if this Path was converted from a lost room (links rooms, cannot anchor new Path/Generator)
    pub converted: bool,
    /// Room tier (1..=4); used e.g. to enforce Synthflesh only converting Tier I Guardhouse
    pub tier: u8,
    pub screen_x: i32,
    pub screen_y: i32,
}

impl Default for TempleTile {
    fn default() -> Self {
        Self {
            kind: TileKind::Empty,
            doors: 0,
            valid_green: 0,
            converted: false,
            tier: 1,
            screen_x: 0,
            screen_y: 0,
        }
    }
}

#[derive(Debug, Clone)]
pub struct RoomCard {
    pub slot: usize,
    pub name: String,
    pub is_path: bool,
    pub doors: u8,
    pub screen_x: i32,
    pub screen_y: i32,
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct PlacementStep {
    pub step_num: usize,
    pub card_slot: usize,
    pub card_name: String,
    pub card_doors: u8,
    pub is_side_room: bool,
    pub card_x: i32,
    pub card_y: i32,
    pub target_u: usize,
    pub target_v: usize,
    pub target_x: i32,
    pub target_y: i32,
}

#[derive(Debug, Clone)]
pub struct TemplePlan {
    pub steps: Vec<PlacementStep>,
    pub synergy_tips: Vec<String>,
    pub route_points: Vec<(i32, i32)>,
    pub remaining_steps_to_atziri: usize,
    pub atziri_x: i32,
    pub atziri_y: i32,
}

const ALL_DIRS: [u8; 4] = [DIR_NE, DIR_NW, DIR_SE, DIR_SW];

fn compute_connected_and_frontier(
    grid: &[[TempleTile; 9]; 9],
) -> ([[bool; 9]; 9], Vec<(usize, usize, u8)>) {
    let mut connected = [[false; 9]; 9];
    let mut q = VecDeque::new();
    connected[0][4] = true;
    q.push_back((0usize, 4usize));

    while let Some((u, v)) = q.pop_front() {
        let cur = grid[u][v];
        for &d in &ALL_DIRS {
            if (cur.doors & d) == 0 {
                continue;
            }
            let (du, dv) = dir_delta(d);
            let nu = u as i32 + du;
            let nv = v as i32 + dv;
            if (0..9).contains(&nu) && (0..9).contains(&nv) {
                let (nu, nv) = (nu as usize, nv as usize);
                let next = grid[nu][nv];
                if !connected[nu][nv]
                    && next.kind == TileKind::Path
                    && (next.doors & opp_dir(d)) != 0
                {
                    connected[nu][nv] = true;
                    q.push_back((nu, nv));
                }
            }
        }
    }

    // Open frontier: empty cells adjacent to a connected, non-converted tile with an open door pointing into them
    let mut frontier = Vec::new();
    for u in 0..9 {
        for v in 0..9 {
            if !connected[u][v] || (grid[u][v].converted && !(u == 0 && v == 4)) {
                continue;
            }
            let cur = grid[u][v];
            for &d in &ALL_DIRS {
                if (cur.doors & d) == 0 {
                    continue;
                }
                let (du, dv) = dir_delta(d);
                let nu = u as i32 + du;
                let nv = v as i32 + dv;
                if (0..9).contains(&nu) && (0..9).contains(&nv) {
                    let (nu, nv) = (nu as usize, nv as usize);
                    if grid[nu][nv].kind == TileKind::Empty {
                        frontier.push((nu, nv, opp_dir(d)));
                    }
                }
            }
        }
    }

    (connected, frontier)
}

fn bfs_to_goal_from_frontier(
    grid: &[[TempleTile; 9]; 9],
    connected: &[[bool; 9]; 9],
    frontier: &[(usize, usize, u8)],
) -> (usize, Vec<(usize, usize)>) {
    let goal = (8usize, 4usize);
    if connected[goal.0][goal.1] && (grid[goal.0][goal.1].doors & DIR_NE) != 0 {
        return (0, vec![goal]);
    }

    let mut dist = [[usize::MAX; 9]; 9];
    let mut parent: [[Option<(usize, usize)>; 9]; 9] = [[None; 9]; 9];
    let mut bq = VecDeque::new();

    for &(fu, fv, _) in frontier {
        if dist[fu][fv] == usize::MAX {
            dist[fu][fv] = 1;
            bq.push_back((fu, fv));
        }
    }

    while let Some((u, v)) = bq.pop_front() {
        if (u, v) == goal {
            break;
        }
        let d = dist[u][v];
        // Order neighbors to prefer NE (+u) and staying near center v=4
        let mut dirs = Vec::with_capacity(4);
        dirs.push(DIR_NE);
        if v < 4 {
            dirs.push(DIR_NW);
            dirs.push(DIR_SE);
        } else {
            dirs.push(DIR_SE);
            dirs.push(DIR_NW);
        }
        dirs.push(DIR_SW);

        for dir in dirs {
            let (du, dv) = dir_delta(dir);
            let nu = u as i32 + du;
            let nv = v as i32 + dv;
            if (0..9).contains(&nu) && (0..9).contains(&nv) {
                let (nu, nv) = (nu as usize, nv as usize);
                let passable = grid[nu][nv].kind == TileKind::Empty || (nu, nv) == goal;
                if passable && dist[nu][nv] == usize::MAX {
                    dist[nu][nv] = d + 1;
                    parent[nu][nv] = Some((u, v));
                    bq.push_back((nu, nv));
                }
            }
        }
    }

    if dist[goal.0][goal.1] == usize::MAX {
        return (usize::MAX, Vec::new());
    }

    let mut path = Vec::new();
    let mut cur = goal;
    path.push(cur);
    while let Some(p) = parent[cur.0][cur.1] {
        path.push(p);
        cur = p;
    }
    path.reverse();
    (dist[goal.0][goal.1], path)
}

struct BestRoute {
    dist: usize,
    max_u: usize,
    seq: Vec<(usize, usize, usize)>,
}

fn is_better_route(cand_dist: usize, cand_seq: &[(usize, usize, usize)], cur: &BestRoute) -> bool {
    let cand_max_u = cand_seq.iter().map(|&(_, u, _)| u).max().unwrap_or(0);
    if cand_dist != cur.dist {
        return cand_dist < cur.dist;
    }
    if cand_max_u != cur.max_u {
        return cand_max_u > cur.max_u;
    }
    if cand_seq.len() != cur.seq.len() {
        return cand_seq.len() < cur.seq.len();
    }
    let cand_dev: i32 = cand_seq.iter().map(|&(_, _, v)| (v as i32 - 4).abs()).sum();
    let cur_dev: i32 = cur.seq.iter().map(|&(_, _, v)| (v as i32 - 4).abs()).sum();
    cand_dev < cur_dev
}

fn search_best_placements(
    grid: &mut [[TempleTile; 9]; 9],
    cards: &[RoomCard],
    used: &mut [bool],
    depth: usize,
    max_depth: usize,
    init_dist: usize,
    cur_seq: &mut Vec<(usize, usize, usize)>,
    best_improving: &mut BestRoute,
    best_turn: &mut BestRoute,
) {
    let (connected, mut frontier) = compute_connected_and_frontier(grid);
    let (d, _) = bfs_to_goal_from_frontier(grid, &connected, &frontier);

    if !cur_seq.is_empty() && d < usize::MAX {
        if d < init_dist && is_better_route(d, cur_seq, best_improving) {
            best_improving.dist = d;
            best_improving.max_u = cur_seq.iter().map(|&(_, u, _)| u).max().unwrap_or(0);
            best_improving.seq = cur_seq.clone();
        } else if d <= init_dist + 1 && is_better_route(d, cur_seq, best_turn) {
            best_turn.dist = d;
            best_turn.max_u = cur_seq.iter().map(|&(_, u, _)| u).max().unwrap_or(0);
            best_turn.seq = cur_seq.clone();
        }
    }

    if depth >= max_depth || d == 0 {
        return;
    }

    // Sort frontier cells by Manhattan distance to (8, 4) and keep the top 3 distinct cells
    frontier.sort_by_key(|&(fu, fv, _)| (8i32 - fu as i32).abs() + (fv as i32 - 4).abs());
    let mut top_entries: Vec<(usize, usize, u8)> = Vec::new();
    let mut distinct_cells: Vec<(usize, usize)> = Vec::with_capacity(3);
    for &(fu, fv, in_dir) in &frontier {
        if !distinct_cells.contains(&(fu, fv)) {
            if distinct_cells.len() >= 3 {
                continue;
            }
            distinct_cells.push((fu, fv));
        }
        top_entries.push((fu, fv, in_dir));
    }

    // ONLY Path cards can extend the main highway to Atziri; Content Rooms are dead-ends
    let mut seen_doors: Vec<u8> = Vec::new();
    for ci in 0..cards.len() {
        if used[ci] || !cards[ci].is_path || cards[ci].doors == 0 {
            continue;
        }
        let card = &cards[ci];
        if seen_doors.contains(&card.doors) {
            continue;
        }
        seen_doors.push(card.doors);

        let mut placed_on: Vec<(usize, usize)> = Vec::new();
        for &(fu, fv, in_dir) in &top_entries {
            if placed_on.contains(&(fu, fv)) {
                continue;
            }
            if (card.doors & in_dir) == 0 || (card.doors & !in_dir) == 0 {
                continue;
            }
            placed_on.push((fu, fv));

            let prev_tile = grid[fu][fv];
            grid[fu][fv].kind = TileKind::Path;
            grid[fu][fv].doors = card.doors;
            used[ci] = true;
            cur_seq.push((ci, fu, fv));

            search_best_placements(
                grid,
                cards,
                used,
                depth + 1,
                max_depth,
                init_dist,
                cur_seq,
                best_improving,
                best_turn,
            );

            cur_seq.pop();
            used[ci] = false;
            grid[fu][fv] = prev_tile;
        }
    }
}

pub fn build_synergy_tips(cards: &[RoomCard]) -> Vec<String> {
    let mut tips = Vec::new();
    for c in cards {
        if c.is_path {
            continue;
        }
        let kind = classify_room_card(&c.name, false);
        let tip = match kind {
            RoomKind::RoyalAccess => format!(
                "{} (#{}): PRIORIDAD #1 — abre la puerta de Atziri. Colócala junto a Atziri, entra y complétala",
                c.name,
                c.slot + 1
            ),
            RoomKind::Extraction => format!(
                "{} (#{}): sala restringida — destruye un objeto para recuperar sus runas/aumentos",
                c.name,
                c.slot + 1
            ),
            RoomKind::KisharaVault => format!(
                "{} (#{}): cofre de divisas (se cierra al abrirlo)",
                c.name,
                c.slot + 1
            ),
            RoomKind::TabletVault => format!(
                "{} (#{}): cofre de Tablets (se cierra al abrirlo)",
                c.name,
                c.slot + 1
            ),
            RoomKind::LegionBarracks => format!(
                "{} (#{}): conecta a Armoury, Spymaster o Synthflesh (NO a Commander)",
                c.name,
                c.slot + 1
            ),
            RoomKind::TranscendentBarracks => format!(
                "{} (#{}): conecta a Synthflesh o Commander (sube con energía Generator)",
                c.name,
                c.slot + 1
            ),
            RoomKind::Guardhouse => format!(
                "{} (#{}): NO pegar a otra Guardhouse; ponla junto a Commander (T3=3), Armoury, Synthflesh (T1) o Spymaster",
                c.name,
                c.slot + 1
            ),
            RoomKind::Commander => format!(
                "{} (#{}): SOLO Path/Guardhouse/Transcendent (NO con Spymaster en cadena); T3 con 3 Guardhouse",
                c.name,
                c.slot + 1
            ),
            RoomKind::Armoury => format!(
                "{} (#{}): junto a Bronzeworks/Alchemy/Legion o Guardhouse (máx. 1 Armoury por socio y NO con Synthflesh)",
                c.name,
                c.slot + 1
            ),
            RoomKind::Bronzeworks => format!(
                "{} (#{}): junto a Armoury/Golem Works + energía de Generator (3-5 casillas)",
                c.name,
                c.slot + 1
            ),
            RoomKind::Generator => format!(
                "{} (#{}): exige salida directa de Path original (no convertida); conecta a Thaumaturge/Sacrificial",
                c.name,
                c.slot + 1
            ),
            RoomKind::Spymaster => format!(
                "{} (#{}): junto a Path/Guardhouse (prohibido si hay Commander en cadena) -> Legion Barracks",
                c.name,
                c.slot + 1
            ),
            RoomKind::Synthflesh => format!(
                "{} (#{}): SOLO convierte Guardhouse Tier I (antes de Commander/Armoury); NO con Armoury",
                c.name,
                c.slot + 1
            ),
            RoomKind::FleshSurgeon => format!(
                "{} (#{}): SOLO Path o Synthflesh Lab (T2/T3 sube con Synthflesh)",
                c.name,
                c.slot + 1
            ),
            RoomKind::GolemWorks => format!(
                "{} (#{}): conecta a Path/Bronzeworks; T2=1 Generator, T3=2 Generators",
                c.name,
                c.slot + 1
            ),
            RoomKind::Alchemy => format!(
                "{} (#{}): junto a Thaumaturge (T2/T3) o Armoury (máx. 1 Alchemy por Armoury)",
                c.name,
                c.slot + 1
            ),
            RoomKind::Thaumaturge => format!(
                "{} (#{}): junto a Sacrificial, Alchemy, Generator o Corruption (máx. 1 por Corruption)",
                c.name,
                c.slot + 1
            ),
            RoomKind::Corruption => format!(
                "{} (#{}): junto a Sacrificial/Thaumaturge (T3 = doble corrupt con Architect's Orb)",
                c.name,
                c.slot + 1
            ),
            RoomKind::Sacrificial => format!(
                "{} (#{}): ÚNICA (máx. 1 por templo). Conecta a Path/Generator/Corruption/Thaumaturge",
                c.name,
                c.slot + 1
            ),
            RoomKind::SealedVault => format!(
                "{} (#{}): SOLO junto a un Path (+25% Rarity; se cierra al abrir el cofre)",
                c.name,
                c.slot + 1
            ),
            _ => format!("{} (#{}): colócala a 1 casilla de un Path sin bloquear Atziri", c.name, c.slot + 1),
        };
        tips.push(tip);
    }
    tips
}

/// Cross-checks live PoE 2 green highlights against connected Path tiles when a single
/// Path card is selected, flagging any Path that used to be a room (`converted = true`).
/// Mirrors `pathConflicts` in HonorCodes/a-temple-solver (MPL-2.0).
pub fn mark_path_conflicts(grid: &mut [[TempleTile; 9]; 9], path_card_doors: u8) -> usize {
    if path_card_doors == 0 {
        return 0;
    }
    let (connected, _) = compute_connected_and_frontier(grid);
    let mut highlighted = 0usize;
    let mut blocked_sources: Vec<(usize, usize)> = Vec::new();

    for u in 0..9usize {
        for v in 0..9usize {
            if grid[u][v].kind != TileKind::Empty {
                continue;
            }
            let mut sources: Vec<(usize, usize)> = Vec::new();
            for &d in &ALL_DIRS {
                if (path_card_doors & d) == 0 {
                    continue;
                }
                let (du, dv) = dir_delta(d);
                let nu = u as i32 + du;
                let nv = v as i32 + dv;
                if (0..9).contains(&nu) && (0..9).contains(&nv) {
                    let (nu, nv) = (nu as usize, nv as usize);
                    if connected[nu][nv] && grid[nu][nv].kind == TileKind::Path {
                        sources.push((nu, nv));
                    }
                }
            }
            if grid[u][v].valid_green > 0 {
                if sources.is_empty() {
                    // Highlights don't match this card (e.g. a different card is selected)
                    return 0;
                }
                highlighted += 1;
            } else if sources.len() == 1 && sources[0] != (0, 4) {
                blocked_sources.push(sources[0]);
            }
        }
    }

    if highlighted < 3 {
        return 0;
    }
    let mut marked = 0usize;
    for (su, sv) in blocked_sources {
        if !grid[su][sv].converted {
            grid[su][sv].converted = true;
            marked += 1;
        }
    }
    marked
}

pub fn solve_fastest_to_atziri(
    grid: &[[TempleTile; 9]; 9],
    cards: &[RoomCard],
    atziri_xy: (i32, i32),
) -> TemplePlan {
    let mut work_grid = *grid;
    let (init_conn, init_front) = compute_connected_and_frontier(&work_grid);
    let (init_dist, init_path) = bfs_to_goal_from_frontier(&work_grid, &init_conn, &init_front);

    let mut used = vec![false; cards.len()];
    let mut cur_seq = Vec::new();
    let mut best_improving = BestRoute {
        dist: init_dist,
        max_u: 0,
        seq: Vec::new(),
    };
    let mut best_turn = BestRoute {
        dist: usize::MAX,
        max_u: 0,
        seq: Vec::new(),
    };

    search_best_placements(
        &mut work_grid,
        cards,
        &mut used,
        0,
        4,
        init_dist,
        &mut cur_seq,
        &mut best_improving,
        &mut best_turn,
    );

    let best_seq = if !best_improving.seq.is_empty() {
        best_improving.seq
    } else {
        best_turn.seq
    };

    // Apply best_seq (Path-only highway) to build final route_points and highway steps
    let mut final_grid = *grid;
    let mut steps = Vec::new();
    for (idx, &(ci, u, v)) in best_seq.iter().enumerate() {
        let c = &cards[ci];
        let tile = grid[u][v];
        final_grid[u][v].kind = TileKind::Path;
        final_grid[u][v].doors = c.doors;
        steps.push(PlacementStep {
            step_num: idx + 1,
            card_slot: c.slot,
            card_name: format!("{} ({})", c.name, doors_label(c.doors)),
            card_doors: c.doors,
            is_side_room: false,
            card_x: c.screen_x,
            card_y: c.screen_y,
            target_u: u,
            target_v: v,
            target_x: tile.screen_x,
            target_y: tile.screen_y,
        });
    }

    let (post_conn, post_front) = compute_connected_and_frontier(&final_grid);
    let (post_dist, post_path) = bfs_to_goal_from_frontier(&final_grid, &post_conn, &post_front);

    let chosen_path = if !post_path.is_empty() { post_path } else { init_path };

    // Place Content Room cards on non-blocking side tiles (never on the golden Atziri route)
    // If PoE 2 green highlights are visible for the selected (single) card, use them as ground truth!
    let mut route_set: HashSet<(usize, usize)> = chosen_path.iter().copied().collect();
    route_set.insert((8, 4));
    let mut claimed: HashSet<(usize, usize)> = HashSet::new();
    for s in &steps {
        claimed.insert((s.target_u, s.target_v));
    }

    let has_green_highlights = (0..9usize)
        .any(|u| (0..9usize).any(|v| grid[u][v].kind == TileKind::Empty && grid[u][v].valid_green > 0));
    let use_live_green = has_green_highlights && cards.iter().filter(|c| !c.is_path).count() == 1;

    let mut placed_kinds: [[Option<RoomKind>; 9]; 9] = [[None; 9]; 9];
    for u in 0..9 {
        for v in 0..9 {
            placed_kinds[u][v] = match final_grid[u][v].kind {
                TileKind::Path => Some(RoomKind::Path),
                TileKind::Guardhouse => Some(RoomKind::Guardhouse),
                TileKind::Commander => Some(RoomKind::Commander),
                TileKind::ContentRoom => Some(RoomKind::Other),
                _ => None,
            };
        }
    }

    // Place RoyalAccess first so it always grabs the best slot closest to Atziri!
    let mut card_order: Vec<&RoomCard> = cards.iter().filter(|c| !c.is_path).collect();
    card_order.sort_by_key(|c| {
        if classify_room_card(&c.name, false) == RoomKind::RoyalAccess {
            0usize
        } else if is_restricted_room(classify_room_card(&c.name, false)) {
            1usize
        } else {
            2usize
        }
    });

    for c in card_order {
        let cand_kind = classify_room_card(&c.name, false);
        let is_guardhouse = cand_kind == RoomKind::Guardhouse;
        let is_royal = cand_kind == RoomKind::RoyalAccess;
        let is_restricted = is_restricted_room(cand_kind);

        let mut best_cell: Option<(i32, usize, usize)> = None;
        for u in 0..9usize {
            for v in 0..9usize {
                if final_grid[u][v].kind != TileKind::Empty || claimed.contains(&(u, v)) {
                    continue;
                }
                let green = grid[u][v].valid_green;
                let on_route = route_set.contains(&(u, v));

                if use_live_green {
                    if green == 0 {
                        continue;
                    }
                    // Prefer bright green (synergy/upgrade) and tiles off the golden route
                    let mut score = if green >= 2 { 100 } else { 20 };
                    if !on_route {
                        score += 15;
                    }
                    let mut adj_guardhouse = false;
                    let mut adj_commander = false;
                    for &d in &ALL_DIRS {
                        let (du, dv) = dir_delta(d);
                        let nu = u as i32 + du;
                        let nv = v as i32 + dv;
                        if (0..9).contains(&nu) && (0..9).contains(&nv) {
                            match final_grid[nu as usize][nv as usize].kind {
                                TileKind::Guardhouse => adj_guardhouse = true,
                                TileKind::Commander => adj_commander = true,
                                _ => {}
                            }
                        }
                    }
                    if is_guardhouse && adj_commander {
                        score += 30;
                    }
                    if is_guardhouse && adj_guardhouse {
                        score -= 20;
                    }
                    if is_royal {
                        score -= ((8i32 - u as i32).abs() + (v as i32 - 4).abs()) * 5;
                    } else {
                        score -= (v as i32 - 4).abs();
                    }
                    if best_cell.map_or(true, |(bs, _, _)| score > bs) {
                        best_cell = Some((score, u, v));
                    }
                    continue;
                }

                // Royal Access Chamber opens Atziri: allow placing it on (8,4)/(7,4) right next to Atziri!
                if is_royal {
                    let mut adj_any_built = false;
                    let mut adj_conn_path = false;
                    for &d in &ALL_DIRS {
                        let (du, dv) = dir_delta(d);
                        let nu = u as i32 + du;
                        let nv = v as i32 + dv;
                        if (0..9).contains(&nu) && (0..9).contains(&nv) {
                            let (nu, nv) = (nu as usize, nv as usize);
                            if final_grid[nu][nv].kind != TileKind::Empty {
                                adj_any_built = true;
                                if post_conn[nu][nv] && final_grid[nu][nv].kind == TileKind::Path {
                                    adj_conn_path = true;
                                }
                            }
                        }
                    }
                    let dist_atziri = (8i32 - u as i32).abs() + (v as i32 - 4).abs();
                    if dist_atziri <= 2 || adj_any_built {
                        let mut score = 200 - dist_atziri * 20;
                        if adj_conn_path {
                            score += 40;
                        } else if adj_any_built {
                            score += 20;
                        }
                        if green > 0 {
                            score += 80;
                        }
                        if best_cell.map_or(true, |(bs, _, _)| score > bs) {
                            best_cell = Some((score, u, v));
                        }
                    }
                    continue;
                }

                if on_route && !is_restricted {
                    continue;
                }
                if is_restricted {
                    // Architect Reward Console places Restricted Rooms on preset off-path slots;
                    // prefer slots adjacent to existing rooms/paths and closer to the forward board.
                    let mut score = if green > 0 { 120 } else { 0 };
                    let mut adj_path = false;
                    let mut adj_any = false;
                    for &d in &ALL_DIRS {
                        let (du, dv) = dir_delta(d);
                        let nu = u as i32 + du;
                        let nv = v as i32 + dv;
                        if (0..9).contains(&nu) && (0..9).contains(&nv) {
                            let (nu, nv) = (nu as usize, nv as usize);
                            match final_grid[nu][nv].kind {
                                TileKind::Path => {
                                    adj_path = true;
                                    adj_any = true;
                                    if post_conn[nu][nv] && (final_grid[nu][nv].doors & opp_dir(d)) != 0 {
                                        score += 35;
                                    } else {
                                        score += 20;
                                    }
                                }
                                TileKind::Empty => {}
                                _ => {
                                    adj_any = true;
                                    score += 10;
                                }
                            }
                        }
                    }
                    if !adj_any || on_route {
                        continue;
                    }
                    if adj_path {
                        score += 15;
                    }
                    score += (u as i32) * 2 - (v as i32 - 4).abs() * 2;
                    if best_cell.map_or(true, |(bs, _, _)| score > bs) {
                        best_cell = Some((score, u, v));
                    }
                    continue;
                }

                // Enforce complete PoE 2 T-R-T & Unique & same-type rules
                if violates_trt_or_unique(&final_grid, u, v, cand_kind, &placed_kinds) {
                    continue;
                }

                let mut score = 0i32;
                let mut has_anchor = false;
                for &d in &ALL_DIRS {
                    let (du, dv) = dir_delta(d);
                    let nu = u as i32 + du;
                    let nv = v as i32 + dv;
                    if (0..9).contains(&nu) && (0..9).contains(&nv) {
                        let (nu, nv) = (nu as usize, nv as usize);
                        let nb = final_grid[nu][nv];
                        match placed_kinds[nu][nv] {
                            Some(RoomKind::Path)
                                if post_conn[nu][nv]
                                    && (nb.doors & opp_dir(d)) != 0
                                    && (cand_kind != RoomKind::Generator || !nb.converted) =>
                            {
                                score += 10;
                                has_anchor = true;
                            }
                            Some(nr)
                                if nr != RoomKind::Path
                                    && nr != RoomKind::Other
                                    && is_neighbor_allowed(cand_kind, nr)
                                    && !gains_nothing(&final_grid, &placed_kinds, nu, nv, cand_kind) =>
                            {
                                score += 35;
                                has_anchor = true;
                            }
                            _ => {}
                        }
                    }
                }

                if !has_anchor {
                    continue;
                }
                // Slight preference for staying closer to center/forward
                score -= (v as i32 - 4).abs();
                if best_cell.map_or(true, |(bs, _, _)| score > bs) {
                    best_cell = Some((score, u, v));
                }
            }
        }
        if let Some((_, u, v)) = best_cell {
            claimed.insert((u, v));
            placed_kinds[u][v] = Some(cand_kind);
            let tile = grid[u][v];
            steps.push(PlacementStep {
                step_num: steps.len() + 1,
                card_slot: c.slot,
                card_name: c.name.clone(),
                card_doors: DIR_ALL,
                is_side_room: true,
                card_x: c.screen_x,
                card_y: c.screen_y,
                target_u: u,
                target_v: v,
                target_x: tile.screen_x,
                target_y: tile.screen_y,
            });
        }
    }
    let mut route_points: Vec<(i32, i32)> = chosen_path
        .iter()
        .filter_map(|&(u, v)| {
            let t = grid[u][v];
            if t.screen_x > 0 && t.screen_y > 0 {
                Some((t.screen_x, t.screen_y))
            } else {
                None
            }
        })
        .collect();
    if route_points.is_empty() && grid[0][4].screen_x > 0 && grid[0][4].screen_y > 0 {
        route_points.push((grid[0][4].screen_x, grid[0][4].screen_y));
    }
    if atziri_xy.0 > 0 && atziri_xy.1 > 0 {
        route_points.push(atziri_xy);
    }

    let remaining_steps_to_atziri = if post_dist < usize::MAX {
        post_dist
    } else if init_dist < usize::MAX {
        init_dist
    } else {
        8
    };

    TemplePlan {
        steps,
        synergy_tips: build_synergy_tips(cards),
        route_points,
        remaining_steps_to_atziri,
        atziri_x: atziri_xy.0,
        atziri_y: atziri_xy.1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn empty_grid() -> [[TempleTile; 9]; 9] {
        let mut g = [[TempleTile::default(); 9]; 9];
        for u in 0..9 {
            for v in 0..9 {
                g[u][v].screen_x = 1000 + (u as i32) * 55 - (v as i32) * 55;
                g[u][v].screen_y = 700 - (u as i32) * 47 - (v as i32) * 47;
            }
        }
        g
    }

    #[test]
    fn test_l_turn_card_is_not_placed_to_go_straight_ne() {
        let mut grid = empty_grid();
        // Straight highway connected up to (2,4) with NE exit open
        grid[0][4] = TempleTile { kind: TileKind::Path, doors: DIR_NE | DIR_NW, ..grid[0][4] };
        grid[1][4] = TempleTile { kind: TileKind::Path, doors: DIR_NE | DIR_SW, ..grid[1][4] };
        grid[2][4] = TempleTile { kind: TileKind::Path, doors: DIR_NE | DIR_SW, ..grid[2][4] };
        grid[7][3].kind = TileKind::Architect;

        let cards = vec![
            RoomCard {
                slot: 0,
                name: "Path".into(),
                is_path: true,
                doors: DIR_SW | DIR_SE, // L-turn: cannot go NE!
                screen_x: 295,
                screen_y: 256,
            },
            RoomCard {
                slot: 1,
                name: "Bronzeworks".into(),
                is_path: false,
                doors: DIR_ALL,
                screen_x: 295,
                screen_y: 370,
            },
            RoomCard {
                slot: 3,
                name: "Path".into(),
                is_path: true,
                doors: DIR_NE | DIR_SW, // Straight NE+SW!
                screen_x: 295,
                screen_y: 599,
            },
            RoomCard {
                slot: 5,
                name: "Guardhouse".into(),
                is_path: false,
                doors: DIR_ALL,
                screen_x: 295,
                screen_y: 828,
            },
        ];

        let plan = solve_fastest_to_atziri(&grid, &cards, (1627, 309));
        // Only Path NE+SW (slot 3) is placed on the main highway (3,4) with is_side_room == false.
        // L-turn SW+SE (slot 0) is NOT placed on (4,4), and Content Rooms are side rooms (is_side_room == true) off the highway!
        let path_steps: Vec<_> = plan.steps.iter().filter(|s| !s.is_side_room).collect();
        assert_eq!(path_steps.len(), 1);
        assert_eq!(path_steps[0].card_slot, 3);
        assert_eq!((path_steps[0].target_u, path_steps[0].target_v), (3, 4));
        assert!(plan.steps.iter().filter(|s| s.is_side_room).all(|s| s.target_v != 4 || s.target_u < 4));
        assert_eq!(plan.remaining_steps_to_atziri, 5); // (4,4)..(8,4)
        assert_eq!(plan.synergy_tips.len(), 2);
    }

    #[test]
    fn test_l_turn_only_bends_route_right_and_never_goes_straight() {
        let mut grid = empty_grid();
        grid[0][4] = TempleTile { kind: TileKind::Path, doors: DIR_NE, ..grid[0][4] };
        grid[1][4] = TempleTile { kind: TileKind::Path, doors: DIR_NE | DIR_SW, ..grid[1][4] };
        grid[2][4] = TempleTile { kind: TileKind::Path, doors: DIR_NE | DIR_SW, ..grid[2][4] };
        grid[3][4] = TempleTile { kind: TileKind::Path, doors: DIR_NE | DIR_SW, ..grid[3][4] };
        let cards = vec![
            RoomCard {
                slot: 0,
                name: "Path".into(),
                is_path: true,
                doors: DIR_SW | DIR_SE, // enters from SW (3,4)->(4,4), exits ONLY SE into (4,3)!
                screen_x: 295,
                screen_y: 256,
            },
            RoomCard {
                slot: 1,
                name: "Guardhouse".into(),
                is_path: false,
                doors: DIR_ALL,
                screen_x: 295,
                screen_y: 370,
            },
        ];

        let plan = solve_fastest_to_atziri(&grid, &cards, (1627, 309));
        let path_steps: Vec<_> = plan.steps.iter().filter(|s| !s.is_side_room).collect();
        assert_eq!(path_steps.len(), 1);
        assert_eq!(path_steps[0].card_slot, 0);
        assert_eq!((path_steps[0].target_u, path_steps[0].target_v), (4, 4));
        // Route must bend through (4,3), NEVER straight through (5,4)!
        let p43 = (grid[4][3].screen_x, grid[4][3].screen_y);
        let p54 = (grid[5][4].screen_x, grid[5][4].screen_y);
        assert!(plan.route_points.contains(&p43));
        assert!(!plan.route_points.contains(&p54));
    }

    #[test]
    fn test_content_rooms_never_block_highway_to_atziri() {
        let mut grid = empty_grid();
        grid[0][4] = TempleTile { kind: TileKind::Path, doors: DIR_NE, ..grid[0][4] };
        let cards = vec![
            RoomCard { slot: 0, name: "Bronzeworks".into(), is_path: false, doors: DIR_ALL, screen_x: 295, screen_y: 256 },
            RoomCard { slot: 1, name: "Commander's Chamber".into(), is_path: false, doors: DIR_ALL, screen_x: 295, screen_y: 370 },
            RoomCard { slot: 2, name: "Guardhouse".into(), is_path: false, doors: DIR_ALL, screen_x: 295, screen_y: 484 },
        ];

        let plan = solve_fastest_to_atziri(&grid, &cards, (1627, 309));
        // No Path cards => 0 highway steps; no Content Room may be placed on the golden route (1,4)..(8,4)
        assert!(plan.steps.iter().all(|s| s.is_side_room));
        assert!(plan.steps.iter().all(|s| s.target_v != 4));
    }

    #[test]
    fn test_guardhouse_never_placed_next_to_another_guardhouse() {
        let mut grid = empty_grid();
        grid[0][4] = TempleTile { kind: TileKind::Path, doors: DIR_NE, ..grid[0][4] };
        grid[2][7] = TempleTile { kind: TileKind::Guardhouse, ..grid[2][7] };
        grid[3][6] = TempleTile { kind: TileKind::Guardhouse, ..grid[3][6] };
        grid[3][7] = TempleTile { kind: TileKind::Commander, ..grid[3][7] };

        let cards = vec![RoomCard {
            slot: 0,
            name: "Guardhouse".into(),
            is_path: false,
            doors: DIR_ALL,
            screen_x: 218,
            screen_y: 404,
        }];

        let plan = solve_fastest_to_atziri(&grid, &cards, (1627, 309));
        assert_eq!(plan.steps.len(), 1);
        let pos = (plan.steps[0].target_u, plan.steps[0].target_v);
        // Must pick (3,8) or (4,7) next to Commander (3,7), NEVER (2,8) or (4,6) next to Guardhouse!
        assert!(
            pos == (3, 8) || pos == (4, 7),
            "expected Guardhouse next to Commander at (3,8) or (4,7), got {pos:?}"
        );
    }

    #[test]
    fn test_green_synergy_highlights_override_side_room_choice() {
        let mut grid = empty_grid();
        grid[0][4] = TempleTile { kind: TileKind::Path, doors: DIR_NE | DIR_SE, ..grid[0][4] };
        grid[0][3].valid_green = 1; // dim green
        grid[3][8].valid_green = 2; // bright green synergy!

        let cards = vec![RoomCard {
            slot: 0,
            name: "Guardhouse".into(),
            is_path: false,
            doors: DIR_ALL,
            screen_x: 218,
            screen_y: 404,
        }];

        let plan = solve_fastest_to_atziri(&grid, &cards, (1627, 309));
        assert_eq!(plan.steps.len(), 1);
        assert_eq!((plan.steps[0].target_u, plan.steps[0].target_v), (3, 8));
    }

    #[test]
    fn test_trt_and_unique_room_rules() {
        let mut grid = empty_grid();
        grid[2][5] = TempleTile { kind: TileKind::Guardhouse, ..grid[2][5] };
        let mut placed = [[None; 9]; 9];
        placed[2][5] = Some(RoomKind::Guardhouse);
        placed[2][6] = Some(RoomKind::Spymaster);

        // Spymaster + Commander on the same Guardhouse is forbidden
        assert!(violates_trt_or_unique(&grid, 3, 5, RoomKind::Commander, &placed));
        // Second Spymaster on the same Guardhouse is forbidden
        assert!(violates_trt_or_unique(&grid, 3, 5, RoomKind::Spymaster, &placed));
        // Armoury + Synthflesh on the same Guardhouse is forbidden
        placed[2][4] = Some(RoomKind::Armoury);
        assert!(violates_trt_or_unique(&grid, 3, 5, RoomKind::Synthflesh, &placed));
        // Second Sacrificial Chamber anywhere is forbidden
        placed[5][5] = Some(RoomKind::Sacrificial);
        assert!(violates_trt_or_unique(&grid, 0, 0, RoomKind::Sacrificial, &placed));
        // Sealed Vault only connects to Path
        assert!(!is_neighbor_allowed(RoomKind::SealedVault, RoomKind::Guardhouse));
        assert!(is_neighbor_allowed(RoomKind::SealedVault, RoomKind::Path));
    }

    #[test]
    fn test_a_temple_solver_verified_rules() {
        // Thaumaturge <-> Generator & converted barracks links
        assert!(is_neighbor_allowed(RoomKind::Thaumaturge, RoomKind::Generator));
        assert!(is_neighbor_allowed(RoomKind::LegionBarracks, RoomKind::Armoury));
        assert!(is_neighbor_allowed(RoomKind::LegionBarracks, RoomKind::Synthflesh));
        assert!(is_neighbor_allowed(RoomKind::TranscendentBarracks, RoomKind::Commander));
        assert!(!is_neighbor_allowed(RoomKind::LegionBarracks, RoomKind::Commander));
        assert!(is_neighbor_allowed(RoomKind::RoyalAccess, RoomKind::Guardhouse));

        // Synthflesh ONLY converts a Tier I Guardhouse
        let mut grid = empty_grid();
        let mut placed = [[None; 9]; 9];
        grid[3][3] = TempleTile { kind: TileKind::Guardhouse, tier: 2, ..grid[3][3] };
        placed[3][3] = Some(RoomKind::Guardhouse);
        assert!(violates_trt_or_unique(&grid, 3, 4, RoomKind::Synthflesh, &placed));
        grid[3][3].tier = 1;
        assert!(!violates_trt_or_unique(&grid, 3, 4, RoomKind::Synthflesh, &placed));

        // Spymaster blocked when Commander is connected in a chain (even non-adjacent)
        let grid2 = empty_grid();
        let mut placed2 = [[None; 9]; 9];
        placed2[1][4] = Some(RoomKind::Commander);
        placed2[2][4] = Some(RoomKind::Guardhouse);
        placed2[2][5] = Some(RoomKind::Armoury);
        placed2[3][5] = Some(RoomKind::Bronzeworks);
        assert!(violates_trt_or_unique(&grid2, 3, 4, RoomKind::Spymaster, &placed2));

        // Bidirectional pairedRoom: second Armoury next to Alchemy, second Corruption next to Thaumaturge
        let grid3 = empty_grid();
        let mut placed3 = [[None; 9]; 9];
        placed3[4][4] = Some(RoomKind::Alchemy);
        placed3[4][5] = Some(RoomKind::Armoury);
        assert!(violates_trt_or_unique(&grid3, 4, 3, RoomKind::Armoury, &placed3));
        placed3[6][4] = Some(RoomKind::Thaumaturge);
        placed3[6][5] = Some(RoomKind::Corruption);
        assert!(violates_trt_or_unique(&grid3, 6, 3, RoomKind::Corruption, &placed3));

        // Generator needs an ORIGINAL (non-converted) Path with a door pointing into it
        let mut grid4 = empty_grid();
        let mut placed4 = [[None; 9]; 9];
        grid4[2][2] = TempleTile { kind: TileKind::Path, doors: DIR_NE | DIR_SW, converted: false, ..grid4[2][2] };
        placed4[2][2] = Some(RoomKind::Path);
        assert!(!violates_trt_or_unique(&grid4, 3, 2, RoomKind::Generator, &placed4)); // NE points at (3,2)
        assert!(violates_trt_or_unique(&grid4, 2, 3, RoomKind::Generator, &placed4)); // NW closed
        grid4[2][2].converted = true;
        assert!(violates_trt_or_unique(&grid4, 3, 2, RoomKind::Generator, &placed4)); // converted Path rejected

        // gains_nothing away from a Path
        let grid5 = empty_grid();
        let mut placed5 = [[None; 9]; 9];
        placed5[4][4] = Some(RoomKind::Bronzeworks);
        placed5[4][5] = Some(RoomKind::GolemWorks);
        assert!(gains_nothing(&grid5, &placed5, 4, 4, RoomKind::GolemWorks));
        assert!(!gains_nothing(&grid5, &placed5, 4, 4, RoomKind::Armoury)); // Armoury <-> Bronzeworks upgrades Armoury
    }

    #[test]
    fn test_architect_restricted_rooms_place_royal_access_near_atziri() {
        let mut grid = empty_grid();
        grid[0][4] = TempleTile { kind: TileKind::Path, doors: DIR_NE, ..grid[0][4] };
        grid[1][4] = TempleTile { kind: TileKind::Path, doors: DIR_NE | DIR_SW, ..grid[1][4] };
        grid[2][4] = TempleTile { kind: TileKind::Path, doors: DIR_NE | DIR_SW, ..grid[2][4] };
        grid[6][3] = TempleTile { kind: TileKind::Guardhouse, ..grid[6][3] };

        let cards = vec![
            RoomCard { slot: 0, name: "Royal Access Chamber".into(), is_path: false, doors: DIR_ALL, screen_x: 180, screen_y: 200 },
            RoomCard { slot: 1, name: "Extraction Chamber".into(), is_path: false, doors: DIR_ALL, screen_x: 180, screen_y: 270 },
            RoomCard { slot: 2, name: "Kishara's Vault".into(), is_path: false, doors: DIR_ALL, screen_x: 180, screen_y: 340 },
            RoomCard { slot: 3, name: "Tablet Research Vault".into(), is_path: false, doors: DIR_ALL, screen_x: 180, screen_y: 410 },
        ];

        let plan = solve_fastest_to_atziri(&grid, &cards, (1627, 309));
        assert_eq!(plan.steps.len(), 4, "all 4 restricted rooms should receive a placement");
        assert_eq!(plan.steps[0].card_slot, 0, "Royal Access must be step 1");
        assert_eq!((plan.steps[0].target_u, plan.steps[0].target_v), (8, 4), "Royal Access must target tile (8,4) adjacent to Atziri");
    }

    #[test]
    fn test_mark_path_conflicts_flags_converted_path() {
        let mut g = empty_grid();
        // Connected backbone along v=4: (0,4) -> (1,4) -> (2,4) -> (3,4)
        // Selected Path card enters from SW (DIR_SW).
        // Empty cells directly NE of valid Paths:
        //  (1,5) from (0,5) [green]
        //  (1,3) from (0,3) [green]
        //  (1,6) from (0,6) [green]
        //  (3,4) from (2,4) [NOT green -> (2,4) must be flagged converted!]
        g[0][4] = TempleTile { kind: TileKind::Path, doors: DIR_NE | DIR_NW | DIR_SE, ..g[0][4] };
        g[0][3] = TempleTile { kind: TileKind::Path, doors: DIR_NE | DIR_NW, ..g[0][3] };
        g[0][5] = TempleTile { kind: TileKind::Path, doors: DIR_NE | DIR_NW | DIR_SE, ..g[0][5] };
        g[0][6] = TempleTile { kind: TileKind::Path, doors: DIR_NE | DIR_SE, ..g[0][6] };
        g[1][4] = TempleTile { kind: TileKind::Path, doors: DIR_NE | DIR_SW, ..g[1][4] };
        g[2][4] = TempleTile { kind: TileKind::Path, doors: DIR_NE | DIR_SW, ..g[2][4] };

        g[1][3].valid_green = 1;
        g[1][5].valid_green = 1;
        g[1][6].valid_green = 1;
        g[3][4].valid_green = 0;

        // Guard: mismatched highlight at unconnected (7,7) must abort cleanly
        g[7][7].valid_green = 1;
        assert_eq!(mark_path_conflicts(&mut g, DIR_SW), 0);
        assert!(!g[2][4].converted);
        g[7][7].valid_green = 0;

        // Matching highlights: (2,4) flagged converted!
        let marked = mark_path_conflicts(&mut g, DIR_SW);
        assert_eq!(marked, 1);
        assert!(g[2][4].converted);
        assert!(!g[1][4].converted);
    }
}
