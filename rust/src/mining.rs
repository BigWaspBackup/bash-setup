//! AIO Mining setup. The page writes the same settings the script reads.

use std::collections::HashMap;
use std::io::Read;
use std::sync::{Mutex, OnceLock};

use egui::{Color32, ComboBox, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, Ui, Vec2};
use image::RgbaImage;

const HOP_MS: i32 = 10_000;
pub const ANTIBAN_SUFFIX: &str = " AIO Mining Antiban Manager";

#[derive(Clone, serde::Deserialize)]
struct Ore {
    name: String,
    respawn_ms: i32,
    level: i32,
}

#[derive(Clone, serde::Deserialize)]
struct Site {
    name: String,
    plane: i32,
    bank: Option<[i32; 2]>,
    deposit: bool,
    chore: Option<[i32; 2]>,
    returns: Vec<String>,
    rocks: HashMap<String, Vec<[i32; 2]>>,
}

#[derive(serde::Deserialize)]
struct Catalog {
    ores: Vec<Ore>,
    sites: Vec<Site>,
}

fn catalog() -> &'static Catalog {
    static CATALOG: OnceLock<Catalog> = OnceLock::new();
    CATALOG.get_or_init(|| serde_json::from_str(include_str!("mining_catalog.json")).expect("mining catalog"))
}

impl Site {
    fn rocks_for(&self, ore: &str) -> &[ [i32; 2] ] {
        self.rocks.get(ore).map(Vec::as_slice).unwrap_or(&[])
    }

    fn has_bank(&self) -> bool {
        self.bank.is_some()
    }

    fn chore_tile(&self) -> Option<[i32; 2]> {
        if self.chore.is_some() {
            return self.chore;
        }
        if self.deposit {
            None
        } else {
            self.bank
        }
    }

    fn supports_side_runs(&self) -> bool {
        self.name != "Mining Guild" && self.chore_tile().is_some() && !self.returns.is_empty()
    }
}

fn ore_named(name: &str) -> Option<&'static Ore> {
    catalog().ores.iter().find(|ore| ore.name.eq_ignore_ascii_case(name))
}

fn site_named(name: &str) -> Option<&'static Site> {
    catalog().sites.iter().find(|site| site.name == name)
}

fn sites_for(ore: &str) -> Vec<&'static Site> {
    catalog().sites.iter().filter(|site| !site.rocks_for(ore).is_empty()).collect()
}

fn text(values: &HashMap<String, String>, key: &str) -> String {
    values.get(key).cloned().unwrap_or_default()
}

fn flag(values: &HashMap<String, String>, key: &str) -> bool {
    matches!(values.get(key).map(String::as_str), Some("true" | "1"))
}

fn set_flag(values: &mut HashMap<String, String>, key: &str, on: bool) {
    values.insert(key.to_string(), if on { "true" } else { "false" }.to_string());
}

fn put(values: &mut HashMap<String, String>, key: &str, value: &str) {
    values.insert(key.to_string(), value.to_string());
}

pub fn absorb_section(section: &str, values: &mut HashMap<String, String>) {
    for line in section.lines() {
        let Some((name, value)) = line.split_once('=') else {
            continue;
        };
        let key = name.trim();
        if !key.is_empty() {
            values.insert(key.to_string(), value.trim().to_string());
        }
    }
}

pub fn extra_pairs(values: &HashMap<String, String>) -> Vec<(String, String)> {
    let mut pairs: Vec<(String, String)> = values
        .iter()
        .filter(|(key, _)| {
            key.starts_with("Rocks.") || key.starts_with("StationOn.") || key.starts_with("StationAt.") || key.as_str() == "GemPick"
        })
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect();
    pairs.sort_by(|left, right| left.0.cmp(&right.0));
    pairs
}

pub fn antiban_pairs(values: &HashMap<String, String>) -> Vec<(String, String)> {
    ["HoverNextEnabled", "HoverNextChance", "DeviateEnabled", "DeviateChance"]
        .into_iter()
        .filter_map(|key| values.get(key).map(|value| (key.to_string(), value.clone())))
        .collect()
}

/// Fills hover-next and deviate the way the old antiban buttons did.
pub fn roll(values: &mut HashMap<String, String>, account: &str, random: bool) {
    let hover = roll_percent(account, "minehovernext", 8, 22, random);
    let deviate = roll_percent(account, "minedeviate", 8, 22, random);
    put(values, "HoverNextChance", &hover.to_string());
    put(values, "DeviateChance", &deviate.to_string());
    set_flag(values, "HoverNextEnabled", true);
    set_flag(values, "DeviateEnabled", true);
}

fn roll_percent(account: &str, field: &str, low: i32, high: i32, random: bool) -> i32 {
    if random {
        low + (field_hash(&format!("roll|{field}|{}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0))) * f64::from(high - low + 1)) as i32
    } else {
        low + (field_hash(&format!("{}|{field}", account.trim().to_lowercase())) * f64::from(high - low)).round() as i32
    }
    .clamp(low, high)
}

fn field_hash(text: &str) -> f64 {
    let mut hash: u32 = 0x811C_9DC5;
    for byte in text.bytes() {
        hash = hash.wrapping_mul(0x0100_0193) ^ u32::from(byte);
    }
    f64::from(hash) / f64::from(0xFFFF_FFFFu32)
}

pub fn validate(values: &HashMap<String, String>) -> Result<(), String> {
    let ore = text(values, "Ore");
    if ore_named(&ore).is_none() {
        return Err("Choose an ore.".into());
    }
    let location = text(values, "Location");
    let Some(site) = site_named(&location) else {
        return Err("Pick a location in AIO Mining.".into());
    };
    if site.rocks_for(&ore).is_empty() {
        return Err(format!("{location} does not have {ore}."));
    }
    if !fixed_rocks(&ore) && text(values, &rock_key(&location, &ore)).trim().eq_ignore_ascii_case("none") {
        return Err("Choose at least one rock.".into());
    }
    let farm = flag(values, "EnableFarmRuns");
    let bird = flag(values, "EnableBirdhouseRuns");
    if (farm || bird) && !site.supports_side_runs() {
        return Err(format!("Farm / birdhouse runs are not available at {location}."));
    }
    if farm || bird {
        let method = text(values, "BankReturnMethod");
        if method.trim().is_empty() || method.eq_ignore_ascii_case("(none)") {
            return Err("Farm / birdhouse runs need a return method for this location.".into());
        }
    }
    if !fixed_rocks(&ore) && flag(values, &station_on_key(&location, &ore)) {
        let stand = parse_pick(&text(values, &station_at_key(&location, &ore)));
        let Some(stand) = stand.first().copied() else {
            return Err("Click the tile you want to stand on.".into());
        };
        let chosen = chosen_rocks(site, &ore, values);
        if !beside(stand, &chosen) {
            return Err("No selected rocks are next to that tile.".into());
        }
    }
    Ok(())
}

pub fn show(ui: &mut Ui, values: &mut HashMap<String, String>) {
    let mut ore = text(values, "Ore");
    if ore_named(&ore).is_none() {
        ore = "Iron".to_string();
    }
    let ore_names: Vec<&str> = catalog().ores.iter().map(|item| item.name.as_str()).collect();
    choose(ui, "mine-ore", "Ore", "The rock type to mine. The location list only shows mines that have this ore.", &mut ore, &ore_names);
    put(values, "Ore", &ore);
    let sites = sites_for(&ore);
    let names: Vec<&str> = sites.iter().map(|site| site.name.as_str()).collect();
    let mut location = text(values, "Location");
    if location.eq_ignore_ascii_case("Auto-detect (stand at the rocks)") || !names.iter().any(|name| *name == location) {
        location = names.first().copied().unwrap_or("").to_string();
    }
    choose(ui, "mine-location", "Location", "The mine to work. Only locations with the selected ore are listed.", &mut location, &names);
    put(values, "Location", &location);
    let Some(site) = site_named(&location) else {
        return;
    };
    let mut modes = vec!["Powermine"];
    if site.has_bank() {
        modes.push("Bank");
    }
    let mut mode = text(values, "Mode");
    if !modes.iter().any(|item| item.eq_ignore_ascii_case(&mode)) {
        mode = "Powermine".to_string();
    }
    choose(ui, "mine-mode", "Mode", "Powermine drops ore as it is mined. Bank keeps the ore and banks when the inventory is full.", &mut mode, &modes);
    put(values, "Mode", &mode);
    if mode.eq_ignore_ascii_case("Bank") {
        let mut deposit = flag(values, "DepositAll");
        ui.horizontal(|ui| {
            ui.checkbox(&mut deposit, "Deposit All");
            crate::ui::help_tip(ui, "Click Deposit inventory. Lock items in the bank that should stay in your inventory.");
        });
        set_flag(values, "DepositAll", deposit);
    }
    let respawn = ore_named(&ore).map(|item| item.respawn_ms).unwrap_or(0);
    if respawn > HOP_MS {
        let mut hop = flag(values, "HopOnDepleted");
        ui.horizontal(|ui| {
            ui.checkbox(&mut hop, "Hop worlds on depleted");
            crate::ui::help_tip(ui, "When every rock is down and the respawn is 10 seconds or more, hop to another saved world and check the rocks again.");
        });
        set_flag(values, "HopOnDepleted", hop);
    }
    if fixed_rocks(&ore) {
        put(values, &rock_key(&site.name, &ore), "");
        set_flag(values, &station_on_key(&site.name, &ore), false);
        put(values, &station_at_key(&site.name, &ore), "");
        ui.add_space(5.0);
        ui.label("The active rock swaps between all three. The script mines whichever one has the yellow arrow and circle.");
    } else {
        let chosen = chosen_rocks(site, &ore, values);
        let total = site.rocks_for(&ore).len();
        ui.add_space(5.0);
        ui.horizontal(|ui| {
            let open_rocks = egui::Frame::new()
                .inner_margin(egui::Margin::symmetric(5, 3))
                .corner_radius(8.0)
                .stroke(Stroke::new(3.0_f32, Color32::from_rgba_unmultiplied(212, 175, 80, 55)))
                .show(ui, |ui| ui.button("Choose Rocks").clicked())
                .inner;
            if open_rocks {
                ui.ctx().data_mut(|data| data.insert_temp(choose_rocks_id(), true));
            }
            ui.label(format!("{}/{} rocks", chosen.len(), total));
            if flag(values, &station_on_key(&site.name, &ore)) {
                if let Some(tile) = parse_pick(&text(values, &station_at_key(&site.name, &ore))).first() {
                    ui.label(format!("Standing {}, {}", tile[0], tile[1]));
                }
            }
        });
        let mut rocks_open = ui.ctx().data(|data| data.get_temp(choose_rocks_id()).unwrap_or(false));
        let mut close_rocks = false;
        if rocks_open {
            egui::Window::new("Choose Rocks")
                .id(egui::Id::new("mine-choose-rocks"))
                .open(&mut rocks_open)
                .collapsible(false)
                .movable(false)
                .resizable(true)
                .default_size([720.0, 640.0])
                .show(ui.ctx(), |ui| {
                    egui::TopBottomPanel::bottom("mine-rocks-save")
                        .frame(egui::Frame::new().inner_margin(egui::Margin::symmetric(10, 8)))
                        .show_inside(ui, |ui| {
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui.add_sized([150.0, 32.0], egui::Button::new("Save and Close")).clicked() {
                                    close_rocks = true;
                                }
                            });
                        });
                    egui::ScrollArea::vertical()
                        .id_salt("choose-rocks-body")
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.label(RichText::new(format!("{ore} at {}", site.name)).strong());
                            ui.add_space(6.0);
                            rock_picker(ui, values, site, &ore);
                        });
                });
        }
        if close_rocks {
            rocks_open = false;
        }
        ui.ctx().data_mut(|data| data.insert_temp(choose_rocks_id(), rocks_open));
    }
    ui.add_space(8.0);
    if site.supports_side_runs() {
        let mut farm = flag(values, "EnableFarmRuns");
        let mut bird = flag(values, "EnableBirdhouseRuns");
        ui.horizontal(|ui| {
            ui.checkbox(&mut farm, "Farm runs");
            crate::ui::help_tip(ui, "Pause mining for a farm run when the timer is due, then come back.");
        });
        ui.horizontal(|ui| {
            ui.checkbox(&mut bird, "Birdhouse runs");
            crate::ui::help_tip(ui, "Pause mining for a birdhouse run when the timer is due, then come back.");
        });
        set_flag(values, "EnableFarmRuns", farm);
        set_flag(values, "EnableBirdhouseRuns", bird);
        if farm || bird {
            let returns: Vec<&str> = site.returns.iter().map(String::as_str).collect();
            let mut method = text(values, "BankReturnMethod");
            if !returns.iter().any(|item| item.eq_ignore_ascii_case(&method)) {
                method = returns.first().copied().unwrap_or("(none)").to_string();
            }
            choose(ui, "mine-return", "Bank return method", "How to return to this mine after farm or birdhouse runs.", &mut method, &returns);
            put(values, "BankReturnMethod", &method);
        } else {
            put(values, "BankReturnMethod", "(none)");
        }
    } else {
        set_flag(values, "EnableFarmRuns", false);
        set_flag(values, "EnableBirdhouseRuns", false);
        put(values, "BankReturnMethod", "(none)");
    }
    ui.add_space(8.0);
    ui.label(required_text(&ore, &mode, &text(values, "BankReturnMethod"), flag(values, "EnableFarmRuns"), flag(values, "EnableBirdhouseRuns")));
}

pub fn show_activity(ui: &mut Ui, values: &mut HashMap<String, String>) {
    ui.label(RichText::new("Activity Antiban").strong());
    ui.add_space(4.0);
    chance_row(ui, values, "HoverNextEnabled", "HoverNextChance", "20", "Hover next", "Once mining starts, sometimes hover the next rock and click it as soon as the overlay reads NOT mining. In bank mode a visible bank is hovered instead.");
    chance_row(ui, values, "DeviateEnabled", "DeviateChance", "15", "Deviate", "Sometimes mine a nearby rock that you left off the chosen rocks.");
}

fn fixed_rocks(ore: &str) -> bool {
    ore.eq_ignore_ascii_case("Daeyalt essence")
}

fn choose_rocks_id() -> egui::Id {
    egui::Id::new("mine-choose-rocks-open")
}

fn chance_row(ui: &mut Ui, values: &mut HashMap<String, String>, enabled_key: &str, chance_key: &str, default: &str, label: &str, tip: &str) {
    let mut on = flag(values, enabled_key);
    ui.horizontal(|ui| {
        ui.checkbox(&mut on, label);
        crate::ui::help_tip(ui, tip);
        if on {
            let mut chance = text(values, chance_key);
            if chance.trim().is_empty() {
                chance = default.to_string();
            }
            ui.label("Chance %");
            ui.add(egui::TextEdit::singleline(&mut chance).desired_width(48.0));
            if let Ok(number) = chance.trim().parse::<i32>() {
                chance = number.clamp(0, 100).to_string();
            }
            put(values, chance_key, &chance);
        }
    });
    set_flag(values, enabled_key, on);
    if text(values, chance_key).trim().is_empty() {
        put(values, chance_key, default);
    }
}

fn required_text(ore: &str, mode: &str, method: &str, farm: bool, bird: bool) -> String {
    let level = ore_named(ore).map(|item| item.level).unwrap_or(1);
    let mut parts = vec![format!("Any pickaxe (level {level} Mining for {ore})")];
    if mode.eq_ignore_ascii_case("Bank") && ore.eq_ignore_ascii_case("Coal") {
        parts.push("Coal bag (optional)".into());
    }
    if mode.eq_ignore_ascii_case("Bank") && ore.eq_ignore_ascii_case("Gems") {
        parts.push("Gem bag (optional)".into());
    }
    if ore.eq_ignore_ascii_case("Rubium deposit") {
        parts.push("Hammer and chisel".into());
    }
    if (farm || bird) && !method.trim().is_empty() && !method.eq_ignore_ascii_case("(none)") {
        parts.push(method.to_string());
    }
    format!("Required items: {}", parts.join(", "))
}

const TILE: i32 = 4;
const CHUNK: i32 = 256;
const SCOPE_X1: i32 = 16 * CHUNK;
const SCOPE_Y2: i32 = 196 * CHUNK;
const MAP_WIDTH: i32 = 51 * CHUNK;
const MAP_PAD: i32 = 4;

struct MineMap {
    texture: egui::TextureHandle,
    origin_x: i32,
    origin_y: i32,
    scale: i32,
}

fn location_map(ctx: &egui::Context, site: &Site, ore: &str) -> Option<MineMap> {
    let key = format!("{}|{}|{}", site.plane, site.name, ore);
    let mut cache = map_cache().lock().ok()?;
    if let Some(map) = cache.get(&key) {
        return Some(MineMap {
            texture: map.texture.clone(),
            origin_x: map.origin_x,
            origin_y: map.origin_y,
            scale: map.scale,
        });
    }
    let built = build_location_map(site, ore)?;
    let size = [built.image.width() as usize, built.image.height() as usize];
    let color = egui::ColorImage::from_rgba_unmultiplied(size, built.image.as_raw());
    let texture = ctx.load_texture(
        format!("mine-map-{key}"),
        color,
        egui::TextureOptions {
            magnification: egui::TextureFilter::Nearest,
            minification: egui::TextureFilter::Nearest,
            wrap_mode: egui::TextureWrapMode::ClampToEdge,
            mipmap_mode: None,
        },
    );
    let map = MineMap {
        texture,
        origin_x: built.origin_x,
        origin_y: built.origin_y,
        scale: built.scale,
    };
    cache.insert(
        key,
        MineMap {
            texture: map.texture.clone(),
            origin_x: map.origin_x,
            origin_y: map.origin_y,
            scale: map.scale,
        },
    );
    Some(map)
}

struct BuiltMap {
    image: RgbaImage,
    origin_x: i32,
    origin_y: i32,
    scale: i32,
}

fn build_location_map(site: &Site, ore: &str) -> Option<BuiltMap> {
    let rocks = site.rocks_for(ore);
    if rocks.is_empty() {
        return None;
    }
    let mut min_x = rocks[0][0];
    let mut max_x = rocks[0][0];
    let mut min_y = rocks[0][1];
    let mut max_y = rocks[0][1];
    for tile in rocks {
        min_x = min_x.min(tile[0]);
        max_x = max_x.max(tile[0]);
        min_y = min_y.min(tile[1]);
        max_y = max_y.max(tile[1]);
    }
    if let Some(bank) = site.bank {
        if bank[0] >= min_x - 8 && bank[0] <= max_x + 8 && bank[1] >= min_y - 8 && bank[1] <= max_y + 8 {
            min_x = min_x.min(bank[0]);
            max_x = max_x.max(bank[0]);
            min_y = min_y.min(bank[1]);
            max_y = max_y.max(bank[1]);
        }
    }
    min_x -= MAP_PAD;
    max_x += MAP_PAD;
    min_y -= MAP_PAD;
    max_y += MAP_PAD;

    let nw = rs_to_global(min_x, max_y);
    let se = rs_to_global(max_x, min_y);
    let c1 = global_to_chunk(nw.0.min(se.0), nw.1.min(se.1));
    let c2 = global_to_chunk(nw.0.max(se.0) + TILE - 1, nw.1.max(se.1) + TILE - 1);
    let min_cx = c1.0.min(c2.0);
    let max_cx = c1.0.max(c2.0);
    let min_cy = c1.1.min(c2.1);
    let max_cy = c1.1.max(c2.1);
    let chunks_x = (max_cx - min_cx + 1).max(1) as u32;
    let chunks_y = (max_cy - min_cy + 1).max(1) as u32;
    if chunks_x > 8 || chunks_y > 8 {
        return None;
    }
    let mut full = RgbaImage::new(chunks_x * CHUNK as u32, chunks_y * CHUNK as u32);
    let top_left = chunk_to_global(min_cx, max_cy);
    for cy in min_cy..=max_cy {
        for cx in min_cx..=max_cx {
            let Some(chunk) = chunk_image(site.plane, cx, cy) else {
                continue;
            };
            let origin = chunk_to_global(cx, cy);
            blit(&chunk, &mut full, origin.0 - top_left.0, origin.1 - top_left.1);
        }
    }
    let crop_x = (nw.0 - top_left.0).max(0);
    let crop_y = (nw.1 - top_left.1).max(0);
    let crop_w = (se.0 + TILE - top_left.0 - crop_x).max(1);
    let crop_h = (se.1 + TILE - top_left.1 - crop_y).max(1);
    let crop_w = crop_w.min(full.width() as i32 - crop_x).max(1) as u32;
    let crop_h = crop_h.min(full.height() as i32 - crop_y).max(1) as u32;
    let cropped = image::imageops::crop_imm(&full, crop_x as u32, crop_y as u32, crop_w, crop_h).to_image();
    let mut scale = 4;
    while scale > 1 && (cropped.width() as i32 * scale > 640 || cropped.height() as i32 * scale > 420) {
        scale -= 1;
    }
    let image = if scale == 1 {
        cropped
    } else {
        image::imageops::resize(
            &cropped,
            cropped.width() * scale as u32,
            cropped.height() * scale as u32,
            image::imageops::FilterType::Nearest,
        )
    };
    Some(BuiltMap {
        image,
        origin_x: top_left.0 + crop_x,
        origin_y: top_left.1 + crop_y,
        scale,
    })
}

fn paint_location_map(
    ui: &mut Ui,
    map: &MineMap,
    rocks: &[[i32; 2]],
    selected: &[[i32; 2]],
    stationary: bool,
    stand: Option<[i32; 2]>,
    bank: Option<[i32; 2]>,
) -> Option<[i32; 2]> {
    let width = map.texture.size()[0] as f32;
    let height = map.texture.size()[1] as f32;
    let response = ui.add(egui::Image::new(&map.texture).fit_to_exact_size(Vec2::new(width, height)).sense(Sense::click()));
    let rect = response.rect;
    let painter = ui.painter();
    for rock in rocks {
        let tile = tile_rect(rect, map, *rock);
        if selected.iter().any(|item| item == rock) {
            painter.rect_filled(tile, 0.0, Color32::from_rgba_unmultiplied(40, 190, 70, 120));
            painter.rect_stroke(tile, 0.0, Stroke::new(1.5_f32, Color32::from_rgb(90, 230, 110)), StrokeKind::Inside);
        } else {
            painter.rect_stroke(tile, 0.0, Stroke::new(1.0_f32, Color32::WHITE), StrokeKind::Inside);
        }
    }
    if let Some(bank) = bank {
        let tile = tile_rect(rect, map, bank);
        painter.rect_filled(tile, 0.0, Color32::from_rgb(24, 72, 120));
        painter.rect_stroke(tile, 0.0, Stroke::new(1.0_f32, Color32::from_rgb(224, 248, 255)), StrokeKind::Inside);
    }
    let pointer = response.hover_pos().or(response.interact_pointer_pos());
    if stationary {
        if let Some(stand) = stand {
            let tile = tile_rect(rect, map, stand);
            painter.rect_filled(tile, 0.0, Color32::from_rgba_unmultiplied(40, 90, 220, 160));
            painter.rect_stroke(tile, 0.0, Stroke::new(1.5_f32, Color32::from_rgb(80, 140, 255)), StrokeKind::Inside);
        }
        if let Some(pointer) = pointer {
            if let Some(tile) = pixel_to_tile(rect, map, pointer) {
                if !rocks.iter().any(|rock| *rock == tile) {
                    painter.rect_stroke(tile_rect(rect, map, tile), 0.0, Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(140, 180, 255, 200)), StrokeKind::Inside);
                }
            }
        }
    }
    let pressed = response.clicked() || (response.hovered() && ui.input(|input| input.pointer.primary_clicked()));
    if pressed {
        pointer.and_then(|pointer| pixel_to_tile(rect, map, pointer))
    } else {
        None
    }
}

fn tile_rect(map_rect: Rect, map: &MineMap, tile: [i32; 2]) -> Rect {
    let tex_w = map.texture.size()[0] as f32;
    let tex_h = map.texture.size()[1] as f32;
    let sx = if tex_w > 0.0 { map_rect.width() / tex_w } else { 1.0 };
    let sy = if tex_h > 0.0 { map_rect.height() / tex_h } else { 1.0 };
    let global = rs_to_global(tile[0], tile[1]);
    let x = (global.0 - map.origin_x) as f32 * map.scale as f32 * sx;
    let y = (global.1 - map.origin_y) as f32 * map.scale as f32 * sy;
    let size = TILE as f32 * map.scale as f32 * sx;
    Rect::from_min_size(Pos2::new(map_rect.min.x + x, map_rect.min.y + y), Vec2::new(size, TILE as f32 * map.scale as f32 * sy))
}

fn pixel_to_tile(map_rect: Rect, map: &MineMap, pointer: Pos2) -> Option<[i32; 2]> {
    if map.scale <= 0 || map_rect.width() <= 1.0 || map_rect.height() <= 1.0 {
        return None;
    }
    let x = (pointer.x - map_rect.min.x) / map_rect.width() * map.texture.size()[0] as f32;
    let y = (pointer.y - map_rect.min.y) / map_rect.height() * map.texture.size()[1] as f32;
    if x < 0.0 || y < 0.0 {
        return None;
    }
    let global_x = map.origin_x + (x / map.scale as f32).floor() as i32;
    let global_y = map.origin_y + (y / map.scale as f32).floor() as i32;
    Some(global_point_to_tile(global_x, global_y))
}

fn global_point_to_tile(global_x: i32, global_y: i32) -> [i32; 2] {
    let snapped_y = global_y.div_euclid(TILE) * TILE;
    [(global_x + SCOPE_X1).div_euclid(TILE), (50428 - snapped_y).div_euclid(TILE)]
}

fn rs_to_global(x: i32, y: i32) -> (i32, i32) {
    (x * TILE - SCOPE_X1, CHUNK - (y * TILE - SCOPE_Y2) - TILE)
}

fn global_to_chunk(mut x: i32, y: i32) -> (i32, i32) {
    while x > MAP_WIDTH {
        x -= MAP_WIDTH;
    }
    (16 + (x as f64 / CHUNK as f64).floor() as i32, 196 - (y as f64 / CHUNK as f64).floor() as i32)
}

fn chunk_to_global(x: i32, y: i32) -> (i32, i32) {
    (x * CHUNK - SCOPE_X1, SCOPE_Y2 - y * CHUNK)
}

fn map_cache() -> &'static Mutex<HashMap<String, MineMap>> {
    static CACHE: OnceLock<Mutex<HashMap<String, MineMap>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn chunk_image(plane: i32, x: i32, y: i32) -> Option<RgbaImage> {
    let key = (plane, x, y);
    let mut cache = chunk_cache().lock().ok()?;
    if let Some(image) = cache.get(&key) {
        return Some(image.clone());
    }
    let image = load_chunk(plane, x, y)?;
    cache.insert(key, image.clone());
    Some(image)
}

fn chunk_cache() -> &'static Mutex<HashMap<(i32, i32, i32), RgbaImage>> {
    static CACHE: OnceLock<Mutex<HashMap<(i32, i32, i32), RgbaImage>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn load_chunk(plane: i32, x: i32, y: i32) -> Option<RgbaImage> {
    let name = format!("{plane}-{x}-{y}.png");
    let mut archive = map_zip().lock().ok()?;
    let archive = archive.as_mut()?;
    let mut entry = archive.by_name(&name).ok()?;
    let mut bytes = Vec::new();
    entry.read_to_end(&mut bytes).ok()?;
    image::load_from_memory(&bytes).ok().map(|image| image.to_rgba8())
}

fn map_zip() -> &'static Mutex<Option<zip::ZipArchive<std::fs::File>>> {
    static ZIP: OnceLock<Mutex<Option<zip::ZipArchive<std::fs::File>>>> = OnceLock::new();
    ZIP.get_or_init(|| {
        let path = crate::paths::SimbaPaths::default_install()
            .include("SRL-B")
            .join("osr")
            .join("map")
            .join("files")
            .join("map.zip");
        let archive = std::fs::File::open(path).ok().and_then(|file| zip::ZipArchive::new(file).ok());
        Mutex::new(archive)
    })
}

fn blit(src: &RgbaImage, dst: &mut RgbaImage, at_x: i32, at_y: i32) {
    for y in 0..src.height() {
        for x in 0..src.width() {
            let dx = at_x + x as i32;
            let dy = at_y + y as i32;
            if dx >= 0 && dy >= 0 && (dx as u32) < dst.width() && (dy as u32) < dst.height() {
                dst.put_pixel(dx as u32, dy as u32, *src.get_pixel(x, y));
            }
        }
    }
}

fn rock_picker(ui: &mut Ui, values: &mut HashMap<String, String>, site: &Site, ore: &str) {
    let rocks = site.rocks_for(ore);
    if rocks.is_empty() {
        return;
    }
    let key = rock_key(&site.name, ore);
    let mut selected = selection_from_saved(&text(values, &key), rocks);
    ui.add_space(8.0);
    ui.label(RichText::new(format!("Rocks  {} of {}", selected.len(), rocks.len())).strong());
    ui.label(RichText::new("Green rocks are mined. Click a rock on the map to leave it out.").weak().size(12.0));
    ui.horizontal(|ui| {
        if ui.button("Select all").clicked() {
            put(values, &key, "");
            if site.name == "Shilo Underground Gem Mine" && ore.eq_ignore_ascii_case("Gems") {
                put(values, "GemPick", "");
            }
            selected = rocks.to_vec();
        }
        if ui.button("Select none").clicked() {
            put(values, &key, "none");
            if site.name == "Shilo Underground Gem Mine" && ore.eq_ignore_ascii_case("Gems") {
                put(values, "GemPick", "none");
            }
            selected.clear();
        }
    });
    let on_key = station_on_key(&site.name, ore);
    let mut stationary = flag(values, &on_key);
    ui.horizontal(|ui| {
        ui.checkbox(&mut stationary, "Stationary");
        crate::ui::help_tip(ui, "Tick this, then click an open tile on the map. The blue tile is where you stand, next to a rock you are mining.");
    });
    set_flag(values, &on_key, stationary);
    if site.name == "Shilo Underground Gem Mine" {
        let mut spin = text(values, "GemSpin");
        let spins = ["Clockwise", "Counter-clockwise", "Random"];
        if !spins.iter().any(|item| item.eq_ignore_ascii_case(&spin)) {
            spin = "Clockwise".to_string();
        }
        choose(ui, "mine-spin", "Rock direction", "The next selected rock is the next one around the mine in this direction.", &mut spin, &spins);
        put(values, "GemSpin", &spin);
    }
    let at_key = station_at_key(&site.name, ore);
    let mut stand = parse_pick(&text(values, &at_key)).first().copied();
    let mut changed = false;
    let mut stood_on_rock = false;
    if let Some(map) = location_map(ui.ctx(), site, ore) {
        if let Some(tile) = paint_location_map(ui, &map, rocks, &selected, stationary, stand, site.bank) {
            let is_rock = rocks.iter().any(|rock| *rock == tile);
            let occupied = site.rocks.values().flatten().any(|rock| *rock == tile);
            if stationary && !occupied {
                stand = Some(tile);
                put(values, &at_key, &format!("{}:{}", tile[0], tile[1]));
            } else if stationary {
                stood_on_rock = true;
            } else if is_rock {
                let on = selected.iter().any(|item| *item == tile);
                if on {
                    selected.retain(|item| *item != tile);
                } else {
                    selected.push(tile);
                }
                changed = true;
            }
        }
    } else {
        ui.label("The location map could not be loaded.");
        rock_buttons(ui, rocks, &mut selected, &mut changed);
    }
    if changed {
        store_rocks(values, &site.name, ore, rocks, &selected);
    }
    if stationary {
        if stood_on_rock {
            ui.label("That tile is a rock. Click an open tile beside it.");
        } else {
            match stand {
                Some(tile) if beside(tile, &selected) => ui.label(format!("Stand tile: {}, {}", tile[0], tile[1])),
                Some(_) => ui.label("No selected rocks are next to that tile."),
                None => ui.label("Click the open tile you want to stand on."),
            };
        }
    }
}

fn rock_buttons(ui: &mut Ui, rocks: &[[i32; 2]], selected: &mut Vec<[i32; 2]>, changed: &mut bool) {
    ui.horizontal_wrapped(|ui| {
        for tile in rocks {
            let on = selected.iter().any(|item| item == tile);
            let mut button = egui::Button::new(format!("{}, {}", tile[0], tile[1]));
            if on {
                button = button.fill(Color32::from_rgb(46, 140, 70));
            }
            if ui.add(button).clicked() {
                if on {
                    selected.retain(|item| item != tile);
                } else {
                    selected.push(*tile);
                }
                *changed = true;
            }
        }
    });
}

fn store_rocks(values: &mut HashMap<String, String>, site: &str, ore: &str, rocks: &[[i32; 2]], selected: &[[i32; 2]]) {
    let stored = if selected.is_empty() {
        "none".to_string()
    } else if selected.len() == rocks.len() {
        String::new()
    } else {
        format_pick(selected)
    };
    put(values, &rock_key(site, ore), &stored);
    if site == "Shilo Underground Gem Mine" && ore.eq_ignore_ascii_case("Gems") {
        put(values, "GemPick", &stored);
    }
}

fn selection_from_saved(raw: &str, rocks: &[[i32; 2]]) -> Vec<[i32; 2]> {
    if raw.trim().eq_ignore_ascii_case("none") {
        return Vec::new();
    }
    let saved = parse_pick(raw);
    if saved.is_empty() {
        return rocks.to_vec();
    }
    let kept: Vec<[i32; 2]> = saved.into_iter().filter(|tile| rocks.iter().any(|rock| rock == tile)).collect();
    if kept.is_empty() { rocks.to_vec() } else { kept }
}

fn chosen_rocks(site: &Site, ore: &str, values: &HashMap<String, String>) -> Vec<[i32; 2]> {
    selection_from_saved(&text(values, &rock_key(&site.name, ore)), site.rocks_for(ore))
}

fn beside(stand: [i32; 2], rocks: &[[i32; 2]]) -> bool {
    rocks.iter().any(|tile| {
        let dx = (tile[0] - stand[0]).abs();
        let dy = (tile[1] - stand[1]).abs();
        dx <= 1 && dy <= 1 && (dx != 0 || dy != 0)
    })
}

fn rock_key(site: &str, ore: &str) -> String {
    format!("Rocks.{site}.{ore}")
}

fn station_on_key(site: &str, ore: &str) -> String {
    format!("StationOn.{site}.{ore}")
}

fn station_at_key(site: &str, ore: &str) -> String {
    format!("StationAt.{site}.{ore}")
}

fn parse_pick(text: &str) -> Vec<[i32; 2]> {
    text.split('|')
        .filter_map(|part| {
            let (x, y) = part.trim().split_once(':')?;
            Some([x.trim().parse().ok()?, y.trim().parse().ok()?])
        })
        .collect()
}

fn format_pick(tiles: &[[i32; 2]]) -> String {
    let mut tiles = tiles.to_vec();
    tiles.sort_by_key(|tile| (tile[0], tile[1]));
    tiles.iter().map(|tile| format!("{}:{}", tile[0], tile[1])).collect::<Vec<_>>().join("|")
}

fn choose(ui: &mut Ui, salt: &str, label: &str, tip: &str, current: &mut String, options: &[&str]) {
    if options.is_empty() {
        return;
    }
    ui.horizontal(|ui| {
        ui.label(RichText::new(label).strong());
        if !tip.is_empty() {
            crate::ui::help_tip(ui, tip);
        }
    });
    ComboBox::from_id_salt(salt).width(360.0).selected_text(current.clone()).show_ui(ui, |ui| {
        for option in options {
            ui.selectable_value(current, (*option).to_string(), *option);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::{build_location_map, catalog, global_to_chunk, load_chunk, rs_to_global, site_named, sites_for, validate};
    use std::collections::HashMap;

    #[test]
    fn iron_locations_drop_auto_detect_and_keep_al_kharid() {
        let names: Vec<_> = sites_for("Iron").iter().map(|site| site.name.as_str()).collect();
        assert!(names.contains(&"Al Kharid Mine"));
        assert!(!names.iter().any(|name| name.contains("Auto-detect")));
        assert!(catalog().ores.iter().any(|ore| ore.name == "Iron" && ore.level == 15));
    }

    #[test]
    fn farm_runs_follow_the_site() {
        let alkharid = site_named("Al Kharid Mine").unwrap();
        assert!(alkharid.supports_side_runs());
        assert!(!alkharid.has_bank());
        let guild = site_named("Mining Guild").unwrap();
        assert!(!guild.supports_side_runs());
        assert_eq!(guild.returns, vec!["Skills Necklace".to_string()]);
    }

    #[test]
    fn a_missing_location_is_rejected() {
        let mut values = HashMap::new();
        values.insert("Ore".into(), "Iron".into());
        values.insert("Location".into(), "Auto-detect (stand at the rocks)".into());
        assert!(validate(&values).is_err());
        values.insert("Location".into(), "Al Kharid Mine".into());
        values.insert("EnableFarmRuns".into(), "true".into());
        assert!(validate(&values).is_err());
        values.insert("BankReturnMethod".into(), "Amulet of Glory".into());
        assert!(validate(&values).is_ok());
    }

    #[test]
    fn al_kharid_rock_lands_on_its_map_chunk() {
        let global = rs_to_global(3294, 3310);
        assert_eq!(global, (9080, 37188));
        assert_eq!(global_to_chunk(global.0, global.1), (51, 51));
        assert_eq!(super::global_point_to_tile(global.0, global.1), [3294, 3310]);
        assert_eq!(super::global_point_to_tile(global.0 + 3, global.1 + 3), [3294, 3310]);
        assert_eq!(super::global_point_to_tile(global.0 + 4, global.1), [3295, 3310]);
        assert_eq!(super::global_point_to_tile(global.0, global.1 + 4), [3294, 3309]);
        let image = load_chunk(0, 51, 51).expect("map chunk");
        assert_eq!((image.width(), image.height()), (256, 256));
        let site = site_named("Al Kharid Mine").unwrap();
        let built = build_location_map(site, "Iron").expect("al kharid map");
        let pixels = built.image.width() as usize * built.image.height() as usize;
        let opaque = built.image.pixels().filter(|pixel| pixel[3] > 200).count();
        assert!(opaque * 2 > pixels, "map image is empty");
        for rock in site.rocks_for("Iron") {
            let global = rs_to_global(rock[0], rock[1]);
            let x = (global.0 - built.origin_x) * built.scale + super::TILE * built.scale / 2;
            let y = (global.1 - built.origin_y) * built.scale + super::TILE * built.scale / 2;
            assert!(x >= 0 && y >= 0 && x < built.image.width() as i32 && y < built.image.height() as i32);
            assert!(built.image.get_pixel(x as u32, y as u32)[3] > 200);
        }
    }
}
