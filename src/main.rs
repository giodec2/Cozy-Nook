mod catalog;
mod catalog_menu;
mod editing;
mod editor;
mod finishes;
mod gizmo;
mod glb;
mod input;
mod library_browser;
mod model;
mod packages;
mod paint_ui;
mod photo;
mod picking;
mod plan;
mod pose;
mod scene;
mod surface_render;
mod taxonomy;
mod top_view;
mod ui;

use bevy::{
    prelude::*,
    window::{WindowCloseRequested, WindowPlugin},
    winit::WinitSettings,
};
use bevy_egui::{EguiGlobalSettings, EguiPlugin, EguiPrimaryContextPass, PrimaryEguiContext};

use editor::{Action, Editor};

fn main() {
    let catalog = catalog::Catalog::default();
    let mut editor = Editor::new(catalog.example());
    if let Some(path) = std::env::args_os().nth(1).map(std::path::PathBuf::from) {
        match model::Project::load(&path) {
            Ok(project) => editor.open_document(project, Some(path)),
            Err(error) => editor.notify(error, true),
        }
    }
    App::new()
        .insert_resource(WinitSettings {
            focused_mode: bevy::winit::UpdateMode::reactive(std::time::Duration::from_millis(100)),
            unfocused_mode: bevy::winit::UpdateMode::reactive_low_power(
                std::time::Duration::from_millis(350),
            ),
        })
        .insert_resource(editor)
        .insert_resource(catalog)
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "Cozy Nook — Floor planner".into(),
                resolution: (1440, 920).into(),
                resize_constraints: bevy::window::WindowResizeConstraints {
                    min_width: 960.0,
                    min_height: 620.0,
                    ..default()
                },
                ..default()
            }),
            close_when_requested: false,
            ..default()
        }))
        .add_plugins(EguiPlugin::default())
        .insert_resource(EguiGlobalSettings {
            auto_create_primary_context: false,
            input_system_settings: bevy_egui::EguiInputSystemSettings {
                run_write_window_pointer_moved_messages_system: false,
                run_write_pointer_button_messages_system: false,
                run_write_keyboard_input_messages_system: false,
                ..default()
            },
            ..default()
        })
        .add_systems(
            PreUpdate,
            input::desktop_input.in_set(bevy_egui::EguiInputSet::ReadBevyMessages),
        )
        .add_systems(Startup, |mut commands: Commands| {
            commands.spawn((Camera2d, PrimaryEguiContext));
        })
        .add_plugins(scene::ScenePlugin)
        .init_resource::<photo::PhotoJob>()
        .init_resource::<library_browser::LibraryBrowser>()
        .add_systems(Last, photo::update)
        .add_systems(EguiPrimaryContextPass, ui::draw)
        .add_systems(Update, handle_window_close)
        .run();
}

fn handle_window_close(
    mut requests: MessageReader<WindowCloseRequested>,
    mut editor: ResMut<Editor>,
    mut exit: MessageWriter<AppExit>,
) {
    if requests.read().next().is_some() && editor.confirm.is_none() {
        editor.request(Action::Quit);
    }
    if editor.quit {
        exit.write(AppExit::Success);
    }
}
