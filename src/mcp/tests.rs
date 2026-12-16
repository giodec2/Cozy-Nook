//! Exercise the same tool requests as a client, without a display or personal library.
use super::*;
use crate::model::Project;
use tokio::sync::oneshot;

fn test_session(run: impl FnOnce(&mut Session<'_>)) {
    static CATALOG: LazyLock<Catalog> = LazyLock::new(Catalog::default);
    let mut editor = Editor::new(Project::default());
    let mut session = Session {
        editor: &mut editor,
        catalog: &CATALOG,
        view: &mut SceneViewport::default(),
        photo: &mut PhotoJob::default(),
        libraries: &LibraryBrowser::default(),
        headless: false,
    };
    run(&mut session);
}

fn call(session: &mut Session<'_>, name: &str, args: Value) -> Result<Value, String> {
    let (result, rx) = oneshot::channel();
    session.respond(server::Pending {
        request: Request {
            name: name.into(),
            arguments: args.as_object().unwrap().clone(),
        },
        result,
    });
    let reply = rx.blocking_recv().unwrap()?;
    Ok(reply.structured_content.unwrap())
}

fn edit(session: &mut Session<'_>, ops: Value) -> Result<Value, String> {
    call(session, "apply_edits", json!({"operations":ops}))
}

#[test]
fn edits_are_atomic_versioned_and_undoable_as_one_unit() {
    test_session(|s| {
        let first = call(s, "get_state", json!({})).unwrap();
        let layout = json!([
            {"op":"add_room","a":[0,0],"b":[6,4],"name":"Study"},
            {"op":"add_opening","wall":1,"kind":"Window","offset":2},
            {"op":"place","asset":"desk","position":[2,1]}
        ]);
        let dry = call(
            s,
            "apply_edits",
            json!({"operations":layout,"preview":true}),
        )
        .unwrap();
        assert_eq!(dry["applied"], false);
        assert_eq!(call(s, "get_state", json!({})).unwrap(), first);
        let committed = edit(s, layout.clone()).unwrap();
        assert_eq!(committed["results"], dry["results"]);
        let before = call(s, "inspect_floor", json!({})).unwrap();
        assert!(
            edit(
                s,
                json!([
                    {"op":"set_item","id":6,"position":[5,2]},
                    {"op":"add_opening","wall":1,"kind":"Door","offset":2.1}
                ])
            )
            .unwrap_err()
            .contains("Operation 2")
        );
        assert!(
            call(
                s,
                "apply_edits",
                json!({"expected_revision":first["revision"],"operations":layout})
            )
            .is_err()
        );
        assert_eq!(call(s, "inspect_floor", json!({})).unwrap(), before);
        assert!(call(s, "new_project", json!({"name":"Other"})).is_err());
        let undo = call(s, "history", json!({"action":"undo"})).unwrap();
        assert_eq!(undo["project"]["floors"][0]["walls"], 0);
        assert_eq!(undo["project"]["dirty"], false);
        let redo = call(s, "history", json!({"action":"redo"})).unwrap();
        assert_eq!(redo["project"]["rooms"][0]["name"], "Study");
    });
}

#[test]
fn a_floor_switch_is_navigation_and_items_are_local_to_each_floor() {
    test_session(|s| {
        edit(
            s,
            json!([
                {"op":"add_room","a":[0,0],"b":[6,4],"name":"Day"},
                {"op":"place","asset":"chair","position":[2,1]},
                {"op":"add_floor","source":"Duplicate"},
                {"op":"set_room","room":"Day","name":"Night"},
                {"op":"set_item","id":5,"position":[3,2]}
            ]),
        )
        .unwrap();
        // Just visiting another floor must not create another history entry.
        edit(s, json!([{"op":"use_floor","floor":0}])).unwrap();
        let ground = call(s, "inspect_object", json!({"target":"item:5"})).unwrap();
        assert_eq!(ground["position"], json!([2., 1.]));
        let upstairs = call(s, "inspect_floor", json!({"floor":1,"room":"Night"})).unwrap();
        assert_eq!(upstairs["items"][0]["position"], json!([3., 2.]));
        assert!(call(s, "select_objects", json!({"targets":["Night"]})).is_err());
        assert_eq!(
            call(s, "get_state", json!({})).unwrap()["project"]["floor"],
            0
        );
        let undo = call(s, "history", json!({"action":"undo"})).unwrap();
        assert_eq!(undo["project"]["floors"].as_array().unwrap().len(), 1);
    });
}

#[test]
fn placed_items_report_their_actual_rooms_and_floor_local_targets() {
    test_session(|s| {
        edit(
            s,
            json!([
                {"op":"add_room","a":[0,0],"b":[6,4],"name":"Study"},
                {"op":"place","asset":"chair","position":[2,1],"name":"Family seat"},
                {"op":"add_floor","source":"Duplicate"},
                {"op":"set_room","room":"Study","name":"Reading corner"},
                {"op":"place","asset":"chair","position":[8,1]}
            ]),
        )
        .unwrap();
        s.editor.mcp.read_only = true;
        let before = call(s, "get_state", json!({})).unwrap();
        let page = call(s, "find_items", json!({"query":"FAMILY Chair","limit":1})).unwrap();
        assert_eq!(page["total"], 2);
        assert_eq!(page["items"][0]["floor"], 0);
        assert_eq!(page["items"][0]["room"], "Study");
        assert_eq!(page["items"][0]["source"], "bundled");
        let rest = call(
            s,
            "find_items",
            json!({"asset":"chair","offset":page["next_offset"]}),
        )
        .unwrap();
        assert_eq!(rest["items"][0]["floor"], 1);
        assert_eq!(rest["items"][0]["target"], page["items"][0]["target"]);
        assert_eq!(rest["items"][0]["room"], "Reading corner");
        assert_eq!(rest["items"][0]["room_target"], "room:1");
        assert!(rest["items"][1]["room"].is_null());
        assert!(rest["next_offset"].is_null());
        let piece = call(s, "inspect_object", json!({"target":"item:5","floor":0})).unwrap();
        assert_eq!(piece["room"], "Study");
        assert_eq!(
            call(s, "find_items", json!({"floor":0})).unwrap()["total"],
            1
        );
        assert_eq!(
            call(s, "find_items", json!({"source":"downloaded"})).unwrap()["total"],
            0
        );
        assert!(call(s, "find_items", json!({"floor":2})).is_err());
        assert!(call(s, "find_items", json!({"limit":0})).is_err());
        assert_eq!(call(s, "get_state", json!({})).unwrap(), before);
    });
}

#[test]
fn align_and_space_real_furniture_then_duplicate_and_delete() {
    test_session(|s| {
        edit(
            s,
            json!([
                {"op":"place","asset":"chair","position":[1,1],"width":0.5},
                {"op":"place","asset":"chair","position":[1.7,1.2],"width":0.5},
                {"op":"place","asset":"chair","position":[5,1.4],"width":0.5},
                {"op":"arrange","axis":"x","action":"Space","targets":["item:1","item:2","item:3"]},
                {"op":"arrange","axis":"y","action":"Middle","targets":["item:1","item:2","item:3"]}
            ]),
        )
        .unwrap();
        let data = call(s, "inspect_floor", json!({})).unwrap();
        assert_eq!(data["items"][1]["position"], json!([3., 1.2]));
        assert_eq!(
            data["items"][0]["position"][1],
            data["items"][2]["position"][1]
        );
        let result = edit(
            s,
            json!([{"op":"duplicate","targets":["item:2"],"delta":[0,1]}]),
        )
        .unwrap();
        assert_eq!(result["results"][0]["result"]["targets"], json!(["item:4"]));
        edit(
            s,
            json!([{"op":"delete","targets":["item:1","item:2","item:3"]}]),
        )
        .unwrap();
        let data = call(s, "inspect_floor", json!({})).unwrap();
        assert_eq!(data["items"].as_array().unwrap().len(), 1);
        assert_eq!(data["items"][0]["target"], "item:4");
    });
}

#[test]
fn edit_room_geometry_keeps_linked_walls_and_openings() {
    test_session(|s| {
        edit(
            s,
            json!([
                {"op":"add_room","name":"Reading","a":[0,0],"b":[4,3],"inside":true},
                {"op":"add_opening","kind":"Door","wall":1,"offset":2},
                {"op":"place","asset":"chair","position":[1,1]},
                {"op":"set_opening","id":5,"reverse_swing":true,"hinge_right":true,"angle":80},
                {"op":"set_room","room":"Reading","inside_size":[6,4]},
                {"op":"move","targets":["Reading"],"delta":[4,-2]}
            ]),
        )
        .unwrap();
        let data = call(s, "inspect_floor", json!({"room":"Reading"})).unwrap();
        assert_eq!(data["items"][0]["position"], json!([5., -1.]));
        assert_eq!(data["openings"][0]["hinge_right"], true);
        assert_eq!(data["openings"][0]["reverse_swing"], true);
        assert!((data["rooms"][0]["area"].as_f64().unwrap() - 24.).abs() < 1e-5);
        assert!(
            edit(
                s,
                json!([{"op":"add_room","name":"Nested","a":[4.5,-1.7],"b":[5.6,-0.5]}])
            )
            .is_err()
        );
    });
}

#[test]
fn room_selection_does_not_discard_drafts_or_change_the_wrong_floor() {
    test_session(|s| {
        edit(
            s,
            json!([
                {"op":"add_room","name":"Study","a":[0,0],"b":[4,4]},
                {"op":"add_room","name":"Study","a":[4,0],"b":[8,4]}
            ]),
        )
        .unwrap();
        let selection = call(
            s,
            "select_objects",
            json!({"targets":["room:1","item:404"]}),
        );
        assert!(selection.is_err());
        assert!(call(s, "select_objects", json!({"targets":["Study"]})).is_err());
        call(s, "select_objects", json!({"targets":["room:2"]})).unwrap();
        s.editor.name_draft = "typing in the desktop".to_owned();
        assert!(call(s, "select_objects", json!({"targets":[]})).is_err());
        let state = call(s, "get_state", json!({})).unwrap();
        assert_eq!(state["project"]["selection"], json!(["room:2"]));
        assert_eq!(s.editor.name_draft, "typing in the desktop");
    });
}

#[test]
fn a_read_only_connection_can_inspect_but_cannot_edit_export_or_render() {
    test_session(|s| {
        edit(
            s,
            json!([{"op":"add_room","name":"Study","a":[0,0],"b":[4,4]}]),
        )
        .unwrap();
        let before = call(s, "inspect_floor", json!({})).unwrap();
        s.editor.mcp.read_only = true;
        for (name, args) in [
            (
                "apply_edits",
                json!({"operations":[{"op":"delete","targets":["Study"]}]}),
            ),
            ("new_project", json!({"name":"Replaced"})),
            ("history", json!({"action":"undo"})),
            ("save_project", json!({})),
            ("export_project", json!({"format":"pdf"})),
            ("start_render", json!({})),
            ("cancel_render", json!({"job_id":1})),
        ] {
            assert!(call(s, name, args).unwrap_err().contains("read-only"));
        }
        assert_eq!(call(s, "inspect_floor", json!({})).unwrap(), before);
    });
}

#[test]
fn enter_a_furnished_room_chooses_an_unobstructed_view_and_respects_explicit_aim() {
    test_session(|s| {
        edit(
            s,
            json!([
                {"op":"add_room","a":[0,0],"b":[7.2,4.2],"name":"Guest bedroom"},
                {"op":"place","asset":"wardrobe","position":[6.25,3.73],"rotation":180}
            ]),
        )
        .unwrap();
        call(s, "select_objects", json!({"targets":["Guest bedroom"]})).unwrap();
        call(s, "set_view", json!({"mode":"room"})).unwrap();
        let eye = s.view.camera_position();
        let point = crate::model::Point::new(eye.x.into(), eye.z.into());
        assert!(s.editor.rooms[0].contains(point));
        assert!(!crate::picking::Ray::above_item(
            point,
            &s.editor.project.furniture[0]
        ));
        assert!((eye.y - 1.52).abs() < 1e-4);
        assert!(s.view.fov.to_degrees() > 50.);
        call(s, "set_view", json!({"mode":"room","fov":47})).unwrap();
        assert!((s.view.fov.to_degrees() - 47.).abs() < 1e-4);
        call(
            s,
            "set_view",
            json!({"mode":"room","eye":[1,2,1.3],"look_at":[3,1,1.2]}),
        )
        .unwrap();
        assert!(
            s.view
                .camera_position()
                .distance(bevy::math::Vec3::new(1., 1.3, 2.))
                < 1e-5
        );
    });
}

#[test]
fn the_camera_follows_new_geometry_until_an_explicit_view_is_set() {
    test_session(|s| {
        edit(s, json!([{"op":"add_room","a":[0,0],"b":[4,4]}])).unwrap();
        let initial = call(s, "get_state", json!({})).unwrap()["project"]["camera"].clone();
        edit(s, json!([{"op":"add_room","a":[4,0],"b":[14,4]}])).unwrap();
        let expanded = call(s, "get_state", json!({})).unwrap()["project"]["camera"].clone();
        assert_ne!(initial, expanded);
        call(
            s,
            "set_view",
            json!({"eye":[3,2,1.4],"look_at":[1.2,0.9,1.1],"aspect":1.5}),
        )
        .unwrap();
        call(s, "save_view", json!({"name":"Reading corner"})).unwrap();
        let framed = call(s, "get_state", json!({})).unwrap()["project"]["camera"].clone();
        edit(s, json!([{"op":"add_room","a":[14,0],"b":[21,4]}])).unwrap();
        assert_eq!(
            call(s, "get_state", json!({})).unwrap()["project"]["camera"],
            framed
        );
        call(
            s,
            "set_view",
            json!({"mode":"house","orbit":[36,12],"zoom":1.2}),
        )
        .unwrap();
        assert!(call(s, "set_view", json!({"eye":[0,0,1.2]})).is_err());
        let restored = call(s, "set_view", json!({"saved":"Reading corner"})).unwrap();
        assert_eq!(restored["project"]["camera"], framed);
    });
}
