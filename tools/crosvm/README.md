# Pinned Windows `crosvm` Build Inputs

AegisDroid builds `crosvm.exe` from `google/crosvm` commit `80376d9fc557e3d6a43de84f43a93e49e535d5dd` because upstream does not publish prebuilt Windows releases.

## Patches (BSD-3-Clause)

The four patch files in this directory come from `rakamhndra/serapis/tools/crosvm/` and patch `google/crosvm` sources under their existing BSD-3-Clause license:

- `0001-windows-2d-presenter-followup.patch` — adds CPU 2D presenter (`StretchDIBits` + `WM_APP_PRESENT`), fixes missing `host_display_sender.send` when `vulkan_display` is disabled, and shows the display window.
- `0002-windows-multi-display.patch` — removes the Windows-only single-display guard.
- `0003-windows-per-scanout-touch-device.patch` — derives multi-touch dimensions per scanout display.
- `0004-windows-virtio-input-nonblocking-read.patch` — handles `WouldBlock` (`ERROR_NO_DATA`) on non-blocking Windows named pipes.

These patches are build inputs only and remain governed by `google/crosvm`'s BSD-3-Clause license, not AegisDroid's Apache-2.0 license.

## Build Flags

```powershell
pwsh -File tools/crosvm/build-crosvm-windows.ps1 -OutDir staged-crosvm
```

Feature set:
`--no-default-features --features "audio,balloon,document-features,gpu,qcow,usb,libvda-stub,virtio_wl,whpx,composite-disk"`

`net` and `slirp` are intentionally omitted because Windows `net_util` slirp fails on this pin. See `docs/architecture.md` for runtime flag rules (`run-mp`, no `--virtio-snd`, no `--shared-dir`, named pipes, GPT `frp` partition).
