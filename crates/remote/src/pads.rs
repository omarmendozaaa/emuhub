//! Counting gamepads, to tell when each player is ready.

/// How many gamepads are connected to this computer right now.
pub fn gamepads() -> usize {
    let (host, guests) = read();
    host + guests
}

/// Tells apart the host's own gamepads from the ones Sunshine created for
/// guests. Where the system does not say which is which, the host's are the
/// ones that were there when the room opened.
pub fn pad_counts(at_open: usize) -> (usize, usize) {
    let (host, guests) = read();
    if cfg!(target_os = "linux") {
        return (host, guests);
    }
    let own = host.min(at_open);
    (own, host - own)
}

#[cfg(target_os = "linux")]
fn read() -> (usize, usize) {
    count(&std::fs::read_to_string("/proc/bus/input/devices").unwrap_or_default())
}

/// Counts the joystick devices with gamepad or joystick buttons, the host's
/// apart from Sunshine's. Its virtual mouse also gets a joystick node, so
/// counting those alone would take it for a guest's gamepad.
#[cfg(any(target_os = "linux", test))]
fn count(devices: &str) -> (usize, usize) {
    // From linux/input-event-codes.h.
    const JOYSTICK: usize = 0x120;
    const GAMEPAD: usize = 0x130;
    // The bitmap is hexadecimal words, the most significant first.
    let has = |keys: &str, bit: usize| {
        keys.split_whitespace().rev().nth(bit / 64).and_then(|w| u64::from_str_radix(w, 16).ok()).is_some_and(|w| w >> (bit % 64) & 1 == 1)
    };
    let (mut host, mut guests) = (0, 0);
    for d in devices.split("\n\n") {
        let field = |p: &str| d.lines().find_map(|l| l.strip_prefix(p)).unwrap_or_default();
        let keys = field("B: KEY=");
        let joystick = field("H: Handlers=").split_whitespace().any(|h| h.starts_with("js"));
        if joystick && (has(keys, GAMEPAD) || has(keys, JOYSTICK)) {
            *(if field("N: Name=").contains("Sunshine") { &mut guests } else { &mut host }) += 1;
        }
    }
    (host, guests)
}

#[cfg(windows)]
fn read() -> (usize, usize) {
    use windows_sys::Win32::UI::Input::XboxController::{XINPUT_STATE, XInputGetState};
    let connected = |i: &u32| {
        // SAFETY: the state is plain data that the call only writes to.
        unsafe { XInputGetState(*i, &mut std::mem::zeroed::<XINPUT_STATE>()) == 0 }
    };
    ((0..4).filter(connected).count(), 0)
}

/// Hosting is not available elsewhere, so nothing needs the count.
#[cfg(not(any(windows, target_os = "linux")))]
fn read() -> (usize, usize) {
    (0, 0)
}

#[cfg(test)]
mod tests {
    #[test]
    fn counts() {
        let devices = r#"I: Bus=0003 Vendor=2dc8 Product=6012 Version=0110
N: Name="8BitDo Ultimate 2 Wireless Controller"
H: Handlers=event24 js0 
B: EV=1b
B: KEY=7cdb000000000000 0 0 0 0

N: Name="libvirtualhid Mouse (Absolute)"
H: Handlers=event27 js1 mouse4 
B: KEY=1f0000 0 0 0 0

N: Name="Sunshine (libvirtualhid) X-Box One Controller"
H: Handlers=event30 js2 
B: KEY=7cdb000000000000 0 0 0 0

N: Name="Razer Razer Huntsman Mini Keyboard"
H: Handlers=sysrq kbd event3 
B: KEY=1000000000007 ff9f207ac14057ff febeffdfffefffff fffffffffffffffe
"#;
        assert_eq!(super::count(devices), (1, 1));
    }
}
