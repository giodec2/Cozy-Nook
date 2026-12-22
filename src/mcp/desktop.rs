//! An opt-in local socket, never a public HTTP port. Only the editor thread edits the document.
use super::{
    server::{Pending, enqueue},
    *,
};
use crate::storage;
use bevy_egui::egui;
use interprocess::local_socket::{
    GenericNamespaced, ListenerOptions,
    tokio::{Stream, prelude::*},
};
use sha2::{Digest, Sha256};
use std::{fs, io, path::PathBuf, time::Duration};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    sync::{mpsc, oneshot},
    time::timeout,
};

const SESSION: &str = "mcp.session";
const NOT_CONNECTED: &str = "Open Cozy Nook and enable AI connection on Projects or in File → AI connection. Then retry get_state.";
const MAX_REQUEST: usize = 512 * 1024;
const MAX_REPLY: usize = 12 * 1024 * 1024;

#[derive(Default)]
pub(crate) struct Desktop {
    pub show: bool,
    pub read_only: bool,
    json_tab: bool,
    copied: bool,
    pub capture: Option<super::output::Capture>,
    pub(super) export: Option<super::output::ExportReply>,
    connection: Option<Connection>,
    pub(super) message: Option<(String, bool)>,
}

struct Connection {
    inbox: mpsc::Receiver<Pending>,
    path: PathBuf,
    _lock: fs::File,
    _stop: oneshot::Sender<()>,
}

impl Drop for Connection {
    fn drop(&mut self) {
        self.inbox.close();
        let _ = fs::remove_file(&self.path);
    }
}

fn endpoint(secret: &[u8; 32]) -> String {
    format!("cozy-nook-{:x}", Sha256::digest(secret))
}

#[cfg(unix)]
fn check_peer(stream: &Stream) -> io::Result<()> {
    if stream.peer_creds()?.euid() != Some(rustix::process::geteuid().as_raw()) {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    Ok(())
}

fn read_session(path: &std::path::Path) -> Result<[u8; 32], String> {
    let mut options = fs::File::options();
    options.read(true);
    #[cfg(unix)]
    {
        use rustix::fs::OFlags;
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags((OFlags::NOFOLLOW | OFlags::NONBLOCK).bits() as i32);
    }
    let mut file = options.open(path).map_err(|_| NOT_CONNECTED)?;
    let meta = file.metadata().map_err(|_| NOT_CONNECTED)?;
    if !meta.is_file() || meta.len() != 32 {
        return Err(NOT_CONNECTED.into());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if meta.uid() != rustix::process::geteuid().as_raw() || meta.mode() & 0o077 != 0 {
            return Err(
                "The MCP session file must be private. Disable and re-enable AI connection.".into(),
            );
        }
    }
    let mut secret = [0; 32];
    std::io::Read::read_exact(&mut file, &mut secret).map_err(|_| NOT_CONNECTED)?;
    Ok(secret)
}

async fn read_frame(stream: &mut Stream, limit: usize) -> io::Result<Vec<u8>> {
    let len = stream.read_u32().await? as usize;
    if len > limit {
        return Err(io::Error::other(
            "MCP message too large. Request a smaller page.",
        ));
    }
    let mut buffer = vec![0; len];
    stream.read_exact(&mut buffer).await?;
    Ok(buffer)
}

async fn write_frame(stream: &mut Stream, data: &[u8]) -> io::Result<()> {
    stream.write_u32(data.len() as u32).await?;
    stream.write_all(data).await?;
    stream.flush().await
}

async fn handle(
    mut stream: Stream,
    secret: &[u8; 32],
    tx: &mpsc::Sender<Pending>,
    ctx: &egui::Context,
) -> io::Result<()> {
    #[cfg(unix)]
    check_peer(&stream)?;
    let mut token = [0; 32];
    timeout(Duration::from_secs(3), stream.read_exact(&mut token)).await??;
    if &token != secret {
        return Ok(());
    }
    let request = serde_json::from_slice(&read_frame(&mut stream, MAX_REQUEST).await?)?;
    // A disconnected proxy must not leave a queued edit waiting behind a dialog.
    let result = tokio::select! {
        result = enqueue(tx, request, Some(ctx)) => result,
        _ = stream.read_u8() => return Ok(()),
    };
    write_frame(&mut stream, &serde_json::to_vec(&result)?).await
}

impl Connection {
    fn start(ctx: egui::Context) -> Result<Self, String> {
        let root = storage::app_data_dir()?;
        let path = root.join(SESSION);
        fs::create_dir_all(&root).map_err(|e| e.to_string())?;
        let lock = fs::File::options()
            .write(true)
            .create(true)
            .truncate(false)
            .open(root.join("mcp.lock"))
            .map_err(|e| e.to_string())?;
        lock.try_lock()
            .map_err(|_| "Another Cozy Nook window already has MCP enabled.")?;
        let mut secret = [0; 32];
        getrandom::fill(&mut secret).map_err(|e| e.to_string())?;
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|e| e.to_string())?;
        let listener = {
            let _guard = runtime.enter();
            let name = endpoint(&secret)
                .to_ns_name::<GenericNamespaced>()
                .map_err(|e| e.to_string())?;
            ListenerOptions::new()
                .name(name)
                .create_tokio()
                .map_err(|e| e.to_string())?
        };
        let (tx, inbox) = mpsc::channel(16);
        let (stop, mut shutdown) = oneshot::channel();
        std::thread::Builder::new().name("cozy-mcp".into()).spawn(move || {
            runtime.block_on(async move {
                let mut connections = tokio::task::JoinSet::new();
                loop {
                    tokio::select! {
                        _ = &mut shutdown => break,
                        Some(_) = connections.join_next(), if !connections.is_empty() => (),
                        socket = listener.accept(), if connections.len() < 16 => {
                            let Ok(stream) = socket else { break; };
                            let (tx, ctx) = (tx.clone(),ctx.clone());
                            connections.spawn(async move {
                                let _ = timeout(Duration::from_secs(60), handle(stream,&secret,&tx,&ctx)).await;
                            });
                        }
                    }
                }
            });
        }).map_err(|e|e.to_string())?;
        // Use the same private, atomic temp-file replacement as project storage.
        storage::atomic_write(&root, &path, &secret)?;
        Ok(Self {
            inbox,
            path,
            _lock: lock,
            _stop: stop,
        })
    }
}

pub(super) async fn forward(request: Request) -> Reply {
    let path = storage::app_data_dir()?.join(SESSION);
    let secret = read_session(&path)?;
    let bytes = serde_json::to_vec(&request).map_err(|e| e.to_string())?;
    if bytes.len() > MAX_REQUEST {
        return Err("Use a smaller batch (maximum 512 KiB).".into());
    }
    timeout(Duration::from_secs(61), async {
        let name = endpoint(&secret)
            .to_ns_name::<GenericNamespaced>()
            .map_err(|e| e.to_string())?;
        let mut stream = Stream::connect(name).await.map_err(|_| NOT_CONNECTED)?;
        #[cfg(unix)]
        check_peer(&stream).map_err(|_| NOT_CONNECTED)?;
        stream.write_all(&secret).await.map_err(|_| NOT_CONNECTED)?;
        write_frame(&mut stream, &bytes)
            .await
            .map_err(|e| e.to_string())?;
        let data = read_frame(&mut stream, MAX_REPLY).await.map_err(|e| {
            format!("Lost the editor reply ({e}). Check get_state before retrying.")
        })?;
        serde_json::from_slice::<Reply>(&data).map_err(|e| e.to_string())?
    })
    .await
    .map_err(|_| "Editor timeout. Check get_state before retrying.")?
}

#[cfg(all(test, unix))]
#[test]
fn desktop_session_requires_an_intact_private_file() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(SESSION);
    let link = dir.path().join("link");
    storage::atomic_write(dir.path(), &path, &[42; 32]).unwrap();
    assert_eq!(read_session(&path).unwrap(), [42; 32]);
    symlink(&path, &link).unwrap();
    assert!(read_session(&link).is_err());
    fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
    assert!(read_session(&path).is_err());
    storage::atomic_write(dir.path(), &path, &[42; 33]).unwrap();
    assert!(read_session(&path).is_err());
}

pub(crate) fn poll(
    mut editor: bevy::prelude::ResMut<Editor>,
    catalog: bevy::prelude::Res<Catalog>,
    mut view: bevy::prelude::ResMut<SceneViewport>,
    mut photo: bevy::prelude::ResMut<PhotoJob>,
    libraries: bevy::prelude::Res<LibraryBrowser>,
    mut redraw: bevy::prelude::MessageWriter<bevy::window::RequestRedraw>,
) {
    if let Some(request) = &editor.mcp.capture {
        if request.expired() {
            if let Some(request) = editor.mcp.capture.take() {
                request.unavailable();
            }
        } else {
            redraw.write(bevy::window::RequestRedraw);
        }
        return;
    }
    if !editor.mcp.enabled() {
        return;
    }
    let Some(connection) = &mut editor.mcp.connection else {
        return;
    };
    let pending = match connection.inbox.try_recv() {
        Ok(p) => p,
        Err(mpsc::error::TryRecvError::Empty) => return,
        Err(mpsc::error::TryRecvError::Disconnected) => {
            editor.mcp.connection = None;
            editor.notify("AI connection stopped. Re-enable it to reconnect.", true);
            return;
        }
    };
    if pending.result.is_closed() {
        return;
    }
    Session {
        editor: &mut editor,
        catalog: &catalog,
        view: &mut view,
        photo: &mut photo,
        libraries: &libraries,
        headless: false,
    }
    .respond(pending);
    redraw.write(bevy::window::RequestRedraw);
}

impl Desktop {
    pub fn enabled(&self) -> bool {
        self.connection.is_some()
    }

    pub fn button(&mut self, ui: &mut egui::Ui) {
        use crate::ui::{ACCENT, TINT};
        let button = if self.enabled() {
            egui::Button::new(
                egui::RichText::new(if self.read_only {
                    "MCP · Read only"
                } else {
                    "MCP on"
                })
                .strong()
                .color(ACCENT),
            )
            .fill(TINT)
        } else {
            egui::Button::new("AI connection")
        };
        if ui
            .add(button)
            .on_hover_text("Connect a local MCP client to Cozy Nook")
            .clicked()
        {
            self.show = true;
        }
    }

    pub fn dialog(&mut self, ctx: &egui::Context) {
        use crate::ui::{ACCENT, ERROR, MUTED, WHITE, serif};
        use egui::{Align, Button, FontId, Layout, RichText, vec2};
        if !self.show {
            return;
        }
        let panel = egui::Frame::window(&ctx.style())
            .fill(WHITE)
            .inner_margin(18);
        let modal = egui::Modal::new(egui::Id::new("mcp-access")).frame(panel).show(ctx, |ui| {
            ui.set_width(436.);
            ui.horizontal(|ui| {
                ui.label(RichText::new("AI connection").font(FontId::new(30., serif())));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.button("Done").clicked() {
                        self.show = false;
                    }
                });
            });
            ui.add_space(4.);
            ui.label("Use a trusted MCP client on this computer. It can read the open plan, project list, catalogue and previews.");
            ui.horizontal(|ui| {
                let active = self.enabled();
                let text = if active { "Enabled for this session" } else { "Off" };
                let color = if active { ACCENT } else { MUTED };
                let (dot, _) = ui.allocate_exact_size(vec2(10., 10.), egui::Sense::hover());
                ui.painter().circle_filled(dot.center(), 4., color);
                ui.label(RichText::new(text).strong().color(color));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let button = if active {
                        Button::new(RichText::new("Disconnect").color(ERROR))
                    } else {
                        Button::new(RichText::new("Enable MCP").strong().color(WHITE)).fill(ACCENT)
                    };
                    if ui.add(button.min_size(vec2(126., 34.))).clicked() {
                        self.toggle(ctx);
                    }
                });
            });
            ui.horizontal(|ui| {
                ui.label("Access");
                ui.selectable_value(&mut self.read_only, false, "Edit, save & render");
                ui.selectable_value(&mut self.read_only, true, "Read only");
            });
            if let Some((note, error)) = &self.message {
                ui.label(RichText::new(note).size(12.).color(if *error { ERROR } else { ACCENT }));
            } else if self.enabled() {
                ui.label(RichText::new("Waiting for the first request").size(12.).color(MUTED));
            }
            ui.add_space(6.);
            ui.separator();
            self.setup(ui);
            ui.add_space(4.);
            let notice = "Access ends when you disconnect or quit. Your client may send the information it reads to its AI provider.";
            ui.label(RichText::new(notice).size(12.).color(MUTED));
        });
        if modal.should_close() {
            self.show = false;
        }
        if !self.show {
            self.copied = false;
        }
    }

    fn toggle(&mut self, ctx: &egui::Context) {
        self.message = None;
        if self.enabled() {
            self.connection = None;
            self.capture = None;
        } else {
            match Connection::start(ctx.clone()) {
                Ok(c) => self.connection = Some(c),
                Err(e) => self.message = Some((e, true)),
            }
        }
    }

    fn setup(&mut self, ui: &mut egui::Ui) {
        use crate::ui::{ACCENT, TINT};
        use egui::{Button, RichText};
        ui.horizontal(|ui| {
            ui.label(RichText::new("One-time setup").strong());
            let previous = self.json_tab;
            ui.selectable_value(&mut self.json_tab, false, "Codex");
            ui.selectable_value(&mut self.json_tab, true, "Other clients");
            if self.json_tab != previous {
                self.copied = false;
            }
        });
        let Ok(exe) = std::env::current_exe() else {
            ui.label("Add the Cozy Nook executable to your client with the --mcp argument.");
            return;
        };
        let path = exe.to_string_lossy();
        let (button, config) = if self.json_tab {
            ui.label("Add this stdio server to your MCP client and restart it. Ask your assistant to call get_state.");
            let data = json!({"mcpServers":{"cozy-nook":{"command":path,"args":["--mcp"]}}});
            (
                "Copy MCP JSON",
                serde_json::to_string_pretty(&data).unwrap(),
            )
        } else {
            ui.label("Add this section to your Codex config.toml, then restart Codex. Ask it to call get_state in Cozy Nook.");
            (
                "Copy Codex config",
                format!(
                    "[mcp_servers.cozy-nook]\ncommand = {}\nargs = [\"--mcp\"]",
                    json!(path)
                ),
            )
        };
        egui::Frame::new()
            .fill(TINT)
            .corner_radius(8)
            .inner_margin(10)
            .show(ui, |ui| {
                ui.set_width(416.);
                egui::ScrollArea::vertical()
                    .max_height(144.)
                    .show(ui, |ui| {
                        ui.add(
                            egui::Label::new(RichText::new(&config).monospace().size(12.)).wrap(),
                        );
                    });
            });
        if ui
            .add(
                Button::new(
                    RichText::new(if self.copied { "Copied" } else { button })
                        .strong()
                        .color(ACCENT),
                )
                .min_size(egui::vec2(152., 30.)),
            )
            .clicked()
        {
            ui.ctx().copy_text(config);
            self.copied = true;
        }
    }
}
