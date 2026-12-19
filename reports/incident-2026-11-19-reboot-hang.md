# Incident 2026-11-19: reboot hang after a PCI reset rehearsal

Evidence category: original-driver observation and system logs. No `nvidia_rs` code was loaded.
All times UTC, from `journalctl -b -1` on geodd03 and the pstore record
`/var/lib/systemd/pstore/7709781018638/dmesg.txt`.

## Timeline

| Time | Event | Source |
|---|---|---|
| 07:25:46 | `0000:b3:00.0` unbound from the original driver, `echo 1 > .../reset` (method `bus`, returned 0 in 0.2 s), rebound at 07:25:47 | kernel log, session transcript |
| 07:27:57 | Original driver's first open fails after about 130 s; NULL dereference in `_nv028263rm`, reached from `_nv000790rm` -> `_nv000842rm` -> ... -> `_nv028312rm` -> `_nv028311rm`, in kernel thread `nv_open_q` (PID 920) | kernel log, pstore |
| 07:27:57 onward | `nvidia-smi` and six `nv_open_q` threads in state `D`; every GPU open blocks | `ps` in the session |
| 07:45:24 | `sudo reboot` issued; systemd logs `Stopping Session 4 of User geodd...` and nothing else, ever | journal |
| 07:45:49 | logind: `Failed to abandon session scope, ignoring: Connection timed out` | journal |
| 07:48:59, 07:51:48 | logind: `Failed to start session scope ...: Connection timed out` (new logins) | journal |
| 08:17:01 | cron hourly job still runs | journal |
| 08:35:25 | last journal entry (sshd); machine power cycled, next boot 08:37:08 | journal |

## What is established

- The reset left the GPU in a state the original driver could not initialize, and the original
  driver's failure path crashed. This is a defect in the original driver's cleanup, triggered by
  our reset.
- The reboot request was accepted, and systemd PID 1 stopped making progress within seconds:
  it logged the start of stopping session 4 and never logged the 90-second stop timeout that it
  logged in the successful reboot of 2026-11-18 (`session-24.scope: Stopping timed out. Killing.`
  then `Still around after SIGKILL. Ignoring.`). logind's D-Bus calls to PID 1 timed out from
  25 seconds on. So PID 1 was blocked inside the kernel, not waiting on a unit timeout.
- The rest of userspace stayed alive for 50 minutes. A kernel-level restart was therefore still
  possible from an existing root shell.

## What is not established

- The kernel wait PID 1 was blocked in. No hung-task warning, sysrq dump or crash dump exists:
  the hung-task detector logged nothing in either incident, `kdump` is not installed, and pstore
  holds only the oops.
- Why this differed from 2026-11-18, when a normal reboot worked with a stuck `nvidia-smi` in the
  same kind of session. Known differences: this time the crashed task was the driver's own
  `nv_open_q` kernel thread, during first open after a rebind, and seven tasks were stuck instead
  of one process.
- Hypotheses, untested: (a) PID 1 touched a `/proc` entry or cgroup state of a stuck task that
  needs a lock the dead thread's context still held; (b) PID 1 signalled or reaped a task whose
  exit path enters the driver. Settling it needs PID 1's kernel stack at the time
  (`tools/emergency_reboot.sh --capture` records it).

## Contributing decisions

- The reset rehearsal was proposed by the assistant as a recovery test and approved by the user.
  Its listed risk was "that GPU could stay unusable until a reboot"; the actual blast radius was
  all eight GPUs and then the whole machine.
- The assistant's instructions after the oops said "reboot the machine" without warning that a
  normal reboot can hang when the driver is in this state, and offered no emergency path.
- The machine has no hardware watchdog configured, no `ipmitool`, and no `kdump`.

## Changes made

- `CLAUDE.md` in the repository root: rules for agents (no sysfs resets, no reboots by agents,
  health checks before GPU work, what to tell the user after an oops).
- `tools/emergency_reboot.sh`: evidence capture and a sysrq restart that bypasses systemd.
  Syntax-checked only; it has not been run.
- `HANDOFF.md` and the assistant's memory record the lesson.

## Hardening applied 2026-11-19 (the user approved all three options)

- Watchdog: `ipmi_watchdog` loaded at boot (`/etc/modules-load.d/ipmi_watchdog.conf`, action reset in `/etc/modprobe.d/ipmi_watchdog.conf`), systemd `RuntimeWatchdogSec=10min` and `RebootWatchdogSec=10min` (`/etc/systemd/system.conf.d/10-watchdog.conf`). Verified: BMC timer "Started/Running", action "Hard Reset", and a refresh by systemd was observed (countdown 444 s -> 594 s). It has not been seen to fire.
- Oops handling: `/etc/sysctl.d/90-panic-on-oops.conf` sets `kernel.panic_on_oops=1`, `kernel.panic=30`. Applied; not exercised.
- Crash dumps: `kdump-tools` installed, `crashkernel=512M-:512M` in `/etc/default/grub.d/kdump-tools.cfg` (original saved beside it), `update-grub` run. Inactive until the next boot.
- BMC: `ipmitool` installed; `tools/emergency_reboot.sh` falls back to `ipmitool chassis power reset`. Noted, not changed: chassis power-restore policy is `always-off`.
- Interaction to remember: a kdump capture does not pet the watchdog, so it has between 5 and 10 minutes before the BMC resets the machine.
