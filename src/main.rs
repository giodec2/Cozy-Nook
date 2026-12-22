mod alignment;
mod blueprint;
mod building;
mod bundle;
mod catalog;
mod catalog_menu;
mod editing;
mod editor;
mod finishes;
mod gallery;
mod gizmo;
mod glb;
mod home;
mod input;
mod levels_ui;
mod library_browser;
mod lighting;
mod mcp;
mod model;
mod openings;
mod packages;
mod paint_ui;
mod photo;
mod picking;
mod plan;
mod planting;
mod pose;
mod print;
mod recovery;
mod roof;
mod samples;
mod scene;
mod site;
mod storage;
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

use editor::{Action, Editor, Screen};

static APP_ICON: std::sync::LazyLock<image::RgbaImage> = std::sync::LazyLock::new(|| {
    image::load_from_memory(include_bytes!("../docs/images/icon.png"))
        .expect("bundled Reading Nook icon")
        .into_rgba8()
});

fn main() {
    if let Some(flag) = std::env::args_os().nth(1)
        && (flag == "--mcp" || flag == "--mcp-headless")
    {
        if let Err(error) = mcp::serve(flag == "--mcp-headless") {
            eprintln!("Cozy Nook MCP: {error}");
            std::process::exit(1);
        }
        return;
    }
    let catalog = catalog::Catalog::default();
    let mut editor = Editor::new(catalog.example());
    if let Some(path) = std::env::args_os().nth(1).map(std::path::PathBuf::from) {
        let is_bundle = path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("nookbundle") || e.eq_ignore_ascii_case("zip"));
        if is_bundle {
            editor.screen = Screen::Home;
            editor.open_external_path(&path);
        } else {
            match model::Project::load(&path) {
                Ok(project) => {
                    editor.open_document(project, Some(path));
                    editor.screen = Screen::Editor;
                }
                Err(error) => {
                    editor.screen = Screen::Home;
                    editor.notify(error, true);
                }
            }
        }
    } else {
        editor.screen = Screen::Home;
    }
    App::new()
        .insert_resource(WinitSettings {
            focused_mode: bevy::winit::UpdateMode::reactive_low_power(
                std::time::Duration::from_millis(250),
            ),
            unfocused_mode: bevy::winit::UpdateMode::reactive_low_power(
                std::time::Duration::from_millis(750),
            ),
        })
        .insert_resource(editor)
        .insert_resource(catalog)
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "Cozy Nook — Floor planner".into(),
                name: Some("cozy-nook".into()),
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
        // Apply MCP actions before the scene synchronises and photo snapshots are taken.
        .add_systems(PreUpdate, mcp::poll)
        .add_systems(Startup, (setup_desktop, set_window_icon))
        .add_plugins(scene::ScenePlugin)
        .init_resource::<photo::PhotoJob>()
        .init_resource::<library_browser::LibraryBrowser>()
        .init_resource::<home::HomeState>()
        .add_systems(Last, photo::update)
        .add_systems(EguiPrimaryContextPass, ui::draw)
        .add_systems(Update, handle_window_close)
        .run();
}

fn set_window_icon(
    _main_thread: bevy::ecs::system::NonSendMarker,
    primary: Single<Entity, With<bevy::window::PrimaryWindow>>,
) {
    bevy::winit::WINIT_WINDOWS.with_borrow(|windows| {
        if let Some(window) = windows.get_window(*primary) {
            let icon = image::imageops::thumbnail(&*APP_ICON, 128, 128);
            window.set_window_icon(winit::window::Icon::from_rgba(icon.into_raw(), 128, 128).ok());
        }
    });
}

fn setup_desktop(
    mut commands: Commands,
    adapter: Res<bevy::render::renderer::RenderAdapterInfo>,
    monitors: Query<&bevy::window::Monitor>,
    mut window: Single<&mut Window, With<bevy::window::PrimaryWindow>>,
) {
    // Virtual X11 displays may deliver only one vblank per second, even with
    // hardware Vulkan. Keep regular monitor vsync on physical displays.
    let remote = !monitors.is_empty()
        && monitors
            .iter()
            .all(|m| m.name.as_deref().is_some_and(|n| n.starts_with("VNC-")));
    if remote || adapter.device_type == wgpu_types::DeviceType::Cpu {
        window.present_mode = bevy::window::PresentMode::AutoNoVsync;
    }
    // egui antialiases its own geometry. The separate 3D camera still uses MSAA.
    commands.spawn((Camera2d, Msaa::Off, PrimaryEguiContext));
}

fn handle_window_close(
    mut requests: MessageReader<WindowCloseRequested>,
    mut editor: ResMut<Editor>,
    mut exit: MessageWriter<AppExit>,
) {
    if requests.read().next().is_some() && editor.confirm.is_none() {
        if let Some(job) = &editor.bundle {
            // Let the worker discard staged files before the window can close.
            job.cancel();
            editor.close_after_bundle = true;
        } else {
            editor.request(Action::Quit);
        }
    }
    if editor.quit {
        exit.write(AppExit::Success);
    }
}
