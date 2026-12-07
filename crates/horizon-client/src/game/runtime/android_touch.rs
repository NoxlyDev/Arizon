#![cfg(target_os = "android")]
//! Android's touch layer. The phone has no mouse or keys: in the world the on-screen controls
//! (`horizon_client::touch::TouchControls`: the stick, jump, attack, use, sneak, inventory,
//! pause, the hotbar) drive the game through the virtual pad (`pad.injected`) and the look;
//! in a menu a finger is the pointer and a touch is a press of the left button.
use super::*;
use horizon_client::touch::TouchControls;
use horizon_client::touch_ui::{InGameMenuAction, TouchUi};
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
    ui: TouchUi,
    editor_open: bool,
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
            ui: TouchUi::default(),
            editor_open: false,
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
        if self.touch_floating_menu(&touch, size.width, size.height) {
            return;
        }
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

    /// The draggable "..." button and the control hub it opens. True when it took the touch.
    fn touch_floating_menu(&mut self, touch: &Touch, w: u32, h: u32) -> bool {
        let l = &mut self.touch_layer;
        if l.controls.editor.is_some() || l.controls.owns_pointer(touch.id) {
            return false;
        }
        let mut b = HudBatch::new([w, h], self.settings.gui_scale_inputs());
        let p = [
            touch.location.x as f32 / b.scale,
            touch.location.y as f32 / b.scale,
        ];
        let Some(action) = l.ui.floating_menu_touch(
            &mut b,
            &self.gui.atlas,
            touch.id,
            touch.phase,
            p,
            &mut l.controls.settings,
        ) else {
            return false;
        };
        l.controls.clear();
        l.controls.ignore(touch.id);
        if touch.phase == TouchPhase::Started {
            self.audio.play_button_click();
        }
        self.touch_menu_action(action);
        true
    }

    fn touch_menu_action(&mut self, action: InGameMenuAction) {
        match action {
                InGameMenuAction::Close => {}
                InGameMenuAction::OpenControlEditor => {
                    self.touch_layer.controls.open_editor();
                }
                InGameMenuAction::SetControlStyle(style) => {
                    self.touch_release_world();
                    self.touch_layer.ui.goy_in_game_mouse = false;
                    self.touch_layer.controls.clear();
                    self.touch_layer.controls.settings
                        .switch_control_system(std::path::Path::new("."), style);
                    self.touch_layer.ui.goy_mode =
                        style == horizon_client::touch::ControlStyle::GoyControl;
                    self.touch_layer.ui.refresh_presets_cache(style);
                }
                InGameMenuAction::SelectPreset(preset_id) => {
                    let cur_style = self.touch_layer.controls.settings.control_style;
                    self.touch_layer.controls.settings.select_preset(
                        std::path::Path::new("."),
                        cur_style,
                        &preset_id,
                    );
                    self.touch_layer.ui.refresh_presets_cache(cur_style);
                }
                InGameMenuAction::CopyPreset {
                    source_id,
                    name,
                    description,
                } => {
                    let cur_style = self.touch_layer.controls.settings.control_style;
                    if let Ok(meta) = horizon_client::touch::Settings::copy_or_replace_preset_by_name(
                        std::path::Path::new("."),
                        cur_style,
                        &source_id,
                        &name,
                        &description,
                    ) {
                        self.touch_layer.controls.settings.select_preset(
                            std::path::Path::new("."),
                            cur_style,
                            &meta.id,
                        );
                        self.touch_layer.ui.refresh_presets_cache(cur_style);
                    }
                }
                InGameMenuAction::UpdatePresetMeta {
                    id: preset_id,
                    name,
                    description,
                } => {
                    let cur_style = self.touch_layer.controls.settings.control_style;
                    let _ = self.touch_layer.controls.settings.update_preset_meta(
                        std::path::Path::new("."),
                        cur_style,
                        &preset_id,
                        &name,
                        &description,
                    );
                    self.touch_layer.ui.refresh_presets_cache(cur_style);
                }
                InGameMenuAction::ApplyPreset(name) => {
                    self.touch_layer.controls.settings.apply_preset(name);
                    let _ = self.touch_layer.controls.settings.save();
                }
                InGameMenuAction::LoadSavedProfile(idx) => {
                    let saved =
                        horizon_client::touch::Settings::list_profiles(std::path::Path::new("."));
                    if let Some(name) = saved.get(idx) {
                        self.touch_layer.controls.settings = horizon_client::touch::Settings::load_profile(
                            std::path::Path::new("."),
                            name,
                        );
                    }
                }
                InGameMenuAction::PresetVisibilityAll => {
                    self.touch_layer.controls.settings.apply_visibility_preset_all();
                    let _ = self.touch_layer.controls.settings.save();
                }
                InGameMenuAction::CycleMovementMode => {
                    use horizon_client::touch::Mode;
                    self.touch_layer.controls.settings.mode = match self.touch_layer.controls.settings.mode {
                        Mode::Dpad => Mode::Crosshair,
                        Mode::Crosshair => Mode::Tap,
                        Mode::Tap => Mode::Dpad,
                    };
                    if self.touch_layer.controls.settings.mode != Mode::Crosshair {
                        self.touch_layer.controls.settings.split_controls = false;
                    }
                    let _ = self.touch_layer.controls.settings.save();
                }
                InGameMenuAction::CycleJoystickArea => {
                    self.touch_layer.controls.settings.joystick_style.move_area =
                        self.touch_layer.controls.settings.joystick_style.move_area.next();
                    let _ = self.touch_layer.controls.settings.save();
                }
                InGameMenuAction::ToggleSplitTouch => {
                    self.touch_layer.controls.settings.toggle_split_touch();
                    let _ = self.touch_layer.controls.settings.save();
                }
                InGameMenuAction::ToggleInvertY => {
                    let next = !self.touch_layer.controls.settings.invert_y;
                    self.touch_layer.controls.settings.invert_y = next;
                    self.settings.invert_y = next;
                    let _ = self.touch_layer.controls.settings.save();
                }
                InGameMenuAction::ToggleLeftHanded => {
                    self.touch_layer.controls.settings.left_handed = !self.touch_layer.controls.settings.left_handed;
                    let _ = self.touch_layer.controls.settings.save();
                }
                InGameMenuAction::ToggleSprintMode => {
                    let next = !self.touch_layer.controls.settings.sprint_toggle;
                    self.touch_layer.controls.settings.sprint_toggle = next;
                    self.touch_layer.controls.settings.toggle_sprint = next;
                    self.settings.toggle_sprint = next;
                    let _ = self.touch_layer.controls.settings.save();
                }
                InGameMenuAction::ToggleInventoryControls => {
                    self.touch_layer.controls.settings.inventory_controls =
                        !self.touch_layer.controls.settings.inventory_controls;
                    let _ = self.touch_layer.controls.settings.save();
                }
                InGameMenuAction::ToggleVibrate => {
                    let next = !self.touch_layer.controls.settings.vibrate;
                    self.touch_layer.controls.settings.vibrate = next;
                    let _ = self.touch_layer.controls.settings.save();
                    if next {
                    } else {
                        
                    }
                }
                InGameMenuAction::ToggleAutoJump => {
                    let next = !self.touch_layer.controls.settings.auto_jump;
                    self.touch_layer.controls.settings.auto_jump = next;
                    self.settings.auto_jump = next;
                    if let Some(player) = &mut self.player {
                        player.auto_jump_enabled = next;
                    }
                    let _ = self.touch_layer.controls.settings.save();
                }
                InGameMenuAction::ToggleGyro => {
                    self.touch_layer.controls.settings.gyroscope = !self.touch_layer.controls.settings.gyroscope;
                    let _ = self.touch_layer.controls.settings.save();
                }
                InGameMenuAction::ToggleVirtualMouse => {
                    let next = !self.touch_layer.controls.settings.virtual_mouse_enabled;
                    self.touch_layer.controls.settings.virtual_mouse_enabled = next;
                    self.touch_layer.ui.pointer_off = !next;
                    if !next {
                        self.touch_layer.ui.goy_in_game_mouse = false;
                    }
                    let _ = self.touch_layer.controls.settings.save();
                }
                InGameMenuAction::SetVirtualMouseSpeed(spd) => {
                    self.touch_layer.controls.settings.virtual_mouse_sensitivity = spd.clamp(0.25, 3.00);
                    let _ = self.touch_layer.controls.settings.save();
                }
                InGameMenuAction::StepVirtualMouseSpeed(dir) => {
                    self.touch_layer.controls.settings.virtual_mouse_sensitivity =
                        (self.touch_layer.controls.settings.virtual_mouse_sensitivity + dir as f32 * 0.25)
                            .clamp(0.25, 3.00);
                    let _ = self.touch_layer.controls.settings.save();
                }
                InGameMenuAction::SetVirtualMousePointerSize(scale) => {
                    self.touch_layer.controls.settings.virtual_mouse_pointer_scale = scale.clamp(0.5, 2.0);
                    let _ = self.touch_layer.controls.settings.save();
                }
                InGameMenuAction::SetGyroSensitivity(val) => {
                    self.touch_layer.controls.settings.gyro_sensitivity = val.clamp(0.10, 3.00);
                    let _ = self.touch_layer.controls.settings.save();
                }
                InGameMenuAction::StepGyroSensitivity(dir) => {
                    self.touch_layer.controls.settings.gyro_sensitivity =
                        (self.touch_layer.controls.settings.gyro_sensitivity + dir as f32 * 0.20)
                            .clamp(0.20, 3.00);
                    let _ = self.touch_layer.controls.settings.save();
                }
                InGameMenuAction::SetTouchSensitivity(sens) => {
                    self.touch_layer.controls.settings.sensitivity = sens.clamp(0.10, 3.00);
                    let _ = self.touch_layer.controls.settings.save();
                }
                InGameMenuAction::StepTouchSensitivity(dir) => {
                    self.touch_layer.controls.settings.sensitivity =
                        (self.touch_layer.controls.settings.sensitivity + dir as f32 * 0.15).clamp(0.10, 3.0);
                    let _ = self.touch_layer.controls.settings.save();
                }
                InGameMenuAction::SetButtonScale(val) => {
                    self.touch_layer.controls.settings.button_scale = val.clamp(0.50, 2.00);
                    let _ = self.touch_layer.controls.settings.save();
                }
                InGameMenuAction::StepButtonScale(dir) => {
                    self.touch_layer.controls.settings.button_scale =
                        (self.touch_layer.controls.settings.button_scale + dir as f32 * 0.10).clamp(0.5, 2.0);
                    let _ = self.touch_layer.controls.settings.save();
                }
                InGameMenuAction::SetResolutionScale(pct) => {
                    let clamped = pct.clamp(25, 100);
                    let changed = self.touch_layer.controls.settings.resolution_scale_percent != clamped
                        || self.settings.horizon.resolution_scale != clamped;
                    self.touch_layer.controls.settings.resolution_scale_percent = clamped;
                    self.settings.horizon.resolution_scale = clamped;
                    if let Some(r) = self.renderer.as_mut() {
                        super::frame_autotune::apply_world_post(r, &self.settings.horizon, clamped);
                    }
                    if changed {
                        let _ = self.touch_layer.controls.settings.save();
                    }
                }
                InGameMenuAction::ToggleGameAnimations => {
                    let next = !self.touch_layer.controls.settings.disable_game_animations;
                    self.touch_layer.controls.settings.disable_game_animations = next;
                    horizon_client::android_ui_theme::motion::set_game_animations_disabled(next);
                    let _ = self.touch_layer.controls.settings.save();
                    if let Some(r) = self.renderer.as_mut() {
                        r.animated_textures = self.settings.horizon.animated_textures && !next;
                    }
                }
                InGameMenuAction::TriggerKey(key) => {
                    self.android_key(key);
                }
                InGameMenuAction::OpenKeyboard => {}
                _ => {}
        }
        let _ = self.touch_layer.controls.settings.save();
    }

    /// The floating menu, over everything.
    pub(super) fn draw_touch_overlay(&self, batch: &mut HudBatch) {
        let l = &self.touch_layer;
        if l.controls.editor.is_none() {
            l.ui
                .draw_floating_menu(batch, &self.gui.atlas, &l.controls.settings);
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
        let (chat, settings, debug, perspective) = (
            std::mem::take(&mut c.chat_requested),
            std::mem::take(&mut c.settings_requested),
            std::mem::take(&mut c.debug_requested),
            std::mem::take(&mut c.perspective_requested),
        );
        if chat {
            self.audio.play_button_click();
            self.touch_release_world();
            self.android_key(winit::keyboard::KeyCode::KeyT);
        } else if settings {
            self.audio.play_button_click();
            self.touch_release_world();
            self.android_open_options();
        } else if debug {
            self.android_key(winit::keyboard::KeyCode::F3);
        } else if perspective {
            self.android_key(winit::keyboard::KeyCode::F5);
        }
    }

    /// Once per frame: the controls' held state is the virtual pad's.
    pub(super) fn touch_frame(&mut self) {
        if !self.touch_in_world_now() {
            self.touch_release_world();
            return;
        }
        let editing = self.touch_layer.controls.editor.is_some();
        if self.touch_layer.editor_open && !editing {
            // The layout editor closed: what it changed is kept.
            let _ = self.touch_layer.controls.settings.save();
        }
        self.touch_layer.editor_open = editing;
        if editing || !self.touch_layer.active {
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
