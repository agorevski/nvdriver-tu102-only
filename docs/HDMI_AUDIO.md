# HDMI/DP audio (PCI function 1)

HDMI/DP audio ELD and stream mute are wired through NV0073 RM controls (PR #1663, `ed1243e4`).
No TU102 audio measurement has been recorded yet.

## How the pieces fit

A display GPU usually exposes an HDA (High Definition Audio) controller as PCI function `.1`
(for example `10de:10f7` on TU102). Linux drives it with `snd_hda_intel` and
`snd_hda_codec_hdmi`, not with `nvidia_rs`. The audio samples travel inside the HDMI/DP link that the
display side drives, so the display driver must:

1. bring up the link (mode set and scanout on a head/SOR),
2. enable audio on that link,
3. report the sink to the codec: presence detect plus the ELD (EDID-Like Data, the sink's audio
   formats taken from its EDID). `snd_hda_codec_hdmi` reads it as `/proc/asound/cardN/eld#P.D`.

NVIDIA's public description: <https://download.nvidia.com/XFree86/gpu-hdmi-audio-document/>.
The public RM control interface names the last two steps `NV0073_CTRL_CMD_DFP_SET_ELD_AUDIO_CAPS`
(`0x731144`) and `NV0073_CTRL_CMD_DFP_SET_AUDIO_ENABLE` (`0x731150`) in `ctrl0073dfp.h`.

## Measurements

Collected with `tools/hda_audio_probe.py` and a phase script that rebinds `snd_hda_intel` around
`nvidia_rs` load and unload. Phases:

| Phase | State |
|---|---|
| nodrv | `nvidia_rs` unbound and unloaded, `snd_hda_intel` probed |
| core-hot | `nvidia_rs` loaded (`tools/dev_reload.sh`) while `snd_hda_intel` stays bound |
| core | `snd_hda_intel` re-probed with `nvidia_rs` loaded |
| drm | plus `nvidia_rs_modeset virtual_display=0` and `nvidia_rs_drm modeset=1 fbdev=0` |
| drm-mode | during a `modetest -s` attempt on the first connected connector |
| undrm | DRM and modeset modules removed |
| reload | full `nvidia_rs` reload with `snd_hda_intel` bound |

Per-card results are recorded per phase in this table format: fn .1 driver, codec, pins, ELD entries
(present / valid), PCM playback status, HDA errors and kernel BUG/WARN lines.

## Running the probe

```sh
# snd_hda_intel must be loaded and bound to function .1
python3 tools/hda_audio_probe.py --bdf 0000:01:00.0 --summary
sudo python3 tools/hda_audio_probe.py --bdf 0000:01:00.0 --pcm-test   # JSON, plays 1 s of silence per PCM
```

`--pcm-test` needs root or membership in the `audio` group; without it `aplay` fails with
`Cannot get card index`. The probe only reads `/sys` and `/proc` and opens PCMs for playback.
