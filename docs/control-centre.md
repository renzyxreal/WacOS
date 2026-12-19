# Rust Control Centre

The maintained Control Centre is `rust-teste/shell/src/central.rs`. Device actions,
input dispatch and saved layouts remain there. Golden Gate appearance is split
across `central_material.rs` and `central_electron_{skin,optics,scene,native,gpu}.rs`;
`central_electron_gpu.hlsl` implements the live GPU material. CPU optics remain the
photo comparison reference. Reduced transparency retains the existing fallback.

Live refraction consumes clean Direct3D textures from `backdrop_rg.rs`.
`central_desktop_capture.rs` captures a private DWM desktop visual, including the
complete native and WacOS shadow layers, directly into GPU textures. The private
host stays outside every monitor and does not receive focus or input. Control
Centre is excluded from this scene only; normal screenshots retain the panel.

The opaque wallpaper must stay below the window scene. With a null reference,
DirectComposition's `AddVisual` places `FALSE` above all siblings and `TRUE` below
all siblings ([API contract](https://learn.microsoft.com/en-us/windows/win32/api/dcomp/nf-dcomp-idcompositionvisual-addvisual)).
Reversing these values hides app pixels behind wallpaper. The passive diagnostic
below compares both app interiors and exposed shadow pixels against independent
window and monitor captures, so this regression cannot pass as a shadow fix.

The first valid frame is awaited while hidden. The latest frame replaces older
frames instead of queuing them; notifications share the existing selected-rate
budget and the 30 Hz battery-saving limit. GPU textures are copied before capture
buffers can be recycled. Capture closes off the UI thread. Window movement and
stacking events update the scene within the same frame budget. Existing latency
tracing follows the native frame's capture, arrival and GPU-copy timestamps.
Cold openings wait for a valid native frame before publishing either layer; an
unavailable native capture selects the fallback once after a bounded warmup.
An incomplete native frame retains the last published texture and generation; it
does not select the legacy background for one frame. Valid padded surfaces copy
only the complete monitor region. Focus and position events from the already
excluded local Control Centre windows do not rebuild the native scene. Polling
also reuses unchanged window layouts; native material does not duplicate the legacy
background composition, while legacy fallback captures remain available.
During scene changes a full-size capture can briefly lose the window layer.
The desktop thumbnail uses alpha 254 so a one-pixel staging read at an opaque
window interior can detect that gap. The check runs for 100 ms after a scene
change and holds the last complete frame for up to 50 ms. With no eligible
window the desktop is accepted immediately.
Native frames use a separate coalesced wakeup with at most one unacknowledged
panel update. They retain the selected-rate/battery budget without waiting for
legacy composition; the menu bar, Dock and fallback retain their own updates.

Optional DWM interfaces are resolved dynamically. Unsupported systems or blank
captures retain the per-window scene, including known shadow layers with correct
alpha and stacking order. Shadow captures keep their separate content budget.
`WACOS_CC_NATIVE_SCENE=0` forces this fallback for process-only troubleshooting.
Reduced transparency retains its existing fallback. Scene filters and group
shadows remain cached independently of control deformation.

`anim.rs::control_entry` animates individual controls while surrounding diffusion
stays stationary. `control_exit` uses separate ink, face, rim and optical curves
with a 267 ms tail. Visible opening/closing paints use one display-clock owner
and a shared frame timestamp for geometry, glass and ink; capture updates remain
immediate after the transition settles. Cold opens hold both layers hidden at phase
zero until the native material is ready and its initial compositor commit completes.
The visible clock starts at that handoff; both windows change visibility in one
batch. Closing waits for the final material commit before hiding. Transition tags
reject delayed callbacks from cancelled openings or closings.
Closing during entry retains the current
control position when changing its stretch anchor. The complete sample margin is prepared while hidden; hiding
also resets compositor-root opacity before restoring the fallback material. The
optical background uses layered/transparent input styles so pointer movement and
clicks pass through its padded shadow region to other processes. The original
input styles are restored on hide; the foreground controls keep their hit targets.

The shared backdrop also supports the upstream GPU material. Continuous-corner
pieces retain their exact contour map; the general shader uses circular arcs.
Bluetooth refresh/debounce and display-change handling remain independent of the
Control Centre frame clock and its native material.

Wi-Fi, Bluetooth, Focus, Display and Sound expand from the complete source card
with one 250 ms phase for every edge and content exposure. Their visible clock
starts after layout and positioning, without an extra zero-progress frame; capture
notifications do not
paint between animation ticks. Sound output enumeration runs in a coalesced
background request and uses the cached list while refreshing. Reduced motion and
photo rendering retain immediate detail geometry.

The upstream integration retains synchronous menu-capture readiness, custom accent
colours and GPU recovery. Native material caches are invalidated when the UI device
generation changes.

This appearance is opt-in: `central_refracao=1` (Settings > Transparency and Effects >
"Control Center with refraction"), off by default and available in Golden Gate only.
`central.rs::skin_on` is its single switch; with it off, every theme draws the stock
Control Centre. Photo mode takes `--ajuste=central_refracao=1`. Tahoe keeps the metrics measured from macOS 26 and, with "liquid
animations" (`vidro_animacoes`), the rust-glass material; `liq_on` is always false
while the skin is on, so the two materials never share a frame. When the native
scene is unavailable in Golden Gate, the modules fall back to rust-glass in its dark
tone, because the skin's text is always white. The Edit Controls pill follows its
translated label (`edit_pill`, used by both glass and ink) and is hidden while editing.

The glass follows the Liquid Glass slider in Settings > Appearance (`vidro_tinta`).
`glass_strength` turns it into two values: the left half removes the grey coating and
sharpens the image behind the glass, the right half fades in a solid grey. The middle
(0.5) is the original material. The HLSL repeats the same equations, so change both.
The solid grey is dark in light mode too, because the labels are always white.

The symbols are WacOS's own, at the same sizes as the stock panel. No icon artwork is
built into the skin.

## Verification

Run `cargo test --manifest-path rust-teste/Cargo.toml -p wacos-shell` with the
filters `central`, `control_exit_tests` and `refraction_tests` for the targeted
material, animation and frame-rate tests. Compilation and unit tests do not
establish live compositor or input correctness.

`--check-control-centre-scene=<report.json>` performs a passive off-screen GPU
check without full-shell startup, input hooks, settings writes, focus changes or
visible windows. It checks opaque app pixels and exposed shadow pixels against
independent captures. Borderless capture is required; it never requests a capture
permission or shows a capture border. Exit 0 means both comparisons passed; exit
1 means a mismatch or insufficient exposed shadow samples; exit 2 means the check
could not run. Keep a regular, non-maximized app in front for useful shadow samples.
Compilation and these checks still require a final visible test in full WacOS.

Process-only diagnostic modes (no installation required):

- `--test-control-centre`: isolated interactive panel.
- `--demo-control-centre`: discoverable panel in the full shell, with normal
  focus-loss dismissal.
- Photo mode with `--central-gpu`: offscreen GPU rendering;
  `--referencia-central` or `--referencia-central-ponte` supplies comparison-only
  device states. These flags do not change device settings.
- `WACOS_CC_TRACE=1`: stage timings and frame-clock diagnostics.
- `WACOS_CC_OPEN_HOLD_MS=<milliseconds>`: hold an opening phase for inspection.
- `WACOS_CC_GPU_PROBE=<JSON path>`: exercise moving GPU input, cached deformation
  and transparent dismissal. Inspect errors as well as the resulting image;
  photo rendering can fall back when GPU rendering fails.

`WACOS_CC_LATENCY=1` enables process-only capture/CPU queue timings and
nonblocking GPU-completion queries. Capture timestamps use the compositor clock;
GPU completion is sampled and is an upper bound, not a measurement of physical
display latency. The normal rendering path does not allocate these queries.

`WACOS_CC_ANIMATION_TRACE=1` records visible transition paint times for repeated
opening/closing comparisons. It is off by default.

A completed Golden Gate exit commits zero opacity for glass and ink together.
When that commit succeeds and the same native scene supplies a validated
frame, opening can reveal the transparent starting pose without waiting for
another compositor acknowledgment. Cold opens, interrupted exits, reduced
motion and fallback rendering keep the usual show barrier. Pending commits
suppress redundant paints. Device queries start after the initial paint attempts.

Rapid reopen keeps a validated native capture for at most two seconds after
hiding, capped at 30 Hz while hidden and detached from panel redraws. Reuse
requires unchanged monitor bounds and matching window/exclusion topology.
When foreground changes settle after dismissal, the parked scene updates
without extending its lifetime. Reuse then requires a frame newer than the
update. The latest surface is validated again before reveal. Expiry, display changes,
GPU recovery and full material cleanup release it. The obsolete 300 ms toggle
suppression is removed; interrupted exits and queued veil dismissals retain
the transition epoch checks.

`WACOS_CC_REOPEN_PROBE=1` enables read-only `ShellCentralProbeState` IPC for
full-shell timing checks (state, lifecycle timestamps and capture identity).
It is disabled by default and does not expose captured pixels.


Motion uses critically damped springs for control entry, optical materialisation
and expanded-card geometry. Opening settles within 320 ms. Text starts eight
milliseconds after the glass, with the same spring response. Dismissal preserves
the interrupted material value and velocity and reaches full transparency at
267 ms. These are tuned approximations of Apple's published motion principles,
not measured macOS constants. The validated-frame and transparent-commit gates
remain in effect.

Live Golden Gate controls draw their optical bitmap and ink in one Composition
drawing surface and one EndDraw. The original transparent control HWND remains
responsible for hit testing. Pending capture retains the whole previously drawn
frame, including labels, rather than advancing ink independently of the glass.
Fallback and photo rendering keep their existing surface paths.



An optional process-only WACOS_CC_SYMBOLS_DIR directory supplies local SVG
symbols by the existing control symbol names, or by the short alias of the same
drawing (`next`, `previous`, `pause`, `output`, `speaker`, `appearance.active`).
It takes precedence over the installed symbol set. Missing files retain the existing icon. External icon
files and fonts are not bundled with the shell or added to Git.

Local icon overrides also accept PNG alpha masks. They retain the original image shape, use the existing control tint and opacity, and remain cached with the drawing device.
