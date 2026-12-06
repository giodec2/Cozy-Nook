//! Bevy's typed cursor and button readers lose their ordering relative to each other.
//! Feed the desktop editor from the single ordered window-event stream instead.
use bevy::{
    prelude::*,
    window::{PrimaryWindow, RequestRedraw, WindowEvent},
};
use bevy_egui::{
    EguiContextSettings, PrimaryEguiContext,
    egui::{self, Event, Modifiers, PointerButton},
    helpers,
    input::{EguiContextPointerPosition, EguiInputEvent},
};
use std::collections::VecDeque;

#[derive(Default)]
pub(crate) struct DesktopInput {
    pending: VecDeque<Event>,
    cursor: egui::Pos2,
    keys: ButtonInput<KeyCode>,
}

impl DesktopInput {
    fn modifiers(&self) -> Modifiers {
        let any = |a, b| self.keys.pressed(a) || self.keys.pressed(b);
        let ctrl = any(KeyCode::ControlLeft, KeyCode::ControlRight);
        let mac_cmd = cfg!(target_os = "macos") && any(KeyCode::SuperLeft, KeyCode::SuperRight);
        Modifiers {
            alt: any(KeyCode::AltLeft, KeyCode::AltRight),
            ctrl,
            shift: any(KeyCode::ShiftLeft, KeyCode::ShiftRight),
            mac_cmd,
            command: if cfg!(target_os = "macos") {
                mac_cmd
            } else {
                ctrl
            },
        }
    }
    fn batch(&mut self) -> Vec<Event> {
        let mut events = Vec::new();
        // egui resolves drag state once per pass. Preserve a pass between motion and release,
        // even when an entire physical drag was received during a single slow render frame.
        while let Some(event) = self.pending.front() {
            if matches!(event, Event::PointerButton { pressed: false, .. })
                && events.iter().any(|e| matches!(e, Event::PointerMoved(_)))
            {
                break;
            }
            let edge = matches!(event, Event::PointerButton { .. });
            events.push(self.pending.pop_front().unwrap());
            if edge {
                if let (
                    Some(Event::PointerButton {
                        button: a,
                        pos: p,
                        pressed: true,
                        ..
                    }),
                    Some(Event::PointerButton {
                        button: b,
                        pos: q,
                        pressed: false,
                        ..
                    }),
                ) = (events.last(), self.pending.front())
                    && a == b
                    && p.distance(*q) < 1.
                {
                    events.push(self.pending.pop_front().unwrap());
                }
                break;
            }
        }
        events
    }
}

pub(crate) fn desktop_input(
    mut native: MessageReader<WindowEvent>,
    mut clipboard: ResMut<bevy_egui::EguiClipboard>,
    window: Single<Entity, With<PrimaryWindow>>,
    mut contexts: Query<
        (
            Entity,
            &EguiContextSettings,
            &mut EguiContextPointerPosition,
            &mut bevy_egui::EguiContext,
        ),
        With<PrimaryEguiContext>,
    >,
    mut state: Local<DesktopInput>,
    mut output: MessageWriter<EguiInputEvent>,
    mut redraw: MessageWriter<RequestRedraw>,
) {
    let Ok((context, settings, mut position, mut egui_context)) = contexts.single_mut() else {
        return;
    };
    for event in native.read() {
        let event = match event {
            WindowEvent::CursorMoved(e) if e.window == *window => {
                state.cursor = egui::pos2(
                    e.position.x / settings.scale_factor,
                    e.position.y / settings.scale_factor,
                );
                Event::PointerMoved(state.cursor)
            }
            WindowEvent::MouseButtonInput(e) if e.window == *window => {
                let button = match e.button {
                    MouseButton::Left => PointerButton::Primary,
                    MouseButton::Middle => PointerButton::Middle,
                    MouseButton::Right => PointerButton::Secondary,
                    MouseButton::Back => PointerButton::Extra1,
                    MouseButton::Forward => PointerButton::Extra2,
                    _ => continue,
                };
                Event::PointerButton {
                    pos: state.cursor,
                    button,
                    pressed: e.state.is_pressed(),
                    modifiers: state.modifiers(),
                }
            }
            WindowEvent::KeyboardInput(e) if e.window == *window => {
                if e.state.is_pressed() {
                    state.keys.press(e.key_code);
                } else {
                    state.keys.release(e.key_code);
                }
                let modifiers = state.modifiers();
                if e.state.is_pressed()
                    && !modifiers.mac_cmd
                    && (!modifiers.ctrl || modifiers.alt)
                    && let Some(text) = &e.text
                    && !text.chars().any(char::is_control)
                {
                    state.pending.push_back(Event::Text(text.to_string()));
                }
                let physical_key = helpers::bevy_to_egui_physical_key(&e.key_code);
                let Some(key) = helpers::bevy_to_egui_key(&e.logical_key).or(physical_key) else {
                    continue;
                };
                if modifiers.command
                    && e.state.is_pressed()
                    && crate::ui::editing_text(egui_context.get_mut())
                {
                    let edit = match key {
                        egui::Key::C => Some(Event::Copy),
                        egui::Key::X => Some(Event::Cut),
                        egui::Key::V => clipboard.get_text().map(Event::Paste),
                        _ => None,
                    };
                    if let Some(edit) = edit {
                        state.pending.push_back(edit);
                    }
                }
                Event::Key {
                    key,
                    physical_key,
                    pressed: e.state.is_pressed(),
                    repeat: e.repeat,
                    modifiers,
                }
            }
            WindowEvent::WindowFocused(e) if e.window == *window && !e.focused => {
                state.keys.reset_all();
                state.pending.clear();
                Event::PointerGone
            }
            _ => continue,
        };
        state.pending.push_back(event);
    }
    let batch = state.batch();
    for event in batch {
        if let Event::PointerMoved(p) = event {
            position.position = p;
        }
        output.write(EguiInputEvent { context, event });
    }
    if !state.pending.is_empty() {
        redraw.write(RequestRedraw);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fast_native_drag_has_distinct_press_move_and_release_passes() {
        let mut state = DesktopInput::default();
        let press = egui::pos2(10., 10.);
        let end = egui::pos2(80., 90.);
        let button = |point, down| Event::PointerButton {
            pos: point,
            button: PointerButton::Primary,
            pressed: down,
            modifiers: Modifiers::NONE,
        };
        state.pending.extend([
            Event::PointerMoved(press),
            button(press, true),
            Event::PointerMoved(end),
            button(end, false),
        ]);
        assert_eq!(
            state.batch(),
            [Event::PointerMoved(press), button(press, true)]
        );
        assert_eq!(state.batch(), [Event::PointerMoved(end)]);
        assert_eq!(state.batch(), [button(end, false)]);
    }
}
