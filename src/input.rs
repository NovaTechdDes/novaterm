//! Traducción de teclas a las secuencias de bytes que esperan los programas de terminal.

use winit::event::KeyEvent;
use winit::keyboard::{Key, ModifiersState, NamedKey};

/// Convierte una pulsación en bytes para el PTY. `app_cursor` es el modo
/// "cursor de aplicación" (DECCKM) que activan editores y TUIs.
pub fn key_to_bytes(ev: &KeyEvent, mods: ModifiersState, app_cursor: bool) -> Option<Vec<u8>> {
    let ctrl = mods.control_key();
    let alt = mods.alt_key();
    let shift = mods.shift_key();
    // En Windows AltGr llega como Ctrl+Alt: en ese caso hay que enviar el texto tal cual.
    let altgr = ctrl && alt;

    // Parámetro de modificadores estilo xterm: 1 + shift + 2·alt + 4·ctrl.
    let modp = 1 + shift as u8 + 2 * alt as u8 + 4 * ctrl as u8;

    if let Key::Named(named) = &ev.logical_key {
        let csi = |letter: char| -> Vec<u8> {
            if modp > 1 {
                format!("\x1b[1;{modp}{letter}").into_bytes()
            } else if app_cursor {
                format!("\x1bO{letter}").into_bytes()
            } else {
                format!("\x1b[{letter}").into_bytes()
            }
        };
        let tilde = |n: u8| -> Vec<u8> {
            if modp > 1 {
                format!("\x1b[{n};{modp}~").into_bytes()
            } else {
                format!("\x1b[{n}~").into_bytes()
            }
        };
        let ss3 = |letter: char| -> Vec<u8> {
            if modp > 1 {
                format!("\x1b[1;{modp}{letter}").into_bytes()
            } else {
                format!("\x1bO{letter}").into_bytes()
            }
        };

        let bytes = match named {
            // Shift+Enter / Alt+Enter = ESC + CR: Claude Code lo usa como salto de línea.
            NamedKey::Enter if shift || alt => b"\x1b\r".to_vec(),
            NamedKey::Enter => b"\r".to_vec(),
            NamedKey::Tab if shift => b"\x1b[Z".to_vec(),
            NamedKey::Tab => b"\t".to_vec(),
            NamedKey::Backspace if ctrl => b"\x08".to_vec(),
            NamedKey::Backspace if alt => b"\x1b\x7f".to_vec(),
            NamedKey::Backspace => b"\x7f".to_vec(),
            NamedKey::Escape => b"\x1b".to_vec(),
            NamedKey::Space if ctrl && !altgr => b"\x00".to_vec(),
            NamedKey::Space if alt && !altgr => b"\x1b ".to_vec(),
            NamedKey::Space => b" ".to_vec(),
            NamedKey::ArrowUp => csi('A'),
            NamedKey::ArrowDown => csi('B'),
            NamedKey::ArrowRight => csi('C'),
            NamedKey::ArrowLeft => csi('D'),
            NamedKey::Home => csi('H'),
            NamedKey::End => csi('F'),
            NamedKey::Insert => tilde(2),
            NamedKey::Delete => tilde(3),
            NamedKey::PageUp => tilde(5),
            NamedKey::PageDown => tilde(6),
            NamedKey::F1 => ss3('P'),
            NamedKey::F2 => ss3('Q'),
            NamedKey::F3 => ss3('R'),
            NamedKey::F4 => ss3('S'),
            NamedKey::F5 => tilde(15),
            NamedKey::F6 => tilde(17),
            NamedKey::F7 => tilde(18),
            NamedKey::F8 => tilde(19),
            NamedKey::F9 => tilde(20),
            NamedKey::F10 => tilde(21),
            NamedKey::F11 => tilde(23),
            NamedKey::F12 => tilde(24),
            _ => return text_bytes(ev, alt && !altgr),
        };
        return Some(bytes);
    }

    // Ctrl + letra/símbolo -> carácter de control.
    if ctrl && !altgr {
        if let Key::Character(s) = &ev.logical_key {
            let mut chars = s.chars();
            if let (Some(c), None) = (chars.next(), chars.next()) {
                let code = match c.to_ascii_lowercase() {
                    c @ 'a'..='z' => Some(c as u8 - b'a' + 1),
                    '@' | '2' => Some(0),
                    '[' | '3' => Some(0x1b),
                    '\\' | '4' => Some(0x1c),
                    ']' | '5' => Some(0x1d),
                    '^' | '6' => Some(0x1e),
                    '_' | '-' | '/' | '7' => Some(0x1f),
                    '8' | '?' => Some(0x7f),
                    _ => None,
                };
                if let Some(code) = code {
                    return Some(if alt { vec![0x1b, code] } else { vec![code] });
                }
            }
        }
    }

    text_bytes(ev, alt && !altgr)
}

/// Texto normal de la tecla, con ESC delante si se pulsó Alt.
fn text_bytes(ev: &KeyEvent, alt: bool) -> Option<Vec<u8>> {
    let text = ev.text.as_ref()?;
    // Ignora caracteres de control que algunas plataformas generan solas.
    if text.is_empty() || text.chars().all(|c| c.is_control()) {
        return None;
    }
    let mut out = Vec::with_capacity(text.len() + 1);
    if alt {
        out.push(0x1b);
    }
    out.extend_from_slice(text.as_bytes());
    Some(out)
}

/// Prepara texto para pegar: con "bracketed paste" se envuelve y se limpian
/// los ESC; si no, se convierten los saltos de línea a CR.
pub fn paste_bytes(text: &str, bracketed: bool) -> Vec<u8> {
    if bracketed {
        let clean: String = text.chars().filter(|&c| c != '\x1b').collect();
        let mut out = b"\x1b[200~".to_vec();
        out.extend_from_slice(clean.as_bytes());
        out.extend_from_slice(b"\x1b[201~");
        out
    } else {
        text.replace("\r\n", "\r").replace('\n', "\r").into_bytes()
    }
}
