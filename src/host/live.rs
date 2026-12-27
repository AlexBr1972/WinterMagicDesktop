//! Only the desktop profile and UI language cross the window boundary. The
//! receiver never follows a pointer, reads an INI or changes the saver profile.
use super::*;
use winter_magic_desktop::settings::CAST;

pub(super) const UPDATE: u32 = WM_APP + 13;
const FLAGS: [winter_magic_desktop::settings::Key; 5] =
    [DesktopLights, Characters, Edges, Wind, Pause];

pub(super) fn pack(s: Settings) -> usize {
    let mut bits =
        s.get(DesktopSnow) as usize | ((s.get(Opacity) as usize) << 7) | (usize::from(s.ru) << 14);
    for (i, key) in FLAGS.iter().enumerate() {
        bits |= usize::from(s.on(*key)) << (15 + i);
    }
    // An old snapshot has no exclusions and therefore shows the entire cast.
    for (i, key) in CAST.into_iter().enumerate() {
        bits |= usize::from(!s.on(key)) << (20 + i);
    }
    bits
}

fn unpack(mut s: Settings, bits: usize) -> Option<Settings> {
    if bits >> (20 + CAST.len()) != 0 || bits & 127 > 100 || (bits >> 7) & 127 > 100 {
        return None;
    }
    s.set(DesktopSnow, (bits & 127) as i32);
    s.set(Opacity, ((bits >> 7) & 127) as i32);
    s.ru = bits & (1 << 14) != 0;
    for (i, key) in FLAGS.iter().enumerate() {
        s.set(*key, ((bits >> (15 + i)) & 1) as i32);
    }
    for (i, key) in CAST.into_iter().enumerate() {
        s.set(key, i32::from(bits & (1 << (20 + i)) == 0));
    }
    Some(s)
}

pub(super) fn send(hwnd: HWND, prefs: Settings) -> Result<()> {
    // SAFETY: Private asynchronous message with one bounded integer payload.
    unsafe { PostMessageW(Some(hwnd), UPDATE, WPARAM(pack(prefs)), LPARAM(0)) }
}

pub(super) fn apply(views: &mut [View], bits: usize) {
    for view in views {
        if let Some(s) = unpack(view.scene.prefs, bits) {
            view.scene.set_desktop_prefs(s);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn updates_are_limited_to_desktop_fields() {
        for mask in 0..64 {
            let mut draft = Settings::default();
            draft.ru = mask & 32 != 0;
            draft.set(Privacy, 1);
            draft.set(DesktopSnow, mask);
            draft.set(Opacity, 100 - mask);
            for (i, k) in FLAGS.into_iter().enumerate() {
                draft.set(k, (mask >> i) & 1);
            }
            let received = unpack(Settings::default(), pack(draft)).unwrap();
            draft.set(Privacy, 0);
            assert_eq!(draft, received);
        }
        for mask in 0..=255 {
            let mut draft = Settings::default();
            for (i, key) in CAST.into_iter().enumerate() {
                draft.set(key, (mask >> i) & 1);
            }
            assert_eq!(unpack(Settings::default(), pack(draft)), Some(draft));
        }
        for invalid in [101, 127 << 7, 1 << 28, usize::MAX] {
            assert!(unpack(Settings::default(), invalid).is_none());
        }
    }
}
