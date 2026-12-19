# Automatic Per-GPU Calibration & Fault Ratchet (`nvdriver-tune`)

`nvdriver-tune` is a pure-Rust, zero-dependency companion binary (`src/tools/nvdriver-tune`) installed alongside `nvidia_rs` by `./install.sh` (disable with `AUTO_TUNE=0 ./install.sh` or `NVDRIVER_AUTO_TUNE=0 ./install.sh`).

## Quadro RTX 8000 (TU102): opt-in VF offsets

`AUTO_TUNE=1` installs the watcher. It does **not** authorize an overclock.
Only RTX 8000 boards with PCI ID `10de:1e30` and subsystem `129e` from
NVIDIA, Dell or HP are eligible. The same GPU ID without the matching
subsystem can be an RTX 6000. Cards owned by VFIO or the stock driver are
not eligible. This path never writes HBM PLLs, voltage, power or P-state controls.

After installing, set the following keys in `/etc/default/nvdriver-tune`
as unquoted decimal MHz **offset ceilings**, not absolute clock speeds.
Use a limit you have approved for every eligible board. Start with one domain.

```ini
NVDRIVER_AUTO_TUNE=1
NVDRIVER_TU102_CORE_MAX_MHZ=0
NVDRIVER_TU102_MEM_MAX_MHZ=0
```

Missing, invalid and zero limits leave that domain at stock. The installer
rewrites this file on explicit opt-in, so review limits after reinstalling.
Restart `nvdriver-tune.service` to reload it. Inspect `nvdriver-tune status`
and `journalctl -u nvdriver-tune.service`. For a single-card trial, stop the
watcher and use `nvdriver-tune calibrate --gpu <BDF>` with the same settings.
The service needs root and a live driver with working telemetry. Calibration
can destabilize the machine even within firmware limits. Use an isolated
maintenance window with independent recovery access.

The tuner checks the live UUID against NVML, saves the VBIOS version,
honors manual module offsets, and requires per-device NVML bounds and
offset readback. It compares half and full bounded offsets to stock with the
CUDA verification probes. A candidate must improve active clock and verified
throughput in each tuned domain. This is not an inference performance guarantee.
Unsupported controls or missing telemetry never count as successful calibration.

Before changing offsets it journals the pair in `tu102_vf_mhz`. Unfinished
trials and attributed Xid faults require verified rollback to zero, not
automatic replay. A changed board or VBIOS cannot inherit a cached overclock.
To return to stock, stop the watcher, set both limits to zero and run
`nvdriver-tune reset --gpu <BDF>` as root before disabling the service.
Do not delete a pending recovery record. Hardware support for the NVML
setters/readback and performance on TU102 still require physical validation.

## Shared safeguards

1. **Crash-safe journal:** before raising an offset pair, `nvdriver-tune` atomically writes
   (`open parent dir` + `write` + `fsync` + `rename` + `dir fsync`) the pending pair to
   `/var/lib/nvdriver/profiles.conf`. A pending pair found later is rolled back to zero
   (verified by readback), never replayed.
2. **Live `/dev/kmsg` fault rollback:**
   - In `watch` mode (run by `nvdriver-tune.service` at `Nice=19` / `IOSchedulingClass=idle`), `nvdriver-tune` requires `/dev/kmsg` access and tails `NVRM: Xid` (`PCI:` and `GPU:0x...` forms for Xids `13`, `48`, `63`, `64`, `94`, `95`).
   - Unattributed faults are never guessed onto a board.
   - When an attributed RTX 8000 faults under a real workload, `nvdriver-tune` journals the demotion durably first and then rolls that card's offsets back to zero.
3. **Respects manual overrides and opt-out:**
   - Explicit `gpc_clk_offset_mhz` / `mem_clk_offset_mhz` settings in `/etc/modprobe.d/*.conf` are detected and left untouched.
   - Set `NVDRIVER_AUTO_TUNE=0` in the environment, in `/etc/default/nvdriver-tune` (canonical `KEY=VALUE` lines with optional matching quotes; no inline comments), or run `AUTO_TUNE=0 ./install.sh` / `NVDRIVER_AUTO_TUNE=0 ./install.sh` to opt out. The installer persists explicit opt-outs to `/etc/default/nvdriver-tune`, preserves them on plain reinstalls, and stops and verifies `nvdriver-tune.service` is disabled (aborting if an existing unit cannot be disabled).

## CLI commands

```sh
nvdriver-tune status                        # Inspect discovered GPUs, live telemetry, and saved profiles
sudo nvdriver-tune apply                    # Re-apply saved VF offsets immediately
sudo nvdriver-tune calibrate [--gpu BDF|ID] # Calibrate unprofiled idle board(s) (add --force to redo)
sudo nvdriver-tune watch [--gpu BDF|ID]     # Daemon mode (used by nvdriver-tune.service)
sudo nvdriver-tune reset [--gpu BDF|ID]     # Roll back VF offsets and clear saved profile(s)
```
