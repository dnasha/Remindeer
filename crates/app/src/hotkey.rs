//! "Ctrl+Alt+Space" to a modifier mask and virtual key.

use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;

pub fn parse(text: &str) -> Option<(u32, u32)> {
    let (mut modifiers, mut key) = (0, None);
    for part in text.split('+') {
        let part = part.trim().to_ascii_lowercase();
        modifiers |= match part.as_str() {
            "ctrl" | "control" => MOD_CONTROL,
            "alt" => MOD_ALT,
            "shift" => MOD_SHIFT,
            "win" => MOD_WIN,
            _ => {
                if key.is_some() {
                    return None;
                }
                key = Some(key_code(&part)?);
                continue;
            }
        };
    }
    // A bare key, or Shift and a key, would swallow ordinary typing.
    (modifiers & (MOD_CONTROL | MOD_ALT | MOD_WIN) != 0).then_some((modifiers | MOD_NOREPEAT, key?))
}

fn key_code(name: &str) -> Option<u32> {
    if let [c] = name.as_bytes() {
        return match c {
            b'a'..=b'z' => Some(u32::from(c.to_ascii_uppercase())),
            b'0'..=b'9' => Some(u32::from(*c)),
            b'`' => Some(u32::from(VK_OEM_3)),
            _ => None,
        };
    }
    match name {
        "space" => Some(u32::from(VK_SPACE)),
        "enter" => Some(u32::from(VK_RETURN)),
        _ => {
            let n: u32 = name.strip_prefix('f')?.parse().ok()?;
            // F12 is reserved for debuggers.
            ((1..=24).contains(&n) && n != 12).then(|| u32::from(VK_F1) + n - 1)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::parse;

    #[test]
    fn accepts_chords_and_rejects_typing_keys() {
        assert!(parse("Ctrl+Alt+Space").is_some());
        assert!(parse("win + shift + k").is_some());
        for bad in ["", "space", "shift+a", "ctrl+", "ctrl+a+b", "ctrl+f12", "ctrl+f0"] {
            assert!(parse(bad).is_none(), "{bad}");
        }
    }
}
