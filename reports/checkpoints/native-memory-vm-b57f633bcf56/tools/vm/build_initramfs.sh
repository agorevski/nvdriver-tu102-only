#!/bin/sh
set -eu
ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/../.." && pwd)
OUT="$ROOT/target/vm"
FS="$OUT/root"
mkdir -p "$FS/bin" "$FS/dev" "$FS/proc" "$FS/sys" "$FS/tmp"
cp /usr/bin/busybox "$FS/bin/busybox"
cp "$ROOT/target/vm-module/nv_rs_edu_test.ko" "$FS/test.ko"
sudo -n cat "/boot/vmlinuz-$(uname -r)" > "$OUT/vmlinuz"
if [ ! -e "$FS/dev/console" ]; then sudo -n mknod "$FS/dev/console" c 5 1; fi
cat > "$FS/init" <<'INIT'
#!/bin/busybox sh
/bin/busybox --install -s /bin
mount -t proc proc /proc
mount -t sysfs sysfs /sys
mount -t devtmpfs devtmpfs /dev
echo NV_RS_VM_START
for irq_mode in 2 4; do
    if insmod /test.ko irq_allowed=$irq_mode; then
        echo NV_RS_VM_MODULE_LOADED_$irq_mode
        if rmmod nv_rs_edu_test; then echo NV_RS_VM_CLEAN_UNLOAD_$irq_mode; else echo NV_RS_VM_UNLOAD_FAIL_$irq_mode; fi
    else
        echo NV_RS_VM_MODULE_FAIL_$irq_mode
    fi
done
sync
poweroff -f
INIT
chmod +x "$FS/init"
(cd "$FS" && find . -print0 | cpio --null -o -H newc 2>/dev/null | gzip -n -1 > "$OUT/initramfs.cpio.gz")
