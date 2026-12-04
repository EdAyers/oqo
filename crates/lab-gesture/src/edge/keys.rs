//! winit physical key code → `oqo_io::Key`. Physical (position-based), so the
//! grid is the same on any keyboard language. Stamping with the host clock is
//! done by the caller on arrival.

use oqo_io::Key;
use winit::keyboard::{KeyCode as K, PhysicalKey};

pub fn key_from_winit(p: PhysicalKey) -> Key {
    let PhysicalKey::Code(c) = p else {
        return Key::Other(0xffff);
    };
    match c {
        K::Backquote => Key::Grave,
        K::Digit1 => Key::Digit1,
        K::Digit2 => Key::Digit2,
        K::Digit3 => Key::Digit3,
        K::Digit4 => Key::Digit4,
        K::Digit5 => Key::Digit5,
        K::Digit6 => Key::Digit6,
        K::Digit7 => Key::Digit7,
        K::Digit8 => Key::Digit8,
        K::Digit9 => Key::Digit9,
        K::Digit0 => Key::Digit0,
        K::Minus => Key::Minus,
        K::Equal => Key::Equal,
        K::KeyQ => Key::Q,
        K::KeyW => Key::W,
        K::KeyE => Key::E,
        K::KeyR => Key::R,
        K::KeyT => Key::T,
        K::KeyY => Key::Y,
        K::KeyU => Key::U,
        K::KeyI => Key::I,
        K::KeyO => Key::O,
        K::KeyP => Key::P,
        K::BracketLeft => Key::LeftBracket,
        K::BracketRight => Key::RightBracket,
        K::Backslash => Key::Backslash,
        K::KeyA => Key::A,
        K::KeyS => Key::S,
        K::KeyD => Key::D,
        K::KeyF => Key::F,
        K::KeyG => Key::G,
        K::KeyH => Key::H,
        K::KeyJ => Key::J,
        K::KeyK => Key::K,
        K::KeyL => Key::L,
        K::Semicolon => Key::Semicolon,
        K::Quote => Key::Quote,
        K::KeyZ => Key::Z,
        K::KeyX => Key::X,
        K::KeyC => Key::C,
        K::KeyV => Key::V,
        K::KeyB => Key::B,
        K::KeyN => Key::N,
        K::KeyM => Key::M,
        K::Comma => Key::Comma,
        K::Period => Key::Period,
        K::Slash => Key::Slash,
        K::Space => Key::Space,
        K::Enter => Key::Return,
        K::Tab => Key::Tab,
        K::Backspace => Key::Backspace,
        K::Escape => Key::Escape,
        K::CapsLock => Key::CapsLock,
        K::ArrowLeft => Key::Left,
        K::ArrowRight => Key::Right,
        K::ArrowUp => Key::Up,
        K::ArrowDown => Key::Down,
        K::ShiftLeft => Key::LeftShift,
        K::ShiftRight => Key::RightShift,
        K::ControlLeft => Key::LeftControl,
        K::ControlRight => Key::RightControl,
        K::AltLeft => Key::LeftOption,
        K::AltRight => Key::RightOption,
        K::SuperLeft => Key::LeftCommand,
        K::SuperRight => Key::RightCommand,
        K::Fn => Key::Fn,
        K::F1 => Key::F1,
        K::F2 => Key::F2,
        K::F3 => Key::F3,
        K::F4 => Key::F4,
        K::F5 => Key::F5,
        K::F6 => Key::F6,
        K::F7 => Key::F7,
        K::F8 => Key::F8,
        K::F9 => Key::F9,
        K::F10 => Key::F10,
        K::F11 => Key::F11,
        K::F12 => Key::F12,
        K::F13 => Key::F13,
        K::F14 => Key::F14,
        K::F15 => Key::F15,
        K::F16 => Key::F16,
        K::F17 => Key::F17,
        K::F18 => Key::F18,
        K::F19 => Key::F19,
        K::F20 => Key::F20,
        _ => Key::Other(0xffff),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_and_reserved_keys() {
        assert_eq!(key_from_winit(PhysicalKey::Code(K::KeyA)), Key::A);
        assert_eq!(
            key_from_winit(PhysicalKey::Code(K::Semicolon)),
            Key::Semicolon
        );
        assert!(key_from_winit(PhysicalKey::Code(K::F13)).is_reserved());
        assert!(key_from_winit(PhysicalKey::Code(K::CapsLock)).is_reserved());
        assert!(matches!(
            key_from_winit(PhysicalKey::Code(K::NumpadAdd)),
            Key::Other(_)
        ));
    }
}
