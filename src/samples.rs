//! Fully editable starter scenes made only with the offline catalogue.
use crate::{
    catalog::Catalog,
    finishes::{Finish, SIDE_B},
    lighting::GroundStyle,
    model::{NewLevel, Opening, OpeningKind, Point, Project},
    scene::SceneViewport,
    site::Kind,
};

pub fn linden(catalog: &Catalog) -> Project {
    let mut p = catalog.example();
    p.name = "Linden House".into();
    p.environment.ground = GroundStyle::Grass;
    p.environment.sun_azimuth = 25.;
    p.roof = Some(Default::default());
    let place = |p: &mut Project, id: &str, x: f64, z: f64, angle: f64| {
        let item = catalog.get(id).expect("starter model is bundled");
        let f = crate::plan::piece(item, p.next_id(), Point::new(x, z), angle);
        p.furniture.push(f);
    };
    for (x, z, width, height, sill) in [
        (-3.15, 2.63, 1.38, 1.68, 0.50),
        (2.4, 2.63, 1.9, 1.68, 0.50),
        (-4.38, 0., 1.8, 1.54, 0.62),
        (4.38, -0.65, 1.1, 1.42, 0.78),
    ] {
        let mut o =
            Opening::propose(&p, Point::new(x, z), OpeningKind::Window, None, 0.01).unwrap();
        o.width = width;
        o.height = height;
        o.sill = sill;
        p.openings.push(o);
    }
    for w in &mut p.walls[..4] {
        w.finishes
            .insert(SIDE_B.into(), Finish::natural("white_plaster_02"));
    }
    for o in &mut p.openings {
        if o.wall == 3 && o.kind == OpeningKind::Door {
            o.angle = 0.;
        }
    }
    p.furniture.retain(|f| f.position.x < 1.);
    for room in &mut p.room_styles {
        room.finishes.insert(
            crate::finishes::FLOOR.into(),
            Finish::natural(if room.anchor.x > 1. {
                "oak_wood_planks"
            } else {
                "herringbone_parquet"
            }),
        );
        if room.anchor.x > 1. {
            room.name = "Study".into();
        }
    }
    place(&mut p, "scopia:84", 1.94, -2.14, 0.);
    place(&mut p, "scopia:23", 1.93, -1.34, std::f64::consts::PI);
    place(&mut p, "scopia:157", 2.86, -2.20, 0.);
    let stairs = catalog.get(crate::building::STAIRS).unwrap();
    let mut flight = crate::plan::piece(stairs, p.next_id(), Point::new(3.64, 0.26), 0.);
    flight.depth = 3.48;
    p.furniture.push(flight);
    for (kind, x, z, u, v) in [
        (Kind::Patio, -4.38, 2.72, 0.65, 4.35),
        (Kind::Driveway, -2.32, 4.37, -0.86, 7.35),
        (Kind::Garden, 0.75, 2.95, 4.32, 3.54),
        (Kind::Pool, 5.25, -1.74, 8.48, 4.32),
        (Kind::Hedge, 9.3, -4.5, 9.3, 5.52),
        (Kind::Fence, -7.2, -4.55, 9.42, -4.55),
        (Kind::Fence, -7.2, -4.55, -7.2, 5.85),
        (Kind::Tree, -7., -4.4, -4.57, -1.9),
        (Kind::Tree, -6.84, 1.6, -4.62, 3.78),
        (Kind::Tree, 4.8, -4.27, 7.16, -2.07),
        (Kind::Mound, -6.6, 4.08, -3.18, 7.04),
        (Kind::Garden, 5.45, 4.87, 8.28, 5.53),
    ] {
        let mut object = kind
            .between(p.next_id(), Point::new(x, z), Point::new(u, v))
            .unwrap();
        if kind == Kind::Pool {
            object.finishes.insert(
                "liner".into(),
                Finish {
                    texture: "square_tiles_02".into(),
                    colour: Some([79, 170, 181]),
                    sheen: crate::finishes::Sheen::Satin,
                },
            );
            object
                .finishes
                .insert("coping".into(), Finish::natural("brushed_concrete"));
        }
        if kind == Kind::Driveway {
            object
                .finishes
                .insert("paving".into(), Finish::natural("stone_floor"));
        }
        if kind == Kind::Patio {
            object
                .finishes
                .insert("paving".into(), Finish::natural("terracotta_floor_tiles"));
        }
        p.furniture.push(object);
    }
    p.add_level(NewLevel::Shell).unwrap();
    for room in &mut p.room_styles {
        room.name = if room.anchor.x < 1. {
            "Bedroom"
        } else {
            "Landing"
        }
        .into();
    }
    place(&mut p, "scopia:3", -1.56, -1.22, 0.);
    place(&mut p, "scopia:87", -3.15, -1.99, 0.);
    place(&mut p, "scopia:36", 0.48, -1.96, 0.);
    place(&mut p, "scopia:24", -3.72, -0.49, -0.91);
    place(&mut p, "scopia:157", -3.96, -1.35, 0.28);
    // Keep source materials identifiable in the surface picker. Override
    // individual slots on this sample only, leaving the catalogue untouched.
    for item in &mut p.furniture {
        let Some(model) = catalog.get(&item.asset) else {
            continue;
        };
        for part in &model.model {
            let name = part.slot_name.to_ascii_lowercase();
            let finish = if name.contains("sobrecolchon") {
                Finish {
                    texture: "rough_linen".into(),
                    colour: Some([193, 215, 200]),
                    sheen: crate::finishes::Sheen::Matte,
                }
            } else if name.contains("fusta_llit") {
                Finish::natural("american_walnut_veneer")
            } else if name == "sillon_ref" {
                Finish {
                    texture: "wool_boucle".into(),
                    colour: Some([220, 196, 160]),
                    sheen: crate::finishes::Sheen::Matte,
                }
            } else if name.contains("tela_lamp_tile") {
                Finish {
                    texture: "rough_linen".into(),
                    colour: Some([236, 220, 192]),
                    sheen: crate::finishes::Sheen::Matte,
                }
            } else {
                continue;
            };
            item.finishes.insert(part.slot.clone(), finish);
        }
    }
    let balcony = Kind::Balcony
        .between(p.next_id(), Point::new(-4.32, 2.71), Point::new(0.65, 4.31))
        .unwrap();
    p.furniture.push(balcony);
    place(&mut p, "scopia:384", -3.57, 3.44, 0.6);
    place(&mut p, "scopia:36", 0.09, 3.39, 0.);
    let mut interior = SceneViewport::default();
    interior.inside(&p, &p.faces()[0]);
    let room_camera = interior.capture("Upstairs".into(), 1, false);
    p.active = 0;
    let mut view = SceneViewport::default();
    view.fit_building(&p);
    view.orbit(19., 5.);
    view.zoom(33.);
    p.views.push(view.capture("Poolside".into(), 0, true));
    p.views.push(room_camera);
    p
}
