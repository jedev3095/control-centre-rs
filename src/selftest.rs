use crate::bluetooth::BluetoothDevices;
use crate::config::{Catalog, Config, Layout, LayoutFile, TileConfig, COLUMNS, MAX_ROWS};
use crate::d2d::parse_color;
use crate::hotkey::{try_hotkey, Hotkey, MOD_CTRL, MOD_SHIFT};
use crate::overlay::Overlay;
use crate::switches::NightLight;
use crate::system_controls::expand_env;
use std::path::PathBuf;
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{IsWindow, SendMessageW, WM_CLOSE};

fn valid_layout(c: &Config) -> bool {
    let in_bounds = c.tiles.iter().all(|t| {
        t.col >= 0 && t.row >= 0 && t.col + t.w <= COLUMNS && t.row + t.h <= MAX_ROWS
    });
    if !in_bounds {
        return false;
    }
    for (i, a) in c.tiles.iter().enumerate() {
        for (j, b) in c.tiles.iter().enumerate() {
            if i != j && a.overlaps(b) {
                return false;
            }
        }
    }
    true
}

fn hex_decode(hex: &str) -> Vec<u8> {
    (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
        .collect()
}

pub fn run_selftest() -> i32 {
    let mut log = String::new();
    let mut failed = 0i32;
    let mut check = |name: &str, ok: bool| {
        log.push_str(&format!("{} {}\n", if ok { "PASS" } else { "FAIL" }, name));
        if !ok {
            failed += 1;
        }
    };

    // 1. Default layout valid
    let mut cfg = Config::default_layout();
    check("default layout valid", valid_layout(&cfg));

    // 2. 5000 random moves keep tiles on the grid without overlap
    let count = cfg.tiles.len();
    let mut seed: u64 = 1;
    let mut next_u32 = || -> u32 {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (seed >> 32) as u32
    };
    let mut ok = true;
    for _ in 0..5000 {
        if !ok {
            break;
        }
        let idx = (next_u32() as usize) % cfg.tiles.len();
        let sizes = Catalog::find(&cfg.tiles[idx].tile_type).unwrap().sizes;
        let s = sizes[(next_u32() as usize) % sizes.len()];
        let col = (next_u32() % 15) as i32 - 3;
        let row = (next_u32() % 15) as i32 - 3;
        Layout::move_tile(&mut cfg.tiles, idx, col, row, s.0, s.1);
        ok = valid_layout(&cfg) && cfg.tiles.len() == count;
    }
    check("5000 random moves keep tiles on the grid without overlap", ok);

    // 3. Growing a tile on a full board is rejected unchanged
    let mut full = Config::empty();
    for i in 0..(COLUMNS * MAX_ROWS) {
        full.tiles.push(TileConfig::new("mute", i % COLUMNS, i / COLUMNS, 1, 1));
    }
    let rejected = !Layout::move_tile(&mut full.tiles, 0, 0, 0, 2, 1)
        && full.tiles[0].w == 1
        && valid_layout(&full);
    check("growing a tile on a full board is rejected unchanged", rejected);

    // 4. Bad config is repaired (including non-ASCII / invalid tile colors)
    let mut bad = Config::empty();
    bad.scale = f64::NAN;
    bad.blur = 99.0;
    bad.tiles.push(TileConfig::new("nope", 0, 0, 1, 1));
    bad.tiles.push(TileConfig::new("volume", 99, -5, 7, 7));
    let mut bad_col = TileConfig::new("volume", 7, 0, 1, 2);
    bad_col.color = Some("#a\u{00E9}aaa".to_string());
    bad.tiles.push(bad_col);
    bad.sanitise();
    let parsed_bad = parse_color(Some("#a\u{00E9}aaa"), "#0A84FF");
    check(
        "bad config is repaired",
        bad.scale == 1.0
            && bad.blur == 2.0
            && bad.tiles.len() == 2
            && bad.tiles.iter().all(|t| t.color.is_none())
            && (parsed_bad.b - 1.0).abs() < 1e-4
            && valid_layout(&bad),
    );

    // 5. Hotkey checks
    check(
        "hotkey parses",
        try_hotkey("Ctrl+Alt+C") == Some((3, b'C' as u32)),
    );
    let described = Hotkey::describe(b'1' as u32, MOD_CTRL | MOD_SHIFT);
    check(
        "pressed keys round trip",
        described
            .as_deref()
            .and_then(try_hotkey)
            == Some((6, b'1' as u32)),
    );
    check(
        "plain keys refused",
        Hotkey::describe(b'A' as u32, 0).is_none()
            && Hotkey::describe(b'A' as u32, MOD_SHIFT).is_none()
            && Hotkey::describe(0x78 /* F9 */, 0).as_deref() == Some("F9"),
    );
    check(
        "bad hotkey rejected",
        try_hotkey("Ctrl+Banana").is_none() && try_hotkey("").is_none(),
    );
    check(
        "hand-typed digit is the digit key",
        try_hotkey("Ctrl+Alt+1") == Some((3, b'1' as u32)),
    );
    check(
        "key numbers rejected",
        try_hotkey("Ctrl+44").is_none() && try_hotkey("Ctrl+-1").is_none(),
    );

    // 6. Bluetooth address parsing
    check(
        "bluetooth address read",
        BluetoothDevices::parse_address(Some("0a:1b:2c:3d:4e:5f")) == 0x0A1B_2C3D_4E5F
            && BluetoothDevices::parse_address(None) == 0,
    );

    // 7. Night light binary records
    let never = hex_decode("434201000A0201002A069FE7C8CE062A2B0E054342010000000000");
    let lit = hex_decode("434201000A0201002A06A4D7BFD9062A2B0E15434201001000D00A02C614A4A1C6D6E6AAE5EE0100000000");
    let never_read = NightLight::read(Some(&never));
    let lit_read = NightLight::read(Some(&lit));
    check(
        "night light record read",
        matches!(never_read, Some((false, _)))
            && matches!(lit_read, Some((true, written)) if NightLight::write(true, written, 134_427_762_282_827_940) == lit),
    );
    let rt_off = NightLight::read(Some(&NightLight::write(false, 1_798_000_000, 5)));
    let rt_on = NightLight::read(Some(&NightLight::write(true, 1_798_000_000, 5)));
    check(
        "night light round trip",
        rt_off == Some((false, 1_798_000_000)) && matches!(rt_on, Some((true, _))),
    );
    check(
        "unknown night light record refused",
        NightLight::read(None).is_none()
            && NightLight::read(Some(&[0u8; 43])).is_none()
            && NightLight::read(Some(&lit[..14])).is_none(),
    );

    // 8. Layout export / import round-trip & security checks
    let folder = std::env::temp_dir().join(format!(
        "ControlCentre-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let _ = std::fs::create_dir_all(&folder);
    let file = folder.join("layout.json");
    let refused = |text: &str| -> bool {
        let _ = std::fs::write(&file, text);
        LayoutFile::read(&file).is_err()
    };

    let mut original = Config::default_layout();
    let home = std::env::var("USERPROFILE").unwrap_or_else(|_| r"C:\Users\TestUser".to_string());
    let custom_idx = original
        .tiles
        .iter()
        .position(|t| t.tile_type == "custom")
        .unwrap();
    original.tiles[custom_idx].target = Some(format!(r"{home}\app.exe"));
    let args = format!(
        "--open \"{home}\\Documents\\a b.txt\" --log={}\\AppData\\Local\\x /d {}/y {home}",
        home.to_uppercase(),
        home.replace('\\', "/")
    );
    original.tiles[custom_idx].args = Some(args.clone());
    LayoutFile::write(&file, &original.tiles).unwrap();
    let text = std::fs::read_to_string(&file).unwrap();
    let back = LayoutFile::read(&file).unwrap();

    check(
        "layout export and import round trip",
        back.len() == original.tiles.len()
            && back.iter().zip(original.tiles.iter()).all(|(a, b)| {
                a.tile_type == b.tile_type
                    && a.col == b.col
                    && a.row == b.row
                    && a.w == b.w
                    && a.h == b.h
                    && a.color == b.color
            }),
    );

    let back_custom = back.iter().find(|t| t.tile_type == "custom").unwrap();
    let orig_custom = original.tiles.iter().find(|t| t.tile_type == "custom").unwrap();
    check(
        "export leaves the user folder out",
        back_custom.target.as_deref() == Some(r"%USERPROFILE%\app.exe")
            && orig_custom.target.as_deref() == Some(format!(r"{home}\app.exe").as_str())
            && LayoutFile::portable(&format!(r"{home}2\a")) == format!(r"{home}2\a"),
    );

    let shared = back_custom.args.as_deref().unwrap_or("");
    let user_name = PathBuf::from(&home)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_lowercase();
    check(
        "export leaves the user folder out of arguments",
        shared
            == "--open \"%USERPROFILE%\\Documents\\a b.txt\" --log=%LOCALAPPDATA%\\x /d %USERPROFILE%/y %USERPROFILE%"
            && !text.to_lowercase().contains(&user_name)
            && orig_custom.args.as_deref() == Some(args.as_str()),
    );

    check(
        "shared arguments lead back to the same files",
        expand_env(shared)
            .replace('/', "\\")
            .eq_ignore_ascii_case(&args.replace('/', "\\")),
    );

    let big = " ".repeat(2_000_000);
    check(
        "files that aren't layouts are refused",
        refused("hello")
            && refused("{}")
            && refused("null")
            && refused("[]")
            && refused("{\"Tiles\":[{\"Type\":\"nope\"}]}")
            && refused(&big),
    );

    check(
        "hidden characters are shown",
        LayoutFile::plain(Some("a\u{202E}b\nc")) == "a\u{FFFD}b\u{FFFD}c"
            && LayoutFile::plain(None).is_empty(),
    );

    // UTF-8 BOM in exported layout file is tolerated cleanly
    let bom_file = folder.join("bom_layout.json");
    let _ = std::fs::write(&bom_file, format!("\u{FEFF}{text}"));
    let bom_ok = LayoutFile::read(&bom_file)
        .map(|t| t.len() == original.tiles.len())
        .unwrap_or(false);
    check("layout import tolerates UTF-8 BOM", bom_ok);

    let _ = std::fs::remove_dir_all(&folder);

    // 9. Alt+F4 / WM_CLOSE must not destroy the overlay window
    let overlay = Overlay::new(Config::default_layout());
    let hwnd = overlay.hwnd;
    unsafe {
        SendMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
    }
    let survived = unsafe { IsWindow(hwnd).as_bool() };
    check("overlay survives being closed", survived);

    let log_path = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join("selftest.log")))
        .unwrap_or_else(|| PathBuf::from("selftest.log"));
    let _ = std::fs::write(&log_path, &log);
    failed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selftest_passes_all_checks() {
        let failures = run_selftest();
        assert_eq!(failures, 0, "selftest had {failures} failure(s)");
    }
}
