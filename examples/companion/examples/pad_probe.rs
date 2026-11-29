//! `cargo run --example pad_probe -- [slot] [seconds]`: read a controller the
//! way bench mode does and print what the bench would see. No game involved.

#[cfg(windows)]
fn main() {
    use palmhook_companion::pad::{PadReader, XInputPad};
    let mut args = std::env::args().skip(1);
    let slot: u32 = args.next().and_then(|a| a.parse().ok()).unwrap_or(0);
    let seconds: u64 = args.next().and_then(|a| a.parse().ok()).unwrap_or(3);
    for s in 0..4 {
        let connected = XInputPad { slot: s }.read().is_some();
        println!(
            "slot {s}: {}",
            if connected { "connected" } else { "empty" }
        );
    }
    let mut pad = XInputPad { slot };
    let end = std::time::Instant::now() + std::time::Duration::from_secs(seconds);
    let mut last = None;
    while std::time::Instant::now() < end {
        let reading = pad.read();
        if reading != last {
            match reading {
                Some(p) => println!(
                    "slot {slot}: move ({:+.2}, {:+.2}) sprint {} jump {} toggle {}",
                    p.move_x, p.move_y, p.sprint, p.jump, p.toggle
                ),
                None => println!("slot {slot}: no controller"),
            }
            last = reading;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("pad_probe needs Windows XInput");
}
