//! What Windows calls each gamepad.

/// The place among the four Windows gives games, which is how emulators
/// number them, of the only gamepad that has both shoulder buttons pressed
/// right now.
#[cfg(windows)]
pub fn slot_with_shoulders() -> Option<usize> {
    use windows_sys::Win32::UI::Input::XboxController::{XINPUT_GAMEPAD_LEFT_SHOULDER, XINPUT_GAMEPAD_RIGHT_SHOULDER, XINPUT_STATE, XInputGetState};
    const BOTH: u16 = XINPUT_GAMEPAD_LEFT_SHOULDER | XINPUT_GAMEPAD_RIGHT_SHOULDER;
    let holds = |i: &u32| {
        let mut state = XINPUT_STATE::default();
        // SAFETY: the state is plain data that the call only writes to.
        unsafe { XInputGetState(*i, &mut state) == 0 && state.Gamepad.wButtons & BOTH == BOTH }
    };
    let mut all = (0..4).filter(holds);
    let first = all.next()?;
    all.next().is_none().then_some(first as usize)
}

/// Elsewhere they are numbered as they are found.
#[cfg(not(windows))]
pub fn slot_with_shoulders() -> Option<usize> {
    None
}
