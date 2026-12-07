#![cfg(target_os = "android")]
//! Android's touch layer. The phone has no mouse or keys: in the world the on-screen controls
//! (`horizon_client::touch::TouchControls`: the stick, jump, attack, use, sneak, inventory,
//! pause, the hotbar) drive the game through the virtual pad (`pad.injected`) and the look;
//! in a menu a finger is the pointer and a touch is a press of the left button.
use super::*;
use horizon_client::touch::TouchControls;
use horizon_client_input::gamepad::Button;
use winit::event::{Touch, TouchPhase};

/// A finger in a menu: a tap is a click; a vertical drag scrolls (the wheel); a horizontal
/// drag is a held press (sliders).
#[derive(Default, Clone, Copy, PartialEq)]
enum MenuMode {
    #[default]
    Undecided,
    Scroll,
    Press,
}
#[derive(Default)]
struct MenuTouch {
    start: [f64; 2],
    last_y: f64,
    carry: f64,
    mode: MenuMode,
}
/// A drag shorter than this many device pixels is still a tap.
const MENU_SLOP: f64 = 14.0;
/// Device pixels of drag per wheel line.
const MENU_LINE: f64 = 48.0;

pub(crate) struct TouchLayer {
    controls: TouchControls,
    menu_finger: Option<u64>,
    menu: MenuTouch,
    /// A world finger is down, so `touch_frame` feeds the pad.
    active: bool,
}

impl Default for TouchLayer {
    fn default() -> Self {
        let mut controls = TouchControls::default();
        // The game's cwd is the profile's game home (`game_launch`).
        controls.settings = horizon_client::touch::Settings::load();
        // Attack and use go where the crosshair is: the game aims there.
        controls.force_crosshair = true;
        Self {
            controls,
            menu_finger: None,
            menu: MenuTouch::default(),
            active: false,
        }
    }
}

impl Game<'_> {
    fn touch_in_world_now(&self) -> bool {
        self.screen == Screen::Playing && self.title.is_none()
    }

    pub(super) fn android_touch(
        &mut self,
        event_loop: &dyn EventLoopCtl,
        id: WindowId,
        origin: input_trace::InputOrigin,
        touch: Touch,
    ) {
        let Some(size) = self.window.as_ref().map(|w| w.inner_size()) else {
            return;
        };
        if self.touch_in_world_now() {
            if !self.captured {
                self.capture(true);
            }
            self.touch_in_world(&touch, [size.width, size.height]);
            return;
        }
        // A menu: the finger is the pointer. A tap is a click, a vertical drag scrolls.
        self.touch_release_world();
        let device_id = touch.device_id;
        let at = |position| WindowEvent::CursorMoved {
            device_id,
            position,
        };
        let button = |state| WindowEvent::MouseInput {
            device_id,
            state,
            button: MouseButton::Left,
        };
        let (x, y) = (touch.location.x, touch.location.y);
        match touch.phase {
            TouchPhase::Started => {
                if self.touch_layer.menu_finger.is_some() {
                    return;
                }
                self.touch_layer.menu_finger = Some(touch.id);
                self.touch_layer.menu = MenuTouch {
                    start: [x, y],
                    last_y: y,
                    carry: 0.0,
                    mode: MenuMode::Undecided,
                };
                self.handle_window_event_as(event_loop, id, at(touch.location), origin);
            }
            TouchPhase::Moved if self.touch_layer.menu_finger == Some(touch.id) => {
                let m = &mut self.touch_layer.menu;
                if m.mode == MenuMode::Undecided {
                    let (dx, dy) = (x - m.start[0], y - m.start[1]);
                    if dx.hypot(dy) < MENU_SLOP {
                        return;
                    }
                    if dy.abs() >= dx.abs() {
                        m.mode = MenuMode::Scroll;
                    } else {
                        m.mode = MenuMode::Press;
                        let start = winit::dpi::PhysicalPosition::new(m.start[0], m.start[1]);
                        self.handle_window_event_as(event_loop, id, at(start), origin);
                        self.handle_window_event_as(
                            event_loop,
                            id,
                            button(ElementState::Pressed),
                            origin,
                        );
                    }
                }
                let m = &mut self.touch_layer.menu;
                match m.mode {
                    MenuMode::Scroll => {
                        // Content follows the finger: dragging up scrolls down.
                        m.carry += y - m.last_y;
                        m.last_y = y;
                        let lines = (m.carry / MENU_LINE).trunc();
                        if lines != 0.0 {
                            m.carry -= lines * MENU_LINE;
                            let wheel = WindowEvent::MouseWheel {
                                device_id,
                                delta: winit::event::MouseScrollDelta::LineDelta(
                                    0.0,
                                    lines as f32,
                                ),
                                phase: TouchPhase::Moved,
                            };
                            self.handle_window_event_as(event_loop, id, wheel, origin);
                        }
                    }
                    _ => {
                        self.handle_window_event_as(event_loop, id, at(touch.location), origin);
                    }
                }
            }
            TouchPhase::Ended | TouchPhase::Cancelled
                if self.touch_layer.menu_finger == Some(touch.id) =>
            {
                self.touch_layer.menu_finger = None;
                let cancelled = touch.phase == TouchPhase::Cancelled;
                match self.touch_layer.menu.mode {
                    MenuMode::Undecided if !cancelled => {
                        self.handle_window_event_as(event_loop, id, at(touch.location), origin);
                        self.handle_window_event_as(
                            event_loop,
                            id,
                            button(ElementState::Pressed),
                            origin,
                        );
                        self.handle_window_event_as(
                            event_loop,
                            id,
                            button(ElementState::Released),
                            origin,
                        );
                    }
                    MenuMode::Press => {
                        self.handle_window_event_as(
                            event_loop,
                            id,
                            button(ElementState::Released),
                            origin,
                        );
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }

    fn touch_in_world(&mut self, touch: &Touch, [w, h]: [u32; 2]) {
        let started = touch.phase == TouchPhase::Started;
        let ended = matches!(touch.phase, TouchPhase::Ended | TouchPhase::Cancelled);
        let frac = [
            touch.location.x as f32 / w.max(1) as f32,
            touch.location.y as f32 / h.max(1) as f32,
        ];
        let zoom = self.zoom_turn_scale() as f32;
        let layer = &mut self.touch_layer;
        layer.controls.viewport(w, h);
        if started {
            // A tap on the hotbar picks the slot, as a click on it would.
            let batch = HudBatch::new([w, h], self.settings.gui_scale_inputs());
            let point = [
                touch.location.x as f32 / batch.scale,
                touch.location.y as f32 / batch.scale,
            ];
            if let Some(slot) =
                horizon_client::touch::hotbar_slot(batch.width, batch.height, point)
                && !layer.controls.control_at_point(frac)
            {
                layer.controls.ignore(touch.id);
                self.selected = slot;
                return;
            }
        }
        if layer.controls.consume_ignored(touch.id, ended) {
            return;
        }
        layer.active = true;
        let raw = layer.controls.update(touch.id, frac, started, ended);
        let delta = horizon_client::touch::camera_delta_with_mouse(
            raw,
            w,
            h,
            &layer.controls.settings,
            self.settings.sensitivity as f32,
            self.settings.invert_x,
            self.settings.invert_y,
            zoom,
        );
        if delta[0] != 0.0 || delta[1] != 0.0 {
            self.turn_player(f64::from(delta[0]) / 0.15, f64::from(delta[1]) / 0.15);
            self.last_input = Instant::now();
        }
        let c = &mut self.touch_layer.controls;
        if std::mem::take(&mut c.settings_requested) || std::mem::take(&mut c.chat_requested) {
            self.pad.inject_touch_tap(Button::Start);
        }
        c.debug_requested = false;
        c.perspective_requested = false;
    }

    /// Once per frame: the controls' held state is the virtual pad's.
    pub(super) fn touch_frame(&mut self) {
        if !self.touch_in_world_now() {
            self.touch_release_world();
            return;
        }
        if !self.touch_layer.active {
            return;
        }
        let c = &mut self.touch_layer.controls;
        c.in_menu = false;
        c.vertical_movement = self.player.as_ref().is_some_and(|p| p.flying);
        let mut state = c.poll_state();
        if let Some(use_item) = c.take_tap() {
            let button = if use_item {
                Button::LeftTrigger
            } else {
                Button::RightTrigger
            };
            self.pad.inject_touch_tap(button);
            match button {
                Button::LeftTrigger => state.triggers[0] = 1.0,
                _ => state.triggers[1] = 1.0,
            }
        }
        self.touch_layer.active = state != Default::default() || c.has_fingers();
        self.pad.inject_state(state);
    }

    /// The controls over the HUD, while playing.
    pub(super) fn draw_touch_controls(&self, batch: &mut HudBatch) {
        if self.touch_in_world_now() && !self.ui.hide_gui {
            self.touch_layer.controls.draw(batch, &self.gui.atlas);
        }
    }

    fn touch_release_world(&mut self) {
        if self.touch_layer.active {
            self.touch_layer.controls.clear();
            self.touch_layer.active = false;
            self.pad.inject_state(Default::default());
        }
    }
}
