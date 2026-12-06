//! Catalogue navigation labels. Source tags are search hints, never menu destinations.
pub const ROOMS: [&str; 12] = [
    "Living room",
    "Kitchen",
    "Bedroom",
    "Dining room",
    "Bathroom",
    "Office",
    "Kids’ room",
    "Outdoors",
    "Lighting",
    "Decor",
    "Utility",
    "Collections",
];
pub const BUILD: [&str; 3] = ["Doors", "Windows", "Structure"];

pub const FAMILIES: [&str; 12] = [
    "Seating",
    "Tables & desks",
    "Storage",
    "Beds & textiles",
    "Lighting",
    "Decor",
    "Kitchen",
    "Bathroom",
    "Garden",
    "Utility",
    "Electronics",
    "Leisure & more",
];

pub fn family(category: &str) -> &'static str {
    match category {
        "Armchairs" | "Benches" | "Chairs" | "Ottomans" | "Outdoor seating" | "Sofas"
        | "Stools" => "Seating",
        "Coffee tables" | "Console tables" | "Desks" | "Side tables" | "Tables"
        | "Carts & trolleys" => "Tables & desks",
        "Shelves & storage" | "Room dividers" => "Storage",
        "Beds" | "Rugs & textiles" | "Clothing & accessories" => "Beds & textiles",
        "Candles" | "Ceiling lights" | "Lamps" | "Outdoor lighting" | "Table lamps"
        | "Wall lights" | "Lanterns" => "Lighting",
        "Art & mirrors" | "Books & magazines" | "Clocks" | "Vases" | "Decorative objects" => {
            "Decor"
        }
        "Appliances" | "Food & drink" | "Kitchen tools" | "Tableware" => "Kitchen",
        "Accessible fixtures"
        | "Basins & vanities"
        | "Bathroom accessories"
        | "Baths & showers"
        | "Toilets" => "Bathroom",
        "Fire pits" | "Garden accessories" | "Landscaping" | "Plants" | "Planters"
        | "Pools & spas" | "Shelters & camping" => "Garden",
        "Electrical fittings"
        | "Fans"
        | "Fireplaces"
        | "Heating & cooling"
        | "Laundry & cleaning"
        | "Mobility aids"
        | "Office supplies"
        | "Security & entry"
        | "Tools" => "Utility",
        "Media & electronics" => "Electronics",
        _ => "Leisure & more",
    }
}

pub fn build_section(room: &str) -> Option<&'static str> {
    BUILD.into_iter().find(|&section| section == room)
}

/// Third-party libraries have free-form, often descriptive or numbered tags.
/// Prefer the model name, then look for a recognised noun anywhere in its tags.
pub fn imported(name: &str, room: &str, tags: &str, opening: bool) -> (&'static str, &'static str) {
    let noun = |text: &str| {
        text.to_lowercase()
            .split(|c: char| !c.is_alphabetic())
            .filter(|w| !w.is_empty())
            .map(str::to_owned)
            .collect::<Vec<_>>()
    };
    let words = noun(name);
    let hints = noun(tags);
    let has = |s: &[String], names: &[&str]| s.iter().any(|w| names.contains(&w.as_str()));
    let source = room.trim().to_lowercase();
    let structure = matches!(
        source.as_str(),
        "doors and windows" | "doors & windows" | "windows" | "doors"
    );
    if has(
        &words,
        &[
            "elevator",
            "lift",
            "stair",
            "stairs",
            "staircase",
            "escalator",
        ],
    ) && !has(&words, &["door", "doors"])
        || matches!(source.as_str(), "staircases" | "stairs")
    {
        return ("Structure", "Lifts & stairs");
    }
    let accessory = has(
        &words,
        &[
            "seat", "bench", "curtain", "curtains", "handle", "mat", "stop", "sensor", "sticker",
            "cabinet", "wardrobe", "fridge", "cupboard",
        ],
    );
    if opening || structure || !accessory {
        if has(
            &words,
            &["window", "windows", "skylight", "fenêtre", "finestra"],
        ) || source == "windows"
            || ((opening || structure) && has(&hints, &["window", "windows"]))
        {
            return ("Windows", "Windows");
        }
        if has(&words, &["door", "doors", "porte", "porta"])
            || source == "doors"
            || ((opening || structure) && has(&hints, &["door", "doors"]))
        {
            return ("Doors", "Doors");
        }
        if opening || structure {
            return ("Structure", "Openings");
        }
    }
    let known_room = match source.as_str() {
        "living room" | "lounge" => Some("Living room"),
        "kitchen" => Some("Kitchen"),
        "bedroom" => Some("Bedroom"),
        "dining room" => Some("Dining room"),
        "bathroom" => Some("Bathroom"),
        "office" => Some("Office"),
        "kids room" | "children" | "nursery" => Some("Kids’ room"),
        "exterior" | "outdoor" | "outdoors" | "garden" => Some("Outdoors"),
        "lights" | "lighting" => Some("Lighting"),
        "decoration" | "decor" => Some("Decor"),
        "utility" => Some("Utility"),
        _ => None,
    };
    for tokens in [&words, &hints] {
        if has(tokens, &["lamp", "lamps"]) && has(tokens, &["table", "desk", "bedside"]) {
            return (known_room.unwrap_or("Lighting"), "Table lamps");
        }
        if has(tokens, &["coffee"]) && has(tokens, &["table", "tables"]) {
            return (known_room.unwrap_or("Living room"), "Coffee tables");
        }
        for (aliases, default_room, category) in [
            (
                &["armchair", "armchairs", "fauteuil"][..],
                "Living room",
                "Armchairs",
            ),
            (
                &["sofa", "sofas", "couch", "couches"],
                "Living room",
                "Sofas",
            ),
            (&["stool", "stools"], "Kitchen", "Stools"),
            (&["chair", "chairs"], "Living room", "Chairs"),
            (&["nightstand", "nightstands"], "Bedroom", "Side tables"),
            (&["desk", "desks"], "Office", "Desks"),
            (&["table", "tables"], "Dining room", "Tables"),
            (&["bed", "beds", "crib"], "Bedroom", "Beds"),
            (
                &[
                    "shelf", "shelves", "bookcase", "storage", "wardrobe", "cabinet",
                ],
                "Living room",
                "Shelves & storage",
            ),
            (
                &["lamp", "lamps", "chandelier", "light", "lantern"],
                "Lighting",
                "Lamps",
            ),
            (&["plant", "plants", "tree", "flowers"], "Decor", "Plants"),
            (&["vase", "vases"], "Decor", "Vases"),
            (
                &["rug", "rugs", "carpet", "curtains", "pillow"],
                "Living room",
                "Rugs & textiles",
            ),
            (
                &["bath", "bathtub", "shower"],
                "Bathroom",
                "Baths & showers",
            ),
            (
                &["sink", "basin", "washbasin", "vanity"],
                "Bathroom",
                "Basins & vanities",
            ),
            (
                &["oven", "fridge", "dishwasher", "cooker"],
                "Kitchen",
                "Appliances",
            ),
        ] {
            if has(tokens, aliases) {
                return (known_room.unwrap_or(default_room), category);
            }
        }
    }
    (known_room.unwrap_or("Collections"), "Other pieces")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn descriptive_and_numeric_tags_never_become_menu_entries() {
        assert_eq!(
            imported(
                "Quadruple French window",
                "Doors and windows",
                "4; Adjustable",
                true
            ),
            ("Windows", "Windows")
        );
        assert_eq!(
            imported("Épure", "Living room", "4; Adjustable; Armchairs", false),
            ("Living room", "Armchairs")
        );
        assert_eq!(
            imported("Window seat", "Living room", "3", false),
            ("Living room", "Other pieces")
        );
        assert_eq!(
            imported("Double door wardrobe", "Bedroom", "", false),
            ("Bedroom", "Shelves & storage")
        );
        assert_eq!(
            imported("Objekt", "", "Adjustable, 4", false),
            ("Collections", "Other pieces")
        );
    }
}
