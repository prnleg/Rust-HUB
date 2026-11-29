//! Xbox controller -> [`Action`], on its own thread.
//! D-pad and left stick repeat while held. Left stick has a big dead zone (the owner's stick drifts).

use std::time::{Duration, Instant};

use gilrs::{Axis, Button, EventType, Gilrs};

use crate::nav::Action;

const STICK_DEADZONE: f32 = 0.45;
const REPEAT_DELAY: Duration = Duration::from_millis(400);
const REPEAT_EVERY: Duration = Duration::from_millis(120);

fn button_action(b: Button) -> Option<Action> {
    Some(match b {
        Button::DPadUp => Action::Up,
        Button::DPadDown => Action::Down,
        Button::DPadLeft => Action::Left,
        Button::DPadRight => Action::Right,
        Button::South => Action::Select,           // A
        Button::East => Action::Back,              // B
        Button::LeftTrigger => Action::PrevTab,    // LB
        Button::RightTrigger => Action::NextTab,   // RB
        Button::Mode => Action::Home,              // Xbox button
        Button::North => Action::Option,           // Y
        Button::West => Action::Erase,             // X
        Button::Start => Action::Menu,             // Start / Menu
        Button::LeftTrigger2 => Action::PageUp,    // LT
        Button::RightTrigger2 => Action::PageDown, // RT
        _ => return None,
    })
}

fn is_direction(a: Action) -> bool {
    matches!(a, Action::Up | Action::Down | Action::Left | Action::Right)
}

fn stick_direction(x: f32, y: f32) -> Option<Action> {
    if x.abs() < STICK_DEADZONE && y.abs() < STICK_DEADZONE {
        return None;
    }
    // gilrs: +y is up
    Some(if x.abs() > y.abs() {
        if x > 0.0 { Action::Right } else { Action::Left }
    } else if y > 0.0 {
        Action::Up
    } else {
        Action::Down
    })
}

/// Spawn the input thread. `send` is called for every action (from the input thread).
pub fn spawn(send: impl Fn(Action) + Send + 'static) {
    std::thread::Builder::new()
        .name("gamepad".into())
        .spawn(move || {
            let mut gilrs = match Gilrs::new() {
                Ok(g) => g,
                Err(e) => {
                    eprintln!("gamepad: disabled ({e})");
                    return;
                }
            };
            for (_, pad) in gilrs.gamepads() {
                eprintln!("gamepad: {}", pad.name());
            }
            let (mut sx, mut sy) = (0.0f32, 0.0f32);
            let mut dpad: Option<Action> = None;
            // (direction being repeated, next fire time)
            let mut repeat: Option<(Action, Instant)> = None;

            loop {
                while let Some(ev) = gilrs.next_event() {
                    match ev.event {
                        EventType::Connected => {
                            eprintln!("gamepad: connected {}", gilrs.gamepad(ev.id).name())
                        }
                        EventType::ButtonPressed(b, _) => {
                            if let Some(a) = button_action(b) {
                                if is_direction(a) {
                                    dpad = Some(a);
                                } else {
                                    send(a);
                                }
                            }
                        }
                        EventType::ButtonReleased(b, _) => {
                            if button_action(b) == dpad && dpad.is_some() {
                                dpad = None;
                            }
                        }
                        EventType::AxisChanged(Axis::LeftStickX, v, _) => sx = v,
                        EventType::AxisChanged(Axis::LeftStickY, v, _) => sy = v,
                        _ => {}
                    }
                }
                let held = dpad.or(stick_direction(sx, sy));
                let now = Instant::now();
                repeat = match (held, repeat) {
                    (None, _) => None,
                    (Some(a), Some((r, next))) if a == r => {
                        if now >= next {
                            send(a);
                            Some((a, now + REPEAT_EVERY))
                        } else {
                            Some((r, next))
                        }
                    }
                    (Some(a), _) => {
                        send(a);
                        Some((a, now + REPEAT_DELAY))
                    }
                };
                std::thread::sleep(Duration::from_millis(8));
            }
        })
        .expect("spawn gamepad thread");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deadzone_ignores_drift() {
        assert_eq!(stick_direction(0.3, -0.2), None);
        assert_eq!(stick_direction(0.9, 0.1), Some(Action::Right));
        assert_eq!(stick_direction(0.1, -0.8), Some(Action::Down));
    }
}
