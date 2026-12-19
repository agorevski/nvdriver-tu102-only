"""Offline check of the RM-event kick on nv_rs_rmapi_lock release.

Compiles nv_rs_rmapi_lock_release, nv_rs_rmapi_engine_events_on_unlock and
nv_rs_rmapi_events_retry_fn from kernel-open/nvidia/rmapi_node.c against mock
kernel helpers. A GA10x IRQ thread that finds the lock held leaves its event
slots pending and calls nv_rs_rmapi_engine_events_on_unlock; the retry work
must then be queued at once by whichever side runs second: the holder's
release (it sees the flag) or the thread (it sees the lock free). The threaded
case races the two sides for many rounds and requires a kick in every round.
"""

import os
from pathlib import Path
import re
import subprocess
import tempfile
import unittest


ROOT = Path(__file__).resolve().parents[2]
SOURCE = ROOT / "kernel-open/nvidia/rmapi_node.c"

FIXTURE = r"""
#include <assert.h>
#include <pthread.h>
#include <stdatomic.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>

typedef uint32_t u32;
typedef struct { _Atomic int counter; } atomic_t;
#define ATOMIC_INIT(v) { (v) }
#define atomic_read(a) atomic_load_explicit(&(a)->counter, memory_order_relaxed)
#define atomic_set(a, v) atomic_store_explicit(&(a)->counter, (v), memory_order_relaxed)
#define atomic_set_release(a, v) atomic_store_explicit(&(a)->counter, (v), memory_order_release)
#define smp_mb() atomic_thread_fence(memory_order_seq_cst)
#define smp_load_acquire(p) __atomic_load_n((p), __ATOMIC_ACQUIRE)
#define unlikely(x) __builtin_expect(!!(x), 0)
#define ARRAY_SIZE(a) (sizeof(a) / sizeof((a)[0]))
#define NV_RS_RMAPI_MAX_GPUS 4
#define msecs_to_jiffies(ms) (ms)

struct mutex { _Atomic int locked; };
static struct mutex nv_rs_rmapi_lock;
static int mutex_trylock(struct mutex *m)
{
    int expected = 0;
    return atomic_compare_exchange_strong(&m->locked, &expected, 1);
}
static void mutex_lock(struct mutex *m) { while (!mutex_trylock(m)) {} }
static void mutex_unlock(struct mutex *m) { atomic_store_explicit(&m->locked, 0, memory_order_release); }
static bool mutex_is_locked(struct mutex *m) { return atomic_load_explicit(&m->locked, memory_order_relaxed); }

struct work_struct { int unused; };
struct delayed_work { int unused; };
static struct delayed_work nv_rs_rmapi_events_retry;
static _Atomic int kicks;
static int delayed;
static void nv_rs_rmapi_engine_events_now(void) { atomic_fetch_add(&kicks, 1); }
static void schedule_delayed_work(struct delayed_work *w, unsigned long delay) { (void)w; (void)delay; delayed++; }

static atomic_t nv_rs_rmapi_events_waiting = ATOMIC_INIT(0);
static bool nv_rs_rmapi_events_stopping;
static void *nv_rs_rmapi_state = (void *)1;

struct nv_rs_pending_modeset { u32 gpu_id, vblank_heads, plug_mask, unplug_mask; };
static int drains;
static bool arm_during_drain;
void nv_rs_rmapi_engine_events_on_unlock(void);
u32 nv_rs_gpu_events_retry(void *node, struct nv_rs_pending_modeset *out, u32 cap);
u32 nv_rs_gpu_events_retry(void *node, struct nv_rs_pending_modeset *out, u32 cap)
{
    (void)node; (void)out; (void)cap;
    assert(atomic_read(&nv_rs_rmapi_events_waiting) == 0);
    drains++;
    if (arm_during_drain)
        nv_rs_rmapi_engine_events_on_unlock();
    return 0;
}
void nv_rs_gpu_events_dispatch_modeset(const struct nv_rs_pending_modeset *items, u32 count);
void nv_rs_gpu_events_dispatch_modeset(const struct nv_rs_pending_modeset *items, u32 count) { (void)items; (void)count; }
void nv_rs_gpu_dispatch_pending_kcbs(void);
void nv_rs_gpu_dispatch_pending_kcbs(void) {}
"""

MAIN = r"""
static void reset(void)
{
    atomic_store(&kicks, 0);
    atomic_set(&nv_rs_rmapi_events_waiting, 0);
    nv_rs_rmapi_events_stopping = false;
    delayed = drains = 0;
    arm_during_drain = false;
}

static pthread_barrier_t start;
static void *holder(void *arg)
{
    (void)arg;
    pthread_barrier_wait(&start);
    nv_rs_rmapi_lock_release();
    return NULL;
}
static void *irq_thread(void *arg)
{
    (void)arg;
    pthread_barrier_wait(&start);
    nv_rs_rmapi_engine_events_on_unlock();
    return NULL;
}

int main(void)
{
    /* The thread arms while the lock is held: no kick until the release, which kicks. */
    reset();
    mutex_lock(&nv_rs_rmapi_lock);
    nv_rs_rmapi_engine_events_on_unlock();
    assert(atomic_load(&kicks) == 0);
    nv_rs_rmapi_lock_release();
    assert(atomic_load(&kicks) == 1);

    /* The holder released before the thread armed: the thread sees the lock free and kicks. */
    reset();
    mutex_lock(&nv_rs_rmapi_lock);
    nv_rs_rmapi_lock_release();
    assert(atomic_load(&kicks) == 0);
    nv_rs_rmapi_engine_events_on_unlock();
    assert(atomic_load(&kicks) == 1);

    /* Node teardown: a release no longer queues the work. */
    reset();
    mutex_lock(&nv_rs_rmapi_lock);
    nv_rs_rmapi_engine_events_on_unlock();
    nv_rs_rmapi_events_stopping = true;
    nv_rs_rmapi_lock_release();
    assert(atomic_load(&kicks) == 0);

    /* The retry clears the flag before it drains; nothing new: its release does not requeue it. */
    reset();
    atomic_set(&nv_rs_rmapi_events_waiting, 1);
    nv_rs_rmapi_events_retry_fn(NULL);
    assert(drains == 1 && atomic_load(&kicks) == 0 && delayed == 0);
    assert(atomic_read(&nv_rs_rmapi_events_waiting) == 0);

    /* A thread finds the lock held during the drain: the retry's own release queues it again. */
    reset();
    atomic_set(&nv_rs_rmapi_events_waiting, 1);
    arm_during_drain = true;
    nv_rs_rmapi_events_retry_fn(NULL);
    assert(drains == 1 && atomic_load(&kicks) == 1);

    /* The retry finds the lock held: it keeps its timed requeue and leaves the flag for the holder's release. */
    reset();
    mutex_lock(&nv_rs_rmapi_lock);
    atomic_set(&nv_rs_rmapi_events_waiting, 1);
    nv_rs_rmapi_events_retry_fn(NULL);
    assert(drains == 0 && delayed == 1);
    nv_rs_rmapi_lock_release();
    assert(atomic_load(&kicks) == 1);

    /* Release and arm race: at least one side kicks in every round. */
    pthread_barrier_init(&start, NULL, 2);
    for (int round = 0; round < 20000; round++) {
        pthread_t a, b;
        reset();
        mutex_lock(&nv_rs_rmapi_lock);
        pthread_create(&a, NULL, holder, NULL);
        pthread_create(&b, NULL, irq_thread, NULL);
        pthread_join(a, NULL);
        pthread_join(b, NULL);
        if (atomic_load(&kicks) == 0) {
            printf("lost kick in round %d\n", round);
            return 1;
        }
    }
    printf("ok\n");
    return 0;
}
"""


def _extract_function(src: str, name: str) -> str:
    m = re.search(rf"^[^\n]*\b{re.escape(name)}\s*\([^\n]*\n\{{", src, re.M)
    if not m:
        raise AssertionError(f"function {name} not found in {SOURCE}")
    i = m.end() - 1
    depth = 0
    while i < len(src):
        if src[i] == "{":
            depth += 1
        elif src[i] == "}":
            depth -= 1
            if depth == 0:
                return src[m.start() : i + 1]
        i += 1
    raise AssertionError(f"unterminated function {name} in {SOURCE}")


class RmapiEventsUnlockKickTests(unittest.TestCase):
    def test_release_or_waiting_thread_queues_the_retry(self) -> None:
        src = SOURCE.read_text(encoding="utf-8")
        functions = "\n".join(
            _extract_function(src, name)
            for name in (
                "nv_rs_rmapi_lock_release",
                "nv_rs_rmapi_engine_events_on_unlock",
                "nv_rs_rmapi_events_retry_fn",
            )
        )
        unlocks = re.findall(r"\bmutex_unlock\s*\(\s*&nv_rs_rmapi_lock\s*\)", src)
        self.assertEqual(
            (len(unlocks), len(re.findall(r"\bmutex_unlock\s*\(", functions.split("\n}", 1)[0]))),
            (1, 1),
            "every release of nv_rs_rmapi_lock must go through nv_rs_rmapi_lock_release",
        )
        cc = os.environ.get("CC", "cc")
        scratch = ROOT / "target"
        scratch.mkdir(exist_ok=True)
        with tempfile.TemporaryDirectory(dir=scratch) as td:
            c_path = Path(td) / "fixture.c"
            exe_path = Path(td) / "fixture"
            c_path.write_text(
                f"{FIXTURE}\n{functions}\n{MAIN}\n", encoding="utf-8"
            )
            subprocess.run(
                [cc, "-std=gnu11", "-O2", "-Wall", "-Wextra", "-Werror", "-Wno-unused-parameter", "-pthread",
                 str(c_path), "-o", str(exe_path)],
                check=True,
            )
            out = subprocess.check_output([str(exe_path)], text=True)
        self.assertEqual(out, "ok\n")


if __name__ == "__main__":
    unittest.main()
