#![cfg(target_os = "android")]
//! Android's touch layer. The phone has no mouse or keys, so the finger drives the game
//! through what the game already has: a menu takes a finger as the pointer, and in the world a
//! finger on the left moves (a floating stick) and one on the right looks and acts, by way of
//! the virtual pad (`pad.injected`) and the mouse look.
use super::*;
use horizon_client_input::gamepad::Button;
use winit::event::{Touch, TouchPhase};

/// A finger on the world: where it began, where it is, and since when.
#[derive(Clone, Copy)]
struct Finger {
    id: u64,
    start: [f32; 2],
    at: [f32; 2],
    since: Instant,
    /// Moved far enough that it is a drag, not a tap.
    dragged: bool,
    /// Holding the attack, as a long press does.
    attacking: bool,
}

#[derive(Default)]
pub(crate) struct TouchLayer {
    stick: Option<Finger>,
    look: Option<Finger>,
    menu_finger: Option<u64>,
}

/// Where the left side ends: a finger left of it moves, right of it looks.
const STICK_SIDE: f32 = 0.42;
/// A drag shorter than this many device pixels is still a tap.
const TAP_SLOP: f32 = 18.0;
/// A finger held still this long digs in (the attack, held).
const HOLD: Duration = Duration::from_millis(280);

impl Game<'_> {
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
        let (w, h) = (size.width as f32, size.height as f32);
        let p = [touch.location.x as f32, touch.location.y as f32];
        if self.screen == Screen::Playing && self.captured && self.title.is_none() {
            self.touch_in_world(touch.id, touch.phase, p, [w, h]);
            return;
        }
        // A menu: the finger is the pointer; a touch is a press of the left button.
        self.touch_release_world();
        let device_id = touch.device_id;
        let moved = WindowEvent::CursorMoved {
            device_id,
            position: touch.location,
        };
        self.handle_window_event_as(event_loop, id, moved, origin);
        let state = match touch.phase {
            TouchPhase::Started => Some(ElementState::Pressed),
            TouchPhase::Ended | TouchPhase::Cancelled => Some(ElementState::Released),
            TouchPhase::Moved => None,
        };
        if let Some(state) = state {
            let own = &mut self.touch_layer.menu_finger;
            match state {
                ElementState::Pressed if own.is_none() => *own = Some(touch.id),
                ElementState::Released if *own == Some(touch.id) => *own = None,
                _ => return,
            }
            let click = WindowEvent::MouseInput {
                device_id,
                state,
                button: MouseButton::Left,
            };
            self.handle_window_event_as(event_loop, id, click, origin);
        }
    }

    fn touch_in_world(&mut self, id: u64, phase: TouchPhase, p: [f32; 2], size: [f32; 2]) {
        let now = Instant::now();
        let radius = (size[0].min(size[1]) * 0.14).max(40.0);
        match phase {
            TouchPhase::Started => {
                let finger = Finger {
                    id,
                    start: p,
                    at: p,
                    since: now,
                    dragged: false,
                    attacking: false,
                };
                // The corners are buttons: the pause menu, the inventory, the hotbar's steps.
                let (x, y) = (p[0] / size[0], p[1] / size[1]);
                if y < 0.16 && (x < 0.12 || x > 0.88) {
                    let button = if x < 0.12 { Button::Start } else { Button::North };
                    self.pad.inject_touch_tap(button);
                } else if y > 0.78 && (x < 0.1 || x > 0.9) {
                    let button = if x < 0.1 {
                        Button::LeftBumper
                    } else {
                        Button::RightBumper
                    };
                    self.pad.inject_touch_tap(button);
                } else if x < STICK_SIDE {
                    if self.touch_layer.stick.is_none() {
                        self.touch_layer.stick = Some(finger);
                    }
                } else if self.touch_layer.look.is_none() {
                    self.touch_layer.look = Some(finger);
                }
            }
            TouchPhase::Moved => {
                if let Some(f) = self.touch_layer.stick.as_mut().filter(|f| f.id == id) {
                    f.at = p;
                    let d = [(p[0] - f.start[0]) / radius, (p[1] - f.start[1]) / radius];
                    let len = (d[0] * d[0] + d[1] * d[1]).sqrt();
                    let k = if len > 1.0 { 1.0 / len } else { 1.0 };
                    // Up on the screen is forward, which is +y on a stick.
                    self.pad.inject_sticks([d[0] * k, -d[1] * k], [0.0; 2]);
                } else if let Some(f) = self.touch_layer.look.as_mut().filter(|f| f.id == id) {
                    let (dx, dy) = ((p[0] - f.at[0]) as f64, (p[1] - f.at[1]) as f64);
                    f.at = p;
                    let away = (p[0] - f.start[0]).hypot(p[1] - f.start[1]);
                    if away > TAP_SLOP {
                        f.dragged = true;
                    }
                    if f.dragged {
                        // Looking while a hold digs in is how a block is mined at an angle.
                        self.mouse.on_move(0.0, 0.0, dx * 1.4, dy * 1.4, true, true);
                        self.last_input = Instant::now();
                    }
                }
            }
            TouchPhase::Ended | TouchPhase::Cancelled => {
                if self.touch_layer.stick.is_some_and(|f| f.id == id) {
                    let f = self.touch_layer.stick.take().unwrap();
                    self.pad.inject_sticks([0.0; 2], [0.0; 2]);
                    // A tap on the left jumps.
                    if !f.dragged_far() && f.since.elapsed() < HOLD {
                        self.pad.inject_touch_tap(Button::South);
                    }
                } else if self.touch_layer.look.is_some_and(|f| f.id == id) {
                    let f = self.touch_layer.look.take().unwrap();
                    if f.attacking {
                        self.pad.inject_touch_button(Button::RightTrigger, false);
                    } else if !f.dragged && f.since.elapsed() < HOLD {
                        // A short tap uses what is in the hand (place a block, open a door).
                        self.pad.inject_touch_tap(Button::LeftTrigger);
                    }
                }
            }
        }
    }

    /// Once per frame: a finger held still on the right digs in.
    pub(super) fn touch_frame(&mut self) {
        if let Some(f) = self.touch_layer.look.as_mut()
            && !f.dragged
            && !f.attacking
            && f.since.elapsed() >= HOLD
        {
            f.attacking = true;
            self.pad.inject_touch_button(Button::RightTrigger, true);
        }
    }

    fn touch_release_world(&mut self) {
        if self.touch_layer.stick.take().is_some() {
            self.pad.inject_sticks([0.0; 2], [0.0; 2]);
        }
        if let Some(f) = self.touch_layer.look.take()
            && f.attacking
        {
            self.pad.inject_touch_button(Button::RightTrigger, false);
        }
    }
}

impl Finger {
    fn dragged_far(&self) -> bool {
        (self.at[0] - self.start[0]).hypot(self.at[1] - self.start[1]) > TAP_SLOP
    }
}
