# Local combined build

Run `powershell -ExecutionPolicy Bypass -File tools/build-local.ps1` from a checkout with Rust installed.
The output is `~/Downloads/WacOS-Test/WacOS.cmd`.

- 1 starts the combined shell after asking the running WacOS shell to exit normally.
- 2 opens the Bluetooth panel by itself.
- 3 opens Quick Look with Live Text; dropping an image onto the launcher also works.
- 4 opens the combined System Settings.

The package includes Displays, native network settings, VPN/firewall, app audio, Night Shift, Bluetooth, Live Text, calendar TZID/RRULE, import-filter, ZIP and wallpaper fixes. It keeps the fixes already present in build-68. Existing installed apps provide the unchanged runtime files. Replaced test binaries are kept under `previous/`; the installed WacOS files and user settings are preserved.
