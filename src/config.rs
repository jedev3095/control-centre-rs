use regex::RegexBuilder;
use serde::{Deserialize, Serialize};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

pub const COLUMNS: i32 = 8;
pub const MAX_ROWS: i32 = 7;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TileConfig {
    #[serde(rename = "Type", default)]
    pub tile_type: String,
    #[serde(rename = "Col", default)]
    pub col: i32,
    #[serde(rename = "Row", default)]
    pub row: i32,
    #[serde(rename = "W", default = "default_one")]
    pub w: i32,
    #[serde(rename = "H", default = "default_one")]
    pub h: i32,
    #[serde(rename = "Color", default)]
    pub color: Option<String>,
    #[serde(rename = "Label", default)]
    pub label: Option<String>,
    #[serde(rename = "Glyph", default)]
    pub glyph: Option<String>,
    #[serde(rename = "Target", default)]
    pub target: Option<String>,
    #[serde(rename = "Args", default)]
    pub args: Option<String>,
    #[serde(rename = "WorkDir", default, skip_serializing_if = "Option::is_none")]
    pub work_dir: Option<String>,
    #[serde(rename = "Admin", default, skip_serializing_if = "Option::is_none")]
    pub admin: Option<bool>,
    #[serde(rename = "Hidden", default, skip_serializing_if = "Option::is_none")]
    pub hidden: Option<bool>,
    #[serde(rename = "IconPath", default, skip_serializing_if = "Option::is_none")]
    pub icon_path: Option<String>,
}

fn default_one() -> i32 {
    1
}

impl TileConfig {
    pub fn new(tile_type: &str, col: i32, row: i32, w: i32, h: i32) -> Self {
        Self {
            tile_type: tile_type.to_string(),
            col,
            row,
            w,
            h,
            color: None,
            label: None,
            glyph: None,
            target: None,
            args: None,
            work_dir: None,
            admin: None,
            hidden: None,
            icon_path: None,
        }
    }

    pub fn overlaps(&self, o: &TileConfig) -> bool {
        self.col < o.col + o.w
            && o.col < self.col + self.w
            && self.row < o.row + o.h
            && o.row < self.row + self.h
    }
}

#[derive(Debug, Clone, Copy)]
pub struct TileDef {
    pub tile_type: &'static str,
    pub name: &'static str,
    pub glyph: &'static str,
    pub color: &'static str,
    pub sizes: &'static [(i32, i32)],
}

impl TileDef {
    pub fn is_button(&self) -> bool {
        self.sizes.first() == Some(&(1, 1))
    }
}

pub struct Catalog;

const BUTTON_SIZES: &[(i32, i32)] = &[(1, 1), (2, 1)];

impl Catalog {
    pub const ALL: &'static [TileDef] = &[
        TileDef { tile_type: "connectivity", name: "Connectivity", glyph: "\u{E701}", color: "#0A84FF", sizes: &[(2, 2)] },
        TileDef { tile_type: "media", name: "Now Playing", glyph: "\u{E8D6}", color: "#FF2D55", sizes: &[(2, 2), (4, 2)] },
        TileDef { tile_type: "volume", name: "Volume", glyph: "\u{E767}", color: "#FFFFFF", sizes: &[(1, 2), (1, 3)] },
        TileDef { tile_type: "brightness", name: "Brightness", glyph: "\u{E706}", color: "#FFFFFF", sizes: &[(1, 2), (1, 3)] },
        TileDef { tile_type: "clock", name: "Clock", glyph: "\u{E917}", color: "#FF9F0A", sizes: &[(2, 2), (2, 1)] },
        TileDef { tile_type: "calendar", name: "Calendar", glyph: "\u{E787}", color: "#FF453A", sizes: &[(2, 2)] },
        TileDef { tile_type: "system", name: "System", glyph: "\u{E9D9}", color: "#30D158", sizes: &[(2, 2), (4, 2)] },
        TileDef { tile_type: "pomodoro", name: "Pomodoro timer", glyph: "\u{E916}", color: "#FF9F0A", sizes: &[(2, 2), (1, 1)] },
        TileDef { tile_type: "clipboard", name: "Clipboard", glyph: "\u{E77F}", color: "#64D2FF", sizes: &[(2, 2), (2, 1), (1, 1)] },
        TileDef { tile_type: "custom", name: "My button", glyph: "\u{E710}", color: "#0A84FF", sizes: BUTTON_SIZES },
        TileDef { tile_type: "mixer", name: "Volume mixer", glyph: "\u{E9E9}", color: "#0A84FF", sizes: BUTTON_SIZES },
        TileDef { tile_type: "mic_input", name: "Mic switcher", glyph: "\u{E720}", color: "#FF9F0A", sizes: BUTTON_SIZES },
        TileDef { tile_type: "mute", name: "Mute", glyph: "\u{E74F}", color: "#FF453A", sizes: BUTTON_SIZES },
        TileDef { tile_type: "mic", name: "Mic off", glyph: "\u{E720}", color: "#FF9F0A", sizes: BUTTON_SIZES },
        TileDef { tile_type: "darkmode", name: "Dark mode", glyph: "\u{E793}", color: "#5E5CE6", sizes: BUTTON_SIZES },
        TileDef { tile_type: "awake", name: "Keep awake", glyph: "\u{EC32}", color: "#FF9F0A", sizes: BUTTON_SIZES },
        TileDef { tile_type: "battery", name: "Battery and power", glyph: "\u{E83F}", color: "#30D158", sizes: &[(2, 2)] },
        TileDef { tile_type: "hdr", name: "HDR", glyph: "HDR", color: "#5E5CE6", sizes: BUTTON_SIZES },
        TileDef { tile_type: "nightlight", name: "Night light", glyph: "\u{F08C}", color: "#FF9F0A", sizes: BUTTON_SIZES },
        TileDef { tile_type: "focus", name: "Do not disturb", glyph: "\u{E708}", color: "#5E5CE6", sizes: BUTTON_SIZES },
        TileDef { tile_type: "screenshot", name: "Snip", glyph: "\u{E8C6}", color: "#0A84FF", sizes: BUTTON_SIZES },
        TileDef { tile_type: "camera", name: "Camera", glyph: "\u{E722}", color: "#8E8E93", sizes: BUTTON_SIZES },
        TileDef { tile_type: "calculator", name: "Calculator", glyph: "\u{E8EF}", color: "#FF9F0A", sizes: BUTTON_SIZES },
        TileDef { tile_type: "timer", name: "Timer", glyph: "\u{E916}", color: "#FF9F0A", sizes: BUTTON_SIZES },
        TileDef { tile_type: "settings", name: "Settings", glyph: "\u{E713}", color: "#8E8E93", sizes: BUTTON_SIZES },
        TileDef { tile_type: "explorer", name: "Files", glyph: "\u{E8B7}", color: "#0A84FF", sizes: BUTTON_SIZES },
        TileDef { tile_type: "taskmgr", name: "Task Manager", glyph: "\u{E9D9}", color: "#30D158", sizes: BUTTON_SIZES },
        TileDef { tile_type: "project", name: "Project", glyph: "\u{E7F4}", color: "#0A84FF", sizes: BUTTON_SIZES },
        TileDef { tile_type: "cast", name: "Cast", glyph: "\u{EC15}", color: "#0A84FF", sizes: BUTTON_SIZES },
        TileDef { tile_type: "lock", name: "Lock", glyph: "\u{E72E}", color: "#0A84FF", sizes: BUTTON_SIZES },
        TileDef { tile_type: "sleep", name: "Sleep", glyph: "\u{EC46}", color: "#5E5CE6", sizes: BUTTON_SIZES },
        TileDef { tile_type: "restart", name: "Restart", glyph: "\u{E777}", color: "#FF9F0A", sizes: BUTTON_SIZES },
        TileDef { tile_type: "shutdown", name: "Shut down", glyph: "\u{E7E8}", color: "#FF453A", sizes: BUTTON_SIZES },
    ];

    pub fn find(tile_type: &str) -> Option<&'static TileDef> {
        Self::ALL.iter().find(|d| d.tile_type == tile_type)
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Config {
    #[serde(rename = "Hotkey")]
    pub hotkey: String,
    #[serde(rename = "Scale")]
    pub scale: f64,
    #[serde(rename = "Blur")]
    pub blur: f64,
    #[serde(rename = "Live")]
    pub live: bool,
    #[serde(rename = "AutoStillRemote")]
    pub auto_still_remote: bool,
    #[serde(rename = "BrightnessKeys")]
    pub brightness_keys: bool,
    #[serde(rename = "Tiles")]
    pub tiles: Vec<TileConfig>,
}

#[derive(Deserialize)]
struct RawConfig {
    #[serde(rename = "Hotkey")]
    hotkey: Option<String>,
    #[serde(rename = "Scale")]
    scale: Option<f64>,
    #[serde(rename = "Blur")]
    blur: Option<f64>,
    #[serde(rename = "Live")]
    live: Option<bool>,
    #[serde(rename = "AutoStillRemote")]
    auto_still_remote: Option<bool>,
    #[serde(rename = "BrightnessKeys")]
    brightness_keys: Option<bool>,
    #[serde(rename = "Tiles")]
    tiles: Option<Vec<Option<TileConfig>>>,
}

impl Config {
    pub fn empty() -> Self {
        Self {
            hotkey: "Ctrl+Alt+C".to_string(),
            scale: 1.0,
            blur: 1.0,
            live: true,
            auto_still_remote: true,
            brightness_keys: true,
            tiles: Vec::new(),
        }
    }

    pub fn folder() -> PathBuf {
        let appdata = std::env::var("APPDATA").unwrap_or_else(|_| ".".to_string());
        PathBuf::from(appdata).join("ControlCentre")
    }

    pub fn file_path() -> PathBuf {
        Self::folder().join("config.json")
    }

    pub fn load() -> Self {
        let path = Self::file_path();
        if path.exists() {
            match fs::read_to_string(&path)
                .ok()
                .and_then(|txt| serde_json::from_str::<RawConfig>(txt.trim_start_matches('\u{feff}')).ok())
            {
                Some(raw) if raw.tiles.is_some() => {
                    let mut c = Self {
                        hotkey: raw.hotkey.unwrap_or_else(|| "Ctrl+Alt+C".to_string()),
                        scale: raw.scale.unwrap_or(1.0),
                        blur: raw.blur.unwrap_or(1.0),
                        live: raw.live.unwrap_or(true),
                        auto_still_remote: raw.auto_still_remote.unwrap_or(true),
                        brightness_keys: raw.brightness_keys.unwrap_or(true),
                        tiles: raw.tiles.unwrap().into_iter().flatten().collect(),
                    };
                    c.sanitise();
                    return c;
                }
                _ => {
                    let bad = PathBuf::from(format!("{}.bad", path.display()));
                    let _ = fs::copy(&path, &bad);
                }
            }
        }
        Self::default_layout()
    }

    pub fn save(&self) {
        let folder = Self::folder();
        let _ = fs::create_dir_all(&folder);
        let path = Self::file_path();
        let tmp = PathBuf::from(format!("{}.tmp", path.display()));
        if let Ok(json) = serde_json::to_string_pretty(self) {
            if fs::write(&tmp, json).is_ok() {
                let _ = fs::rename(&tmp, &path);
            }
        }
    }

    pub fn sanitise(&mut self) {
        self.scale = if self.scale.is_finite() {
            self.scale.clamp(0.6, 1.5)
        } else {
            1.0
        };
        self.blur = if self.blur.is_finite() {
            self.blur.clamp(0.2, 2.0)
        } else {
            1.0
        };
        let mut placed: Vec<TileConfig> = Vec::new();
        for mut t in std::mem::take(&mut self.tiles) {
            let Some(def) = Catalog::find(&t.tile_type) else {
                continue;
            };
            if !def.sizes.iter().any(|&(w, h)| w == t.w && h == t.h) {
                t.w = def.sizes[0].0;
                t.h = def.sizes[0].1;
            }
            t.col = t.col.clamp(0, COLUMNS - t.w);
            t.row = t.row.clamp(0, MAX_ROWS - t.h);
            if let Some(ref c) = t.color {
                if !is_valid_hex_color(c) {
                    t.color = None;
                }
            }
            if placed.iter().any(|p| t.overlaps(p)) && !Layout::find_free(&placed, &mut t) {
                continue;
            }
            placed.push(t);
        }
        self.tiles = placed;
    }

    pub fn default_layout() -> Self {
        let mut c = Self::empty();
        let mut add = |ty: &str, col: i32, row: i32, w: i32, h: i32| {
            c.tiles.push(TileConfig::new(ty, col, row, w, h));
        };
        add("connectivity", 0, 0, 2, 2);
        add("media", 2, 0, 2, 2);
        add("clock", 4, 0, 2, 2);
        add("calendar", 6, 0, 2, 2);
        add("brightness", 0, 2, 1, 2);
        add("volume", 1, 2, 1, 2);
        add("mute", 2, 2, 1, 1);
        add("mic", 3, 2, 1, 1);
        add("darkmode", 2, 3, 1, 1);
        add("awake", 3, 3, 1, 1);
        add("system", 4, 2, 2, 2);
        add("screenshot", 6, 2, 1, 1);
        add("calculator", 7, 2, 1, 1);
        add("lock", 6, 3, 1, 1);
        add("sleep", 7, 3, 1, 1);
        add("mixer", 0, 5, 1, 1);
        add("settings", 0, 4, 1, 1);
        add("explorer", 1, 4, 1, 1);
        add("taskmgr", 2, 4, 1, 1);
        add("project", 3, 4, 1, 1);
        c.tiles.push(TileConfig {
            tile_type: "custom".to_string(),
            col: 4,
            row: 4,
            w: 2,
            h: 1,
            color: Some("#FF453A".to_string()),
            label: Some("YouTube".to_string()),
            glyph: Some("\u{E714}".to_string()),
            target: Some("https://www.youtube.com".to_string()),
            args: None,
            work_dir: None,
            admin: None,
            hidden: None,
            icon_path: None,
        });
        c.tiles.push(TileConfig::new("restart", 6, 4, 1, 1));
        c.tiles.push(TileConfig::new("shutdown", 7, 4, 1, 1));
        c
    }
}

pub struct Layout;

impl Layout {
    /// Moves `t` to the first free cell at or after its own position, wrapping once.
    pub fn find_free(placed: &[TileConfig], t: &mut TileConfig) -> bool {
        let cols = COLUMNS - t.w + 1;
        let rows = MAX_ROWS - t.h + 1;
        if cols <= 0 || rows <= 0 {
            return false;
        }
        let start = t.row.clamp(0, rows - 1) * cols + t.col.clamp(0, cols - 1);
        let (oc, or) = (t.col, t.row);
        let total = rows * cols;
        for i in 0..total {
            let n = (start + i) % total;
            t.col = n % cols;
            t.row = n / cols;
            if !placed.iter().any(|p| t.overlaps(p)) {
                return true;
            }
        }
        t.col = oc;
        t.row = or;
        false
    }

    /// Puts `tiles[moved_idx]` at `(col, row)` with size `(w, h)` and pushes other tiles out of the way.
    /// Returns `false`, changing nothing, if everything cannot fit.
    pub fn move_tile(tiles: &mut [TileConfig], moved_idx: usize, col: i32, row: i32, w: i32, h: i32) -> bool {
        let before: Vec<(i32, i32, i32, i32)> = tiles.iter().map(|t| (t.col, t.row, t.w, t.h)).collect();
        tiles[moved_idx].w = w;
        tiles[moved_idx].h = h;
        tiles[moved_idx].col = col.clamp(0, COLUMNS - w);
        tiles[moved_idx].row = row.clamp(0, MAX_ROWS - h);

        let mut other_indices: Vec<usize> = (0..tiles.len()).filter(|&i| i != moved_idx).collect();
        other_indices.sort_by_key(|&i| (tiles[i].row, tiles[i].col));

        let mut placed_indices: Vec<usize> = vec![moved_idx];
        let mut pushed_indices: Vec<usize> = Vec::new();
        for idx in other_indices {
            if placed_indices.iter().any(|&p| tiles[idx].overlaps(&tiles[p])) {
                pushed_indices.push(idx);
            } else {
                placed_indices.push(idx);
            }
        }

        // Stable descending sort by area, preserving (row, col) tie-breaking.
        pushed_indices.sort_by(|&a, &b| (tiles[b].w * tiles[b].h).cmp(&(tiles[a].w * tiles[a].h)));

        for idx in pushed_indices {
            let placed_snapshot: Vec<TileConfig> = placed_indices.iter().map(|&p| tiles[p].clone()).collect();
            if !Self::find_free(&placed_snapshot, &mut tiles[idx]) {
                for (i, (c, r, ow, oh)) in before.into_iter().enumerate() {
                    tiles[i].col = c;
                    tiles[i].row = r;
                    tiles[i].w = ow;
                    tiles[i].h = oh;
                }
                return false;
            }
            placed_indices.push(idx);
        }
        true
    }
}

#[derive(Serialize, Deserialize)]
struct LayoutContents {
    #[serde(rename = "Tiles")]
    tiles: Option<Vec<Option<TileConfig>>>,
}

#[derive(Serialize)]
struct LayoutContentsOut<'a> {
    #[serde(rename = "Tiles")]
    tiles: &'a [TileConfig],
}

pub struct LayoutFile;

impl LayoutFile {
    pub fn backup_path() -> PathBuf {
        Config::folder().join("layout-backup.json")
    }

    pub fn write(path: &Path, tiles: &[TileConfig]) -> io::Result<()> {
        let mut copy: Vec<TileConfig> = tiles.to_vec();
        for t in &mut copy {
            t.target = t.target.as_deref().map(Self::portable);
            t.args = t.args.as_deref().map(Self::portable);
            t.work_dir = t.work_dir.as_deref().map(Self::portable);
            t.icon_path = t.icon_path.as_deref().map(Self::portable);
        }
        let json = serde_json::to_string_pretty(&LayoutContentsOut { tiles: &copy })
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }
        fs::write(path, json)
    }

    pub fn read(path: &Path) -> io::Result<Vec<TileConfig>> {
        let meta = fs::metadata(path)?;
        if meta.len() > (1 << 20) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "It is too big to be a layout.",
            ));
        }
        let text = fs::read_to_string(path)?;
        let contents: Option<LayoutContents> =
            serde_json::from_str(text.trim_start_matches('\u{feff}'))
                .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "It isn't a layout file."))?;
        let raw_tiles = contents
            .and_then(|c| c.tiles)
            .unwrap_or_default()
            .into_iter()
            .flatten()
            .collect();
        let mut cfg = Config::empty();
        cfg.tiles = raw_tiles;
        cfg.sanitise();
        for t in &mut cfg.tiles {
            if let Some(ref g) = t.glyph {
                if g.encode_utf16().count() > 2 {
                    t.glyph = None;
                }
            }
        }
        if cfg.tiles.is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "There are no controls in it.",
            ));
        }
        Ok(cfg.tiles)
    }

    /// Replaces user-specific folders with `%LOCALAPPDATA%`, `%APPDATA%`, `%USERPROFILE%`.
    pub fn portable(text: &str) -> String {
        let mut out = text.to_string();
        for name in ["LOCALAPPDATA", "APPDATA", "USERPROFILE"] {
            let Ok(raw_folder) = std::env::var(name) else {
                continue;
            };
            let folder = raw_folder.trim_end_matches('\\');
            if folder.is_empty() {
                continue;
            }
            let pattern = folder
                .split('\\')
                .map(regex::escape)
                .collect::<Vec<_>>()
                .join(r"[\\/]+");
            let Ok(re) = RegexBuilder::new(&pattern).case_insensitive(true).build() else {
                continue;
            };
            let replacement = format!("%{name}%");
            let mut result = String::with_capacity(out.len());
            let mut last_end = 0;
            for m in re.find_iter(&out) {
                let after = out[m.end()..].chars().next();
                let continues_name = after
                    .map(|c| c.is_alphanumeric() || c == '_' || c == '.' || c == '-')
                    .unwrap_or(false);
                if continues_name {
                    continue;
                }
                result.push_str(&out[last_end..m.start()]);
                result.push_str(&replacement);
                last_end = m.end();
            }
            result.push_str(&out[last_end..]);
            out = result;
        }
        out
    }

    /// Shows hidden characters as U+FFFD so an address can't be disguised.
    pub fn plain(text: Option<&str>) -> String {
        let Some(s) = text else {
            return String::new();
        };
        s.chars()
            .map(|c| if is_hidden_char(c) { '\u{FFFD}' } else { c })
            .collect()
    }
}

fn is_valid_hex_color(hex: &str) -> bool {
    let Some(s) = hex.trim().strip_prefix('#') else {
        return false;
    };
    (s.len() == 6 || s.len() == 8) && s.bytes().all(|b| b.is_ascii_hexdigit())
}

fn is_hidden_char(c: char) -> bool {
    if c.is_control() {
        return true;
    }
    let u = c as u32;
    matches!(
        u,
        0x00AD
            | 0x0600..=0x0605
            | 0x061C
            | 0x06DD
            | 0x070F
            | 0x0890..=0x0891
            | 0x08E2
            | 0x180E
            | 0x200B..=0x200F
            | 0x2028..=0x202E
            | 0x2060..=0x2064
            | 0x2066..=0x206F
            | 0xFEFF
            | 0xFFF9..=0xFFFB
            | 0x110BD
            | 0x110CD
            | 0x13430..=0x1343F
            | 0x1BCA0..=0x1BCA3
            | 0x1D173..=0x1D17A
            | 0xE0001
            | 0xE0020..=0xE007F
    )
}
