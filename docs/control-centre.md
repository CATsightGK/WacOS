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
