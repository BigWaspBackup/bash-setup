//! AIO Woodcutting setup. The page writes the same settings the script reads.

use std::collections::HashMap;
use std::io::Read;
use std::sync::{Mutex, OnceLock};

use egui::{Color32, ComboBox, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, Ui, Vec2};
use image::RgbaImage;

#[derive(Clone, serde::Deserialize)]
struct Site {
    name: String,
    plane: i32,
    #[serde(default)]
    bank: Option<[i32; 2]>,
    #[serde(default)]
    returns: Vec<String>,
    #[serde(default)]
    trees: HashMap<String, Vec<[i32; 2]>>,
}

#[derive(serde::Deserialize)]
struct Catalog {
    sites: Vec<Site>,
}

fn catalog() -> &'static Catalog {
    static CATALOG: OnceLock<Catalog> = OnceLock::new();
    CATALOG.get_or_init(|| serde_json::from_str(include_str!("woodcutting_catalog.json")).expect("woodcutting catalog"))
}

impl Site {
    fn trees_for(&self, tree: &str) -> &[[i32; 2]] {
        self.trees
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case(tree))
            .map(|(_, tiles)| tiles.as_slice())
            .unwrap_or(&[])
    }

    fn has_bank(&self) -> bool {
        self.bank.is_some()
    }

    fn supports_side_runs(&self) -> bool {
        if self.returns.is_empty() {
            return false;
        }
        // Skillcatalog may keep side runs off even when a return method exists (Darkmeyer).
        if let Some(place) = crate::skillcatalog::WOOD.iter().find(|place| place.name == self.name) {
            return place.side;
        }
        true
    }
}

fn site_named(name: &str) -> Option<&'static Site> {
    catalog().sites.iter().find(|site| site.name == name)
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
            key.starts_with("Trees.") || key.starts_with("StationOn.") || key.starts_with("StationAt.")
        })
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect();
    pairs.sort_by(|left, right| left.0.cmp(&right.0));
    pairs
}

fn tree_names(site: &Site) -> Vec<String> {
    let mut names: Vec<String> = site
        .trees
        .iter()
        .filter(|(_, tiles)| !tiles.is_empty())
        .map(|(name, _)| name.clone())
        .collect();
    if site.name == "Darkmeyer" && !names.iter().any(|n| n.eq_ignore_ascii_case("Blisterwood")) {
        names.push("Blisterwood".into());
    }
    if site.name == "Woodcutting Guild" && !names.iter().any(|n| n.eq_ignore_ascii_case("Redwood")) {
        names.push("Redwood".into());
    }
    names.sort_by(|a, b| a.to_ascii_lowercase().cmp(&b.to_ascii_lowercase()));
    names
}

pub fn wood_fletch(tree: &str) -> &'static [&'static str] {
    match tree {
        "Regular" => &["Arrow shaft", "Shortbow", "Longbow", "Wooden stock"],
        "Oak" => &["Arrow shaft", "Oak shortbow", "Oak longbow", "Oak stock", "Oak shield"],
        "Willow" => &["Arrow shaft", "Willow shortbow", "Willow longbow", "Willow stock", "Willow shield"],
        "Teak" => &["Teak stock"],
        "Maple" => &["Arrow shaft", "Maple shortbow", "Maple longbow", "Maple stock", "Maple shield"],
        "Mahogany" => &["Mahogany stock"],
        "Yew" => &["Arrow shaft", "Yew shortbow", "Yew longbow", "Yew stock", "Yew shield"],
        "Blisterwood" => &["Blisterwood stake"],
        "Magic" => &["Arrow shaft", "Magic shortbow", "Magic longbow", "Magic stock", "Magic shield"],
        "Redwood" => &["Arrow shaft", "Redwood shield", "Redwood hiking staff"],
        _ => &[],
    }
}

fn modes_for(site: &Site, tree: &str) -> Vec<&'static str> {
    if let Some(place) = crate::skillcatalog::WOOD.iter().find(|place| place.name == site.name) {
        let mut modes: Vec<&'static str> = place.modes.to_vec();
        if wood_fletch(tree).is_empty() {
            modes.retain(|mode| !mode.to_ascii_lowercase().contains("fletch"));
        }
        if modes.is_empty() {
            modes.push("Powercut");
        }
        return modes;
    }
    let mut modes = vec!["Powercut"];
    if site.has_bank() {
        modes.push("Bank");
    }
    if !wood_fletch(tree).is_empty() {
        modes.push("Fletch and drop");
        if site.has_bank() {
            modes.push("Fletch and bank");
        }
    }
    modes
}

pub fn wood_player_boost(location: &str, tree: &str) -> bool {
    if tree.eq_ignore_ascii_case("Regular") {
        return false;
    }
    !matches!(location, "Woodcutting Guild" | "Darkmeyer" | "Fossil Island")
}

pub fn wood_forestry(location: &str, tree: &str) -> bool {
    if matches!(tree, "Regular" | "Blisterwood" | "Arctic pine" | "Camphor" | "Rosewood") {
        return false;
    }
    !matches!(location, "Woodcutting Guild" | "Fossil Island" | "Darkmeyer")
}

fn fixed_trees(site: &Site, tree: &str) -> bool {
    site.trees_for(tree).is_empty()
}

fn snap(current: &str, options: &[&str]) -> String {
    options
        .iter()
        .find(|option| option.eq_ignore_ascii_case(current))
        .map(|option| (*option).to_string())
        .or_else(|| options.first().map(|option| (*option).to_string()))
        .unwrap_or_default()
}

pub fn validate(values: &HashMap<String, String>) -> Result<(), String> {
    let location = text(values, "Location");
    let Some(site) = site_named(&location) else {
        return Err("Pick a location in AIO Woodcutting.".into());
    };
    let tree = text(values, "Tree");
    let names = tree_names(site);
    if names.is_empty() {
        return Err(format!("{location} has no trees configured."));
    }
    if !names.iter().any(|name| name.eq_ignore_ascii_case(&tree)) {
        return Err(format!("Choose a tree at {location}."));
    }
    if !fixed_trees(site, &tree) && text(values, &tree_key(&location, &tree)).trim().eq_ignore_ascii_case("none") {
        return Err("Choose at least one tree.".into());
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
    if !fixed_trees(site, &tree) && flag(values, &station_on_key(&location, &tree)) {
        let stand = parse_pick(&text(values, &station_at_key(&location, &tree)));
        let Some(stand) = stand.first().copied() else {
            return Err("Click the tile you want to stand on.".into());
        };
        let chosen = chosen_trees(site, &tree, values);
        if !beside(stand, &chosen) {
            return Err("No selected trees are next to that tile.".into());
        }
    }
    Ok(())
}

pub fn show(ui: &mut Ui, values: &mut HashMap<String, String>) {
    let mut names: Vec<&str> = catalog().sites.iter().map(|site| site.name.as_str()).collect();
    names.sort_by(|left, right| left.to_ascii_lowercase().cmp(&right.to_ascii_lowercase()));
    let mut location = text(values, "Location");
    if location.eq_ignore_ascii_case("Ironwood") {
        location = "Sunbleak Island".to_string();
    }
    location = snap(&location, &names);
    choose(ui, "wc-location", "Location", "Where to chop.", &mut location, &names);
    put(values, "Location", &location);
    let Some(site) = site_named(&location) else {
        return;
    };

    let tree_list = tree_names(site);
    let tree_refs: Vec<&str> = tree_list.iter().map(String::as_str).collect();
    let mut tree = snap(&text(values, "Tree"), &tree_refs);
    choose(ui, "wc-tree", "Tree", "Which tree type to chop at this location.", &mut tree, &tree_refs);
    put(values, "Tree", &tree);

    let modes = modes_for(site, &tree);
    let mut mode = snap(&text(values, "Mode"), &modes);
    choose(
        ui,
        "wc-mode",
        "Mode",
        "Bank keeps logs. Drop or burn options clear the inventory without banking. Fletch options cut and fletch on the spot.",
        &mut mode,
        &modes,
    );
    put(values, "Mode", &mode);

    let products = wood_fletch(&tree);
    if mode.contains("Fletch") && !products.is_empty() {
        let mut item = snap(&text(values, "FletchItem"), products);
        choose(ui, "wc-fletch", "Fletch", "Item to fletch from the logs before banking or dropping.", &mut item, products);
        put(values, "FletchItem", &item);
    } else if products.is_empty() {
        put(values, "FletchItem", "");
    } else {
        put(values, "FletchItem", &snap(&text(values, "FletchItem"), products));
    }

    if wood_player_boost(&location, &tree) {
        let mut stay = flag(values, "StayNearPlayers");
        ui.horizontal(|ui| {
            ui.checkbox(&mut stay, "Stay near other players");
            crate::ui::help_tip(ui, "Prefer chopping near other players when the location allows it.");
        });
        set_flag(values, "StayNearPlayers", stay);
    } else {
        set_flag(values, "StayNearPlayers", false);
    }

    if wood_forestry(&location, &tree) {
        ui.add_space(8.0);
        ui.label(RichText::new("Forestry events").strong());
        let mut prefer = flag(values, "PreferForestryWorlds");
        ui.horizontal(|ui| {
            ui.checkbox(&mut prefer, "Prefer forestry worlds");
            crate::ui::help_tip(ui, "Hop only on members Forestry worlds. Timed hops, break hops, and every other hop use that list.");
        });
        set_flag(values, "PreferForestryWorlds", prefer);
        for (key, label, tip, default) in [
            ("ForestryRisingRoots", "Rising Roots", "Chop anima-infused roots when the green tile uptext is fused.", true),
            ("ForestryBeehive", "Beehive", "Build unfinished beehives from logs in the inventory.", true),
            ("ForestryRitual", "Enchantment Ritual", "Stand on the green ritual tile.", true),
            ("ForestryLeprechaun", "Woodcutting Leprechaun", "Stand on the rainbow and keep the luck buff.", true),
            ("ForestryPoachers", "Poachers", "Disarm fox traps until they stop spawning.", true),
        ] {
            let mut on = if values.contains_key(key) { flag(values, key) } else { default };
            ui.horizontal(|ui| {
                ui.checkbox(&mut on, label);
                crate::ui::help_tip(ui, tip);
            });
            set_flag(values, key, on);
        }
    } else {
        set_flag(values, "PreferForestryWorlds", false);
        for key in ["ForestryRisingRoots", "ForestryBeehive", "ForestryRitual", "ForestryLeprechaun", "ForestryPoachers"] {
            set_flag(values, key, false);
        }
    }

    if location == "Isle of Souls" && tree == "Teak" {
        let mut close = flag(values, "SoulsCloseTeaks");
        ui.horizontal(|ui| {
            ui.checkbox(&mut close, "Only the two close teaks");
            crate::ui::help_tip(ui, "Isle of Souls teak: chop the two trees that stand next to each other.");
        });
        set_flag(values, "SoulsCloseTeaks", close);
    } else {
        set_flag(values, "SoulsCloseTeaks", false);
    }

    if fixed_trees(site, &tree) {
        put(values, &tree_key(&site.name, &tree), "");
        set_flag(values, &station_on_key(&site.name, &tree), false);
        put(values, &station_at_key(&site.name, &tree), "");
    } else {
        let chosen = chosen_trees(site, &tree, values);
        let total = site.trees_for(&tree).len();
        ui.add_space(5.0);
        ui.horizontal(|ui| {
            let open_trees = egui::Frame::new()
                .inner_margin(egui::Margin::symmetric(5, 3))
                .corner_radius(8.0)
                .stroke(Stroke::new(3.0_f32, Color32::from_rgba_unmultiplied(212, 175, 80, 55)))
                .show(ui, |ui| ui.button("Choose Trees").clicked())
                .inner;
            if open_trees {
                ui.ctx().data_mut(|data| data.insert_temp(choose_trees_id(), true));
            }
            ui.label(format!("{}/{} trees", chosen.len(), total));
            if flag(values, &station_on_key(&site.name, &tree)) {
                if let Some(tile) = parse_pick(&text(values, &station_at_key(&site.name, &tree))).first() {
                    ui.label(format!("Standing {}, {}", tile[0], tile[1]));
                }
            }
        });
        let mut trees_open = ui.ctx().data(|data| data.get_temp(choose_trees_id()).unwrap_or(false));
        let mut close_trees = false;
        if trees_open {
            egui::Window::new("Choose Trees")
                .id(egui::Id::new("wc-choose-trees"))
                .open(&mut trees_open)
                .collapsible(false)
                .movable(false)
                .resizable(true)
                .default_size([720.0, 640.0])
                .show(ui.ctx(), |ui| {
                    egui::TopBottomPanel::bottom("wc-trees-save")
                        .frame(egui::Frame::new().inner_margin(egui::Margin::symmetric(10, 8)))
                        .show_inside(ui, |ui| {
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui.add_sized([150.0, 32.0], egui::Button::new("Save and Close")).clicked() {
                                    close_trees = true;
                                }
                            });
                        });
                    egui::ScrollArea::vertical()
                        .id_salt("choose-trees-body")
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.label(RichText::new(format!("{tree} at {}", site.name)).strong());
                            ui.add_space(6.0);
                            tree_picker(ui, values, site, &tree);
                        });
                });
        }
        if close_trees {
            trees_open = false;
        }
        ui.ctx().data_mut(|data| data.insert_temp(choose_trees_id(), trees_open));
    }

    ui.add_space(8.0);
    if site.supports_side_runs() {
        let mut farm = flag(values, "EnableFarmRuns");
        let mut bird = flag(values, "EnableBirdhouseRuns");
        ui.horizontal(|ui| {
            ui.checkbox(&mut farm, "Farm runs");
            crate::ui::help_tip(ui, "Pause woodcutting for a farm run when the timer is due, then come back.");
        });
        ui.horizontal(|ui| {
            ui.checkbox(&mut bird, "Birdhouse runs");
            crate::ui::help_tip(ui, "Pause woodcutting for a birdhouse run when the timer is due, then come back.");
        });
        set_flag(values, "EnableFarmRuns", farm);
        set_flag(values, "EnableBirdhouseRuns", bird);
        if farm || bird {
            let returns: Vec<&str> = site.returns.iter().map(String::as_str).collect();
            let mut method = text(values, "BankReturnMethod");
            if !returns.iter().any(|item| item.eq_ignore_ascii_case(&method)) {
                method = returns.first().copied().unwrap_or("(none)").to_string();
            }
            choose(ui, "wc-return", "Bank return method", "How to return to this location after farm or birdhouse runs.", &mut method, &returns);
            put(values, "BankReturnMethod", &method);
        } else {
            put(values, "BankReturnMethod", "(none)");
        }
    } else {
        set_flag(values, "EnableFarmRuns", false);
        set_flag(values, "EnableBirdhouseRuns", false);
        put(values, "BankReturnMethod", "(none)");
    }
}

fn choose_trees_id() -> egui::Id {
    egui::Id::new("wc-choose-trees-open")
}

fn tree_picker(ui: &mut Ui, values: &mut HashMap<String, String>, site: &Site, tree: &str) {
    let trees = site.trees_for(tree);
    if trees.is_empty() {
        return;
    }
    let key = tree_key(&site.name, tree);
    let mut selected = selection_from_saved(&text(values, &key), trees);
    ui.add_space(8.0);
    ui.label(RichText::new(format!("Trees  {} of {}", selected.len(), trees.len())).strong());
    ui.label(RichText::new("Green trees are chopped. Click a tree on the map to leave it out.").weak().size(12.0));
    ui.horizontal(|ui| {
        if ui.button("Select all").clicked() {
            put(values, &key, "");
            selected = trees.to_vec();
        }
        if ui.button("Select none").clicked() {
            put(values, &key, "none");
            selected.clear();
        }
    });
    let on_key = station_on_key(&site.name, tree);
    let mut stationary = flag(values, &on_key);
    ui.horizontal(|ui| {
        ui.checkbox(&mut stationary, "Stationary");
        crate::ui::help_tip(ui, "Tick this, then click an open tile on the map. The blue tile is where you stand, next to a tree you are chopping.");
    });
    set_flag(values, &on_key, stationary);
    let at_key = station_at_key(&site.name, tree);
    let mut stand = parse_pick(&text(values, &at_key)).first().copied();
    let mut changed = false;
    let mut stood_on_tree = false;
    if let Some(map) = location_map(ui.ctx(), site, tree) {
        if let Some(tile) = paint_location_map(ui, &map, trees, &selected, stationary, stand, site.bank) {
            let is_tree = trees.iter().any(|item| *item == tile);
            let occupied = site.trees.values().flatten().any(|item| *item == tile);
            if stationary && !occupied {
                stand = Some(tile);
                put(values, &at_key, &format!("{}:{}", tile[0], tile[1]));
            } else if stationary {
                stood_on_tree = true;
            } else if is_tree {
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
        tree_buttons(ui, trees, &mut selected, &mut changed);
    }
    if changed {
        store_trees(values, &site.name, tree, trees, &selected);
    }
    if stationary {
        if stood_on_tree {
            ui.label("That tile is a tree. Click an open tile beside it.");
        } else {
            match stand {
                Some(tile) if beside(tile, &selected) => ui.label(format!("Stand tile: {}, {}", tile[0], tile[1])),
                Some(_) => ui.label("No selected trees are next to that tile."),
                None => ui.label("Click the open tile you want to stand on."),
            };
        }
    }
}

fn tree_buttons(ui: &mut Ui, trees: &[[i32; 2]], selected: &mut Vec<[i32; 2]>, changed: &mut bool) {
    ui.horizontal_wrapped(|ui| {
        for tile in trees {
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

fn store_trees(values: &mut HashMap<String, String>, site: &str, tree: &str, trees: &[[i32; 2]], selected: &[[i32; 2]]) {
    let stored = if selected.is_empty() {
        "none".to_string()
    } else if selected.len() == trees.len() {
        String::new()
    } else {
        format_pick(selected)
    };
    put(values, &tree_key(site, tree), &stored);
}

fn selection_from_saved(raw: &str, trees: &[[i32; 2]]) -> Vec<[i32; 2]> {
    if raw.trim().eq_ignore_ascii_case("none") {
        return Vec::new();
    }
    let saved = parse_pick(raw);
    if saved.is_empty() {
        return trees.to_vec();
    }
    let kept: Vec<[i32; 2]> = saved.into_iter().filter(|tile| trees.iter().any(|tree| tree == tile)).collect();
    if kept.is_empty() { trees.to_vec() } else { kept }
}

fn chosen_trees(site: &Site, tree: &str, values: &HashMap<String, String>) -> Vec<[i32; 2]> {
    selection_from_saved(&text(values, &tree_key(&site.name, tree)), site.trees_for(tree))
}

fn beside(stand: [i32; 2], trees: &[[i32; 2]]) -> bool {
    trees.iter().any(|tile| {
        let dx = (tile[0] - stand[0]).abs();
        let dy = (tile[1] - stand[1]).abs();
        dx <= 1 && dy <= 1 && (dx != 0 || dy != 0)
    })
}

fn tree_key(site: &str, tree: &str) -> String {
    format!("Trees.{site}.{tree}")
}

fn station_on_key(site: &str, tree: &str) -> String {
    format!("StationOn.{site}.{tree}")
}

fn station_at_key(site: &str, tree: &str) -> String {
    format!("StationAt.{site}.{tree}")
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

fn location_map(ctx: &egui::Context, site: &Site, tree: &str) -> Option<SiteMap> {
    let key = format!("{}|{}|{}", site.plane, site.name, tree);
    let mut cache = map_cache().lock().ok()?;
    if let Some(map) = cache.get(&key) {
        return Some(SiteMap {
            texture: map.texture.clone(),
            origin_x: map.origin_x,
            origin_y: map.origin_y,
            scale: map.scale,
        });
    }
    let built = build_location_map(site, tree)?;
    let size = [built.image.width() as usize, built.image.height() as usize];
    let color = egui::ColorImage::from_rgba_unmultiplied(size, built.image.as_raw());
    let texture = ctx.load_texture(
        format!("wood-map-{key}"),
        color,
        egui::TextureOptions {
            magnification: egui::TextureFilter::Nearest,
            minification: egui::TextureFilter::Nearest,
            wrap_mode: egui::TextureWrapMode::ClampToEdge,
            mipmap_mode: None,
        },
    );
    let map = SiteMap {
        texture,
        origin_x: built.origin_x,
        origin_y: built.origin_y,
        scale: built.scale,
    };
    cache.insert(
        key,
        SiteMap {
            texture: map.texture.clone(),
            origin_x: map.origin_x,
            origin_y: map.origin_y,
            scale: map.scale,
        },
    );
    Some(map)
}

fn build_location_map(site: &Site, tree: &str) -> Option<BuiltMap> {
    let rocks = site.trees_for(tree);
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


const TILE: i32 = 4;
const CHUNK: i32 = 256;
const SCOPE_X1: i32 = 16 * CHUNK;
const SCOPE_Y2: i32 = 196 * CHUNK;
const MAP_WIDTH: i32 = 51 * CHUNK;
const MAP_PAD: i32 = 4;

struct SiteMap {
    texture: egui::TextureHandle,
    origin_x: i32,
    origin_y: i32,
    scale: i32,
}

struct BuiltMap {
    image: RgbaImage,
    origin_x: i32,
    origin_y: i32,
    scale: i32,
}

fn paint_location_map(
    ui: &mut Ui,
    map: &SiteMap,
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

fn tile_rect(map_rect: Rect, map: &SiteMap, tile: [i32; 2]) -> Rect {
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

fn pixel_to_tile(map_rect: Rect, map: &SiteMap, pointer: Pos2) -> Option<[i32; 2]> {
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

fn map_cache() -> &'static Mutex<HashMap<String, SiteMap>> {
    static CACHE: OnceLock<Mutex<HashMap<String, SiteMap>>> = OnceLock::new();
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

#[cfg(test)]
mod tests {
    use super::{site_named, tree_names, validate, wood_fletch, wood_forestry, wood_player_boost};
    use std::collections::HashMap;

    #[test]
    fn hosidius_has_oak_and_bank() {
        let site = site_named("Hosidius").expect("hosidius");
        assert_eq!(site.trees_for("Oak"), &[[1751, 3602]]);
        assert!(site.has_bank());
        assert!(site.supports_side_runs());
        assert!(super::modes_for(site, "Oak").contains(&"Fletch and bank"));
    }

    #[test]
    fn darkmeyer_is_fixed_and_skips_side_runs() {
        let site = site_named("Darkmeyer").expect("darkmeyer");
        assert!(site.trees_for("Blisterwood").is_empty());
        assert!(tree_names(site).iter().any(|name| name == "Blisterwood"));
        assert!(!site.supports_side_runs());
    }

    #[test]
    fn wood_options_follow_location_and_tree() {
        assert_eq!(wood_fletch("Teak"), &["Teak stock"]);
        assert!(wood_player_boost("Seers' Village", "Yew"));
        assert!(!wood_player_boost("Fossil Island", "Teak"));
        assert!(wood_forestry("Seers' Village", "Maple"));
        assert!(!wood_forestry("Woodcutting Guild", "Yew"));
        let fossil = site_named("Fossil Island").unwrap();
        assert!(super::modes_for(fossil, "Camphor")
            .iter()
            .all(|mode| !mode.to_ascii_lowercase().contains("fletch")));
        let draynor = site_named("Draynor Village").unwrap();
        assert!(super::modes_for(draynor, "Willow").contains(&"Bank"));
        assert!(super::modes_for(draynor, "Willow").contains(&"Fletch and bank"));
        let seers = site_named("Seers' Village").unwrap();
        assert!(super::modes_for(seers, "Maple").contains(&"Fletch and bank"));
        let prif = site_named("Prifddinas").unwrap();
        assert!(super::modes_for(prif, "Yew").contains(&"Bank"));
        let rimmington = site_named("Rimmington").unwrap();
        assert!(!super::modes_for(rimmington, "Willow").contains(&"Bank"));
        let shore = site_named("The Summer Shore").unwrap();
        assert!(super::modes_for(shore, "Camphor").contains(&"Bank"));
    }

    #[test]
    fn choosing_none_is_rejected() {
        let mut values = HashMap::new();
        values.insert("Location".into(), "Hosidius".into());
        values.insert("Tree".into(), "Oak".into());
        values.insert("Mode".into(), "Powercut".into());
        values.insert("Trees.Hosidius.Oak".into(), "none".into());
        assert!(validate(&values).is_err());
        values.insert("Trees.Hosidius.Oak".into(), "".into());
        assert!(validate(&values).is_ok());
    }
}

