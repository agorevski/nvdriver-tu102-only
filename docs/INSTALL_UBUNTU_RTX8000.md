# Quick guide: nvdriver on Ubuntu with a Quadro RTX 8000

This is an experimental, compute-only setup for x86-64 Ubuntu with a single NVIDIA GPU, the Quadro RTX 8000.
It replaces the NVIDIA **kernel** driver with `nvidia_rs.ko`; keep the stock driver packages installed for
rollback and keep the matching NVIDIA userspace libraries for CUDA. For other setups, see [INSTALL.md](INSTALL.md).

## Before you start

- **What worked:** CUDA kernels and byte-checked memory transfers on two TU102 RTX 8000s passed through to
  one QEMU/KVM guest (VFIO), with NVIDIA userspace **580.196.07** and the R580 GSP configuration below.
  The [field report](FIELD_REPORT-rtx-8000-tu102-vfio.md) covers a specific build, not a retest of the rebased code.
- **Not verified by that test:** bare-metal Ubuntu, `nvidia-smi`, display, graphics, NVLink or peer-to-peer.
- **Have a way back in:** if this GPU drives your monitor, the screen may stay blank after reboot. Test SSH
  access first, or have a console on integrated graphics and know how to reach Ubuntu recovery mode.

## 1. Confirm your card

```sh
sudo apt update
sudo apt install -y pciutils
lspci -Dnn -d 10de:
```

Lists your NVIDIA devices. Look for `[10de:1e30]` (or `[10de:1e78]`) and note the address at the start of the line,
for example `0000:01:00.0`. This is your **BDF**.

```sh
lspci -vnn -s 0000:01:00.0 | grep -i subsystem
```

Use your own BDF in this and later commands. The product table identifies these RTX 8000 combinations:

| PCI device | Subsystem |
|---|---|
| `10de:1e30` | `10de:129e` (tested), `1028:129e` or `103c:129e` |
| `10de:1e78` | `10de:13d8` |

These device IDs are shared with other products; don't use the device ID alone.

## 2. Install the build tools

```sh
sudo apt install -y build-essential git curl python3 binutils kmod zstd mokutil psmisc \
  linux-headers-"$(uname -r)"
```

Installs the compiler, headers for the running kernel and script helpers. `psmisc` supplies `fuser` for
the uninstaller's optional live-unload checks. If the build asks for `pahole`, install `dwarves`.

```sh
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y
. "$HOME/.cargo/env"
```

Installs Rust. The repository pins the exact version, and it downloads on first use.

```sh
git clone https://github.com/nvdriver/nvdriver.git
cd nvdriver
rustc --version
```

Gets the source and fetches the pinned Rust toolchain. Run every later command from this `nvdriver` folder.

## 3. Check Secure Boot

```sh
mokutil --sb-state
```

- `SecureBoot disabled`: go to step 4.
- `SecureBoot enabled`: the installer needs the private key `/var/lib/shim-signed/mok/MOK.priv` and an
  enrolled certificate `/var/lib/shim-signed/mok/MOK.der`. Check the certificate with
  `mokutil --test-key /var/lib/shim-signed/mok/MOK.der`. If it says the key is already enrolled, continue.
  Otherwise create a key if you don't already have one, then request enrollment:

  ```sh
  sudo update-secureboot-policy --new-key # only if you don't have this key pair
  sudo mokutil --import /var/lib/shim-signed/mok/MOK.der
  ```

  Then reboot and choose **Enroll MOK** on the blue screen.
- If you can't determine the Secure Boot state from `mokutil --sb-state`, stop. The installer skips signing
  if it doesn't see `SecureBoot enabled`; an enforcing kernel may then refuse the modules.

## 4. Match NVIDIA userspace and firmware

```sh
readlink -e /usr/lib/x86_64-linux-gnu/libcuda.so.1
```

For this walkthrough, keep the stock packages and use matching NVIDIA userspace **580.196.07**. The command
above checks the usual Ubuntu CUDA library path; it should end in `libcuda.so.580.196.07`. A package name
containing `580` is not enough. If you have a different version or the command prints nothing, check your
installed NVIDIA packages before proceeding. This walkthrough does not cover switching userspace versions.

The RTX 8000 needs `gsp_tu10x.bin`. The driver tries the stock firmware path
`/lib/firmware/nvidia/580.196.07/gsp_tu10x.bin` first, then the retained path
`/usr/lib/firmware/nvdriver/580.196.07/gsp_tu10x.bin` if the stock image is absent.
Check both locations (the wildcard also shows compressed files; a missing location is OK):

```sh
ls /lib/firmware/nvidia/580.196.07/gsp_tu10x.bin* \
   /usr/lib/firmware/nvdriver/580.196.07/gsp_tu10x.bin*
```

If neither location has the matching firmware:

1. Follow [Install on the host](GSP_FIRMWARE.md#install-on-the-host), changing the example's `version=` line
   to `version=580.196.07`. It downloads the
   [matching x86-64 release](https://github.com/nvdriver/nvdriver-firmware/releases/tag/linux-v580.196.07),
   checks its SHA-256, and extracts it in a private root-owned directory.
2. The last line of that example runs `tools/install_gsp_firmware.py --destdir /` with the extracted
   directory as its argument. It verifies the manifest and installs both GSP images in the retained path.
   Don't substitute or rename firmware from another version.

## 5. Install (staged for the next boot)

```sh
LOAD_DESKTOP_KMS=0 MODPROBE_ARGS="runtime_engines=1 pci_target=* driver_version=580.196.07 gsp_abi=580" \
  ./install.sh --boot-only
```

The installer builds the modules, signs them if Secure Boot is on, and stages the switch without unloading or
binding a GPU now. At boot it blocks stock `nvidia` and `nouveau` system-wide. `LOAD_DESKTOP_KMS=0` leaves
the standalone display modules out of boot autoload. Keep `runtime_engines=1 pci_target=*` in the options:
`MODPROBE_ARGS` replaces the default options, and `pci_target=*` targets all supported NVIDIA GPUs.

Leave `AUTOLOAD`, `CONFIGURE_MODPROBE` and `UNLOAD_STOCK` at their standalone defaults. `--boot-only`
requires `AUTOLOAD=1 CONFIGURE_MODPROBE=1` and skips the live unload even though `UNLOAD_STOCK` defaults to
`1`. Setting `UNLOAD_STOCK=0` by itself also defaults `AUTOLOAD` to `0`. Don't use a live `AUTOLOAD=0`
trial for this walkthrough: it can still try to unload the running stock driver.

Continue only after seeing `nvdriver staged for kernel ...; the running driver was not changed.`

## 6. Rebuild the initramfs and reboot

```sh
sudo update-initramfs -u -k "$(uname -r)"
```

The installer does not rebuild the initramfs. This command updates the running kernel's early-boot image
so it doesn't use stale modprobe rules if Ubuntu loads GPU modules from it. If the rebuild succeeds,
reboot into that same kernel.

## 7. Check that it worked

```sh
./install.sh --verify 0000:01:00.0
```

This reads PCI information only; it opens no GPU devices. Expect `0000:01:00.0: nvidia_rs` and exit status 0.
If it reports another driver, an unbound device or a missing GPU, stop here and check the kernel log.

```sh
lsmod | grep nvidia_rs
sudo dmesg | grep -i nvidia_rs | tail -n 30
```

The first command confirms the module is loaded. The second shows its latest kernel messages, which are where
errors appear.

## 8. Try a CUDA workload

Run a small, trusted CUDA program you already have. The default install sets up standard device names via
`nvdriver-devnodes.service`; if they aren't available, check `systemctl status nvdriver-devnodes.service`.
`/sys/module/nvidia/initstate` alone doesn't identify the owner of the device nodes.

If the Rust device nodes exist but the standard aliases don't work, try the launcher. Use your BDF and
replace `./my-cuda-program` with your own executable. The launcher needs root to create a private mount
namespace; `--user` runs the workload as your regular user.

```sh
sudo python3 tools/rmapi_namespace_launcher.py --user "$(id -u):$(id -g)" \
  --gpu-node 0=/dev/nvidia-rs-rmapi-gpu0 --bdf 0=0000:01:00.0 -- ./my-cuda-program
```

## After an Ubuntu kernel update

This install does not register with DKMS. A new kernel can boot without a driver for the card: nvdriver
has not been built for it and the stock blacklist stays in place. Keep your recovery access, boot into
the new kernel, install its headers as in step 2, then repeat steps 5–7 with the same options.

## Undo: go back to the stock NVIDIA driver

```sh
UNLOAD=0 ./uninstall.sh
```

This removes the script-installed modules for all kernels and the installer-managed boot settings,
without trying to unload the running modules. If you removed the stock packages, restore them first.
Remove any separate blacklist you added yourself. Once uninstall succeeds, update all existing initramfs images (including
images for older kernels you might boot) and reboot only after it succeeds:

```sh
sudo update-initramfs -u -k all
```

## Troubleshooting

| Problem | What to do |
|---|---|
| Blank screen after reboot | Log in over SSH or from recovery mode and follow [Undo](#undo-go-back-to-the-stock-nvidia-driver). |
| Build fails | The running driver was not swapped. Check the headers for the running kernel and the build error. |
| Kernel log reports a signing or key error | Check the certificate enrollment in step 3 and rerun step 5 before rebuilding the initramfs. |
| Kernel log reports missing `gsp_tu10x.bin` | Check the paths and release in step 4. |
| Userspace version warning or CUDA error 803 | Check the installed NVIDIA library versions and the explicit driver options in steps 4–5. |

## More detail

- [INSTALL.md](INSTALL.md): all distros, every installer option, upgrades and troubleshooting.
- [FIELD_REPORT-rtx-8000-tu102-vfio.md](FIELD_REPORT-rtx-8000-tu102-vfio.md): what was actually tested on the RTX 8000.
- [GSP_FIRMWARE.md](GSP_FIRMWARE.md): where the driver looks for firmware, and how to install a verified copy.
- [PARITY_AND_UNLOCKS.md](PARITY_AND_UNLOCKS.md): current support status by GPU family.
- [Testing in a VFIO VM](INSTALL.md#testing-safely-without-risking-your-host-desktop-vfio-vm): an alternative to bare-metal installation.
