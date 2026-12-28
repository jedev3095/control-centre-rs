# Control Centre (Rust)

An iOS-style control centre for Windows, rewritten natively in Rust using Win32, Direct3D 11, Direct2D 1.1, DirectWrite, DXGI Desktop Duplication, Core Audio, and WinRT.

## Use
| Action | How |
|---|---|
| Open / close | `Ctrl+Alt+C`, the tray icon, or run the exe again (so a taskbar pin works) |
| Close | `Esc` or click the blurred background |
| Edit mode | Right-click a tile or the background |
| Move | Drag a tile; others move out of the way |
| Resize / colour / remove | The badges on each tile in edit mode |
| Add controls, apps, websites | Edit mode → **Add a control** |
| Open one page of Windows or an app | Custom button → **Windows page…**, or type an address such as `ms-settings:mousetouchpad` or `steam://open/games` into **Opens** |
| Overall size | Edit mode → **Smaller** / **Bigger** |
| Volume / brightness | Drag or scroll on the slider |
| Volume of each app | **Volume mixer** button; `Esc` or **Done** to go back |
| Switch speakers or headphones | In the volume mixer, click the device name |
| Send one app to another device | In the volume mixer, the button under its mute button |
| Restart / shut down | Click, then confirm |
| Connect Bluetooth headphones or speakers | The **…** button on the Bluetooth circle |
| Power mode | The three dials on the **Battery and power** tile |
| HDR | The **HDR** button switches the screen the control centre is on |
| Monitor brightness from the keyboard | The keyboard's own brightness keys, even while the control centre is closed |
| Share or back up a layout | Edit mode → **Export** / **Import** |

Right-click the tray icon for **Start with Windows**, **Live background**, **Keyboard brightness keys**, **Settings folder**, **Change shortcut…**, and **Quit**.

## Settings
To change the shortcut, right-click the tray icon and choose **Change shortcut…**.

`%APPDATA%\ControlCentre\config.json` holds the layout, `Hotkey`, `Scale`, `Blur`, `Live`, and `BrightnessKeys` (fully compatible with the original C# format). Quit from the tray before editing it.

## Font
The app uses Apple's SF Pro if `SF-Pro-Text-*.otf` and `SF-Pro-Display-*.otf` are in `%APPDATA%\ControlCentre\fonts` (or installed on Windows), and the bundled Inter (SIL Open Font License) otherwise.

## Build
Needs the Rust toolchain (`x86_64-pc-windows-msvc`).

```powershell
cargo build --release
```

The standalone single-file executable is produced at `target\release\ControlCentre.exe` (zero runtime dependencies, fonts and manifest embedded).

## CLI & Diagnostics
- `ControlCentre.exe --background`: start minimised to the tray and pre-warm the overlay
- `ControlCentre.exe --selftest`: run layout, config, hotkey, Night Light, Bluetooth, and layout sharing checks (`selftest.log` written next to the exe)
- `ControlCentre.exe --render out.png [width height] [edit|gallery|editor|mixer|bluetooth]`: render an offscreen PNG preview
- `ControlCentre.exe --gputest out.png`: render a Direct3D 11 shader glass test PNG
- `ControlCentre.exe --livetest out.txt`: benchmark live GPU backdrop FPS, CPU usage, and capture exclusion

## Licence
The code is under the [MIT licence](LICENSE). The bundled Inter font has its own [SIL Open Font License](fonts/LICENSE.txt).
