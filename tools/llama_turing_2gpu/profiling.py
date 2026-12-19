#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""CPU, syscall, Nsight Systems and driver profiling helpers for the
llama_turing_2gpu benchmark suite.

Python 3 standard library only. Importing this module has no side effects:
no processes are started, no files are written and no system state is read
until a function is called. Nothing here installs tools, changes sysctls,
clocks or driver state; the only state-changing helper is the opt-in
``DriverFtrace`` which restores the tracefs files it touched.
"""
from __future__ import annotations

import atexit
import importlib.util
import os
import re
import shutil
import signal
import sqlite3
import subprocess
import time
from pathlib import Path
from typing import Any, Iterable, Optional, Sequence

REPO_ROOT = Path(__file__).resolve().parents[2]
NSYS_DEFAULT = '/usr/local/cuda/bin/nsys'
TRACEFS = Path('/sys/kernel/tracing')


def _which(name: str, fallback: Optional[str] = None) -> Optional[str]:
    found = shutil.which(name)
    if found:
        return found
    if fallback and os.path.isfile(fallback) and os.access(fallback, os.X_OK):
        return fallback
    return None


def _sudo_ok(timeout_s: float = 5.0) -> bool:
    if not shutil.which('sudo'):
        return False
    try:
        res = subprocess.run(['sudo', '-n', 'true'], stdin=subprocess.DEVNULL,
                             stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                             timeout=timeout_s, check=False)
    except (OSError, subprocess.TimeoutExpired):
        return False
    return res.returncode == 0


def available_tools() -> dict[str, Any]:
    """Detect (never install) the profiling tools this module can drive.

    Keys: perf, pidstat, mpstat, nsys, strace, bpftrace (path or None) and
    sudo (bool: ``sudo -n true`` succeeded)."""
    return {
        'perf': _which('perf'),
        'pidstat': _which('pidstat'),
        'mpstat': _which('mpstat'),
        'nsys': _which('nsys', NSYS_DEFAULT),
        'strace': _which('strace'),
        'bpftrace': _which('bpftrace'),
        'sudo': _sudo_ok(),
    }


# --------------------------------------------------------------------------
# /proc snapshots
# --------------------------------------------------------------------------

def _clk_tck() -> int:
    try:
        return int(os.sysconf('SC_CLK_TCK'))
    except (ValueError, OSError):
        return 100


def parse_proc_stat(text: str, clk_tck: int = 100) -> dict[str, Any]:
    """Parse one /proc/<pid>/task/<tid>/stat line (comm may hold spaces)."""
    lpar, rpar = text.find('('), text.rfind(')')
    if lpar < 0 or rpar < 0:
        raise ValueError('malformed stat line')
    comm = text[lpar + 1:rpar]
    rest = text[rpar + 2:].split()
    # rest[0] is field 3 (state); utime/stime are fields 14/15.
    return {'name': comm, 'state': rest[0],
            'utime_s': int(rest[11]) / clk_tck, 'stime_s': int(rest[12]) / clk_tck,
            'processor': int(rest[36]) if len(rest) > 36 else None}


def parse_proc_status_ctxsw(text: str) -> dict[str, int]:
    out = {'voluntary_ctxt_switches': 0, 'nonvoluntary_ctxt_switches': 0}
    for line in text.splitlines():
        key, _, val = line.partition(':')
        if key in out:
            try:
                out[key] = int(val.strip())
            except ValueError:
                pass
    return out


def proc_snapshot(pid: int, proc_root: Path = Path('/proc')) -> dict[str, Any]:
    """Per-thread CPU time and context switches for ``pid`` from /proc.

    Returns {'pid', 'time_unix', 'clk_tck', 'threads': {tid: {name, state,
    utime_s, stime_s, voluntary_ctxt_switches, nonvoluntary_ctxt_switches}},
    'totals': {utime_s, stime_s, voluntary_ctxt_switches,
    nonvoluntary_ctxt_switches, threads}} or {'pid', 'error'} if gone."""
    clk = _clk_tck()
    task_dir = proc_root / str(pid) / 'task'
    snap: dict[str, Any] = {'pid': pid, 'time_unix': time.time(), 'clk_tck': clk,
                            'threads': {}}
    try:
        tids = sorted(int(p.name) for p in task_dir.iterdir() if p.name.isdigit())
    except OSError as exc:
        return {'pid': pid, 'time_unix': snap['time_unix'], 'error': str(exc),
                'threads': {}, 'totals': _zero_totals()}
    for tid in tids:
        try:
            st = parse_proc_stat((task_dir / str(tid) / 'stat').read_text(), clk)
            st.update(parse_proc_status_ctxsw((task_dir / str(tid) / 'status').read_text()))
        except (OSError, ValueError, IndexError):
            continue  # thread exited between listing and reading
        snap['threads'][tid] = st
    snap['totals'] = _sum_threads(snap['threads'])
    return snap


def _zero_totals() -> dict[str, Any]:
    return {'utime_s': 0.0, 'stime_s': 0.0, 'voluntary_ctxt_switches': 0,
            'nonvoluntary_ctxt_switches': 0, 'threads': 0}


def _sum_threads(threads: dict[int, dict[str, Any]]) -> dict[str, Any]:
    tot = _zero_totals()
    for th in threads.values():
        for key in ('utime_s', 'stime_s', 'voluntary_ctxt_switches',
                    'nonvoluntary_ctxt_switches'):
            tot[key] += th.get(key, 0)
        tot['threads'] += 1
    return tot


def snapshot_delta(before: dict[str, Any], after: dict[str, Any]) -> dict[str, Any]:
    """User vs kernel CPU time and context switches between two snapshots.

    Threads that exited before ``after`` are lost (their time is not in
    /proc any more), so the totals are a lower bound."""
    wall = max(after.get('time_unix', 0.0) - before.get('time_unix', 0.0), 0.0)
    threads: dict[int, dict[str, Any]] = {}
    for tid, a in after.get('threads', {}).items():
        b = before.get('threads', {}).get(tid, {})
        d = {'name': a.get('name')}
        for key in ('utime_s', 'stime_s', 'voluntary_ctxt_switches',
                    'nonvoluntary_ctxt_switches'):
            d[key] = a.get(key, 0) - b.get(key, 0)
        threads[tid] = d
    tot = _sum_threads(threads)
    cpu = tot['utime_s'] + tot['stime_s']
    tot['wall_s'] = wall
    tot['user_fraction'] = tot['utime_s'] / cpu if cpu > 0 else None
    tot['kernel_fraction'] = tot['stime_s'] / cpu if cpu > 0 else None
    tot['cores_busy_avg'] = cpu / wall if wall > 0 else None
    return {'threads': threads, 'totals': tot}


# --------------------------------------------------------------------------
# pidstat / mpstat / perf stat parsing
# --------------------------------------------------------------------------

_PIDSTAT_KEYS = {'%usr': 'usr', '%system': 'system', '%guest': 'guest', '%wait': 'wait',
                 '%CPU': 'cpu', 'cswch/s': 'cswch_s', 'nvcswch/s': 'nvcswch_s',
                 'CPU': 'core'}


def _time_tokens(tokens: Sequence[str]) -> int:
    if tokens and tokens[0] == 'Average:':
        return 1
    return 2 if len(tokens) > 1 and tokens[1] in ('AM', 'PM') else 1


def _num(tok: str) -> Optional[float]:
    try:
        return float(tok.replace(',', '.'))
    except ValueError:
        return None


def parse_pidstat(text: str) -> dict[str, Any]:
    """Parse ``pidstat -u -w -t -h -p PID`` output (12h or 24h time).

    Returns {'samples': rows, 'process': averaged process row or None,
    'threads': [averaged thread rows sorted by cpu desc]}. Each averaged row
    has tid, name, samples, usr, system, guest, wait, cpu, cswch_s, nvcswch_s,
    max_cpu, cores (set of CPUs seen)."""
    cols: list[str] = []
    rows: list[dict[str, Any]] = []
    for line in text.splitlines():
        tokens = line.split()
        if not tokens:
            continue
        if tokens[0] == '#':
            cols = tokens[1:]
            continue
        if not cols or tokens[0] == 'Linux':
            continue
        skip = _time_tokens(tokens)
        n_fixed = len(cols) - 2  # without Time and Command
        fields = tokens[skip:skip + n_fixed]
        if len(fields) < n_fixed:
            continue
        row: dict[str, Any] = {'name': ' '.join(tokens[skip + n_fixed:]).removeprefix('|__'),
                               'average': tokens[0] == 'Average:'}
        for col, tok in zip(cols[1:-1], fields):
            if col in ('TGID', 'TID', 'UID', 'PID'):
                row[col.lower()] = None if tok == '-' else int(tok)
            elif col in _PIDSTAT_KEYS:
                row[_PIDSTAT_KEYS[col]] = _num(tok)
        if 'tid' not in row:
            row['tid'] = row.get('pid')
        rows.append(row)
    proc_rows = [r for r in rows if r.get('tid') is None and not r['average']]
    thread_rows = [r for r in rows if r.get('tid') is not None and r.get('tgid') is None
                   and not r['average']]
    if not proc_rows and not thread_rows:  # no -t: PID rows only
        proc_rows = [r for r in rows if not r['average']]
    by_tid: dict[int, list[dict[str, Any]]] = {}
    for r in thread_rows:
        by_tid.setdefault(r['tid'], []).append(r)
    threads = [_avg_rows(rs) for rs in by_tid.values()]
    threads.sort(key=lambda t: t.get('cpu') or 0.0, reverse=True)
    return {'samples': rows, 'process': _avg_rows(proc_rows) if proc_rows else None,
            'threads': threads}


def _avg_rows(rs: list[dict[str, Any]]) -> dict[str, Any]:
    out: dict[str, Any] = {'tid': rs[0].get('tid'), 'name': rs[-1]['name'], 'samples': len(rs)}
    for key in ('usr', 'system', 'guest', 'wait', 'cpu', 'cswch_s', 'nvcswch_s'):
        vals = [r[key] for r in rs if r.get(key) is not None]
        out[key] = sum(vals) / len(vals) if vals else None
    cpus = [r['cpu'] for r in rs if r.get('cpu') is not None]
    out['max_cpu'] = max(cpus) if cpus else None
    out['cores'] = sorted({int(r['core']) for r in rs if r.get('core') is not None})
    return out


def parse_mpstat(text: str) -> dict[str, Any]:
    """Parse ``mpstat -P ALL N`` output. Uses the Average block when present,
    otherwise the mean of the interval rows.

    Returns {'all': {usr, nice, sys, iowait, irq, soft, steal, guest, gnice,
    idle}, 'per_cpu': {cpu: {...}}, 'intervals': n, 'source': 'average'|'mean'}."""
    cols: list[str] = []
    interval: dict[str, list[dict[str, float]]] = {}
    average: dict[str, dict[str, float]] = {}
    for line in text.splitlines():
        tokens = line.split()
        if not tokens or tokens[0] == 'Linux':
            continue
        skip = _time_tokens(tokens)
        body = tokens[skip:]
        if body and body[0] == 'CPU':
            cols = [c.lstrip('%') for c in body[1:]]
            continue
        if not cols or len(body) != len(cols) + 1:
            continue
        vals = {c: _num(v) for c, v in zip(cols, body[1:])}
        if any(v is None for v in vals.values()):
            continue
        target = body[0]
        if tokens[0] == 'Average:':
            average[target] = vals  # type: ignore[assignment]
        else:
            interval.setdefault(target, []).append(vals)  # type: ignore[arg-type]
    if average:
        table, source = average, 'average'
    else:
        table = {cpu: {c: sum(r[c] for r in rs) / len(rs) for c in rs[0]}
                 for cpu, rs in interval.items()}
        source = 'mean'
    per_cpu = {int(k): v for k, v in table.items() if k.isdigit()}
    return {'all': table.get('all'), 'per_cpu': per_cpu, 'source': source,
            'intervals': len(interval.get('all', []))}


PERF_EVENTS = ('cycles', 'instructions', 'cache-misses', 'branch-misses', 'context-switches')


def parse_perf_stat_csv(text: str) -> dict[str, Any]:
    """Parse ``perf stat -x ,`` output into {event: value|None, 'ipc': float|None}."""
    out: dict[str, Any] = {}
    for line in text.splitlines():
        if not line or line.startswith('#'):
            continue
        parts = line.split(',')
        if len(parts) < 3:
            continue
        event = parts[2].split(':')[0]
        out[event] = _num(parts[0]) if parts[0] not in ('<not counted>', '<not supported>') else None
    cyc, ins = out.get('cycles'), out.get('instructions')
    out['ipc'] = ins / cyc if cyc and ins is not None else None
    return out


def submission_bound_hint(busiest_thread_cpu_pct: Optional[float],
                          gpu_busy_fraction: Optional[float],
                          cpu_threshold_pct: float = 90.0,
                          gpu_threshold: float = 0.5) -> dict[str, Any]:
    """HEURISTIC, not a measurement: flags a likely CPU/submission-bound run
    when the busiest host thread uses >= ``cpu_threshold_pct`` of one core
    while the GPU is busy < ``gpu_threshold`` of the time."""
    hint: dict[str, Any] = {
        'label': 'HEURISTIC submission_bound_hint (not a measurement)',
        'busiest_thread_cpu_pct': busiest_thread_cpu_pct,
        'gpu_busy_fraction': gpu_busy_fraction,
        'cpu_threshold_pct': cpu_threshold_pct, 'gpu_threshold': gpu_threshold,
    }
    if busiest_thread_cpu_pct is None:
        hint['likely_submission_bound'] = None
        hint['reason'] = 'no per-thread CPU data'
    elif gpu_busy_fraction is None:
        hint['likely_submission_bound'] = None
        hint['reason'] = ('busiest thread at %.0f%% of a core; GPU busy unknown'
                          % busiest_thread_cpu_pct)
    else:
        hot = busiest_thread_cpu_pct >= cpu_threshold_pct
        idle_gpu = gpu_busy_fraction < gpu_threshold
        hint['likely_submission_bound'] = hot and idle_gpu
        hint['reason'] = ('busiest thread %.0f%% of a core, GPU busy %.0f%%'
                          % (busiest_thread_cpu_pct, gpu_busy_fraction * 100))
    return hint


# --------------------------------------------------------------------------
# CpuSampler
# --------------------------------------------------------------------------

def _c_locale_env() -> dict[str, str]:
    env = dict(os.environ)
    env['LC_ALL'] = 'C'
    return env


def _stop_proc(proc: Optional[subprocess.Popen], timeout_s: float = 5.0) -> Optional[int]:
    """SIGINT (sysstat and perf print their summary on it), then kill."""
    if proc is None:
        return None
    if proc.poll() is None:
        try:
            proc.send_signal(signal.SIGINT)
            proc.wait(timeout=timeout_s)
        except subprocess.TimeoutExpired:
            proc.kill()
            proc.wait(timeout=timeout_s)
        except ProcessLookupError:
            pass
    return proc.returncode


class CpuSampler:
    """Samples a running process with pidstat (per thread), mpstat (system)
    and /proc snapshots; perf stat when perf is installed. Raw tool output
    stays in ``out_dir`` (pidstat.txt, mpstat.txt, perf_stat.csv)."""

    def __init__(self, out_dir: Path, interval_s: float = 1.0) -> None:
        self.out_dir = Path(out_dir)
        self.interval_s = max(1, int(round(interval_s)))  # sysstat takes whole seconds
        self.pid: Optional[int] = None
        self._procs: dict[str, subprocess.Popen] = {}
        self._files: list[Any] = []
        self._before: Optional[dict[str, Any]] = None
        self._t0 = 0.0
        self.notes: list[str] = []
        self.tools: dict[str, Any] = {}

    def _spawn(self, key: str, cmd: list[str], out_name: str) -> None:
        fh = open(self.out_dir / out_name, 'w')
        self._files.append(fh)
        try:
            self._procs[key] = subprocess.Popen(cmd, stdin=subprocess.DEVNULL, stdout=fh,
                                                stderr=subprocess.STDOUT, env=_c_locale_env())
        except OSError as exc:
            self.notes.append(f'{key} failed to start: {exc}')

    def start(self, pid: int) -> None:
        if self._procs:
            raise RuntimeError('CpuSampler already started')
        self.out_dir.mkdir(parents=True, exist_ok=True)
        self.pid = pid
        self.tools = {k: v for k, v in available_tools().items() if k != 'sudo'}
        self._before = proc_snapshot(pid)
        self._t0 = time.time()
        n = str(self.interval_s)
        if self.tools.get('pidstat'):
            self._spawn('pidstat', [self.tools['pidstat'], '-u', '-w', '-t', '-h',
                                    '-p', str(pid), n], 'pidstat.txt')
        else:
            self.notes.append('pidstat not installed; per-thread rates from /proc only')
        if self.tools.get('mpstat'):
            self._spawn('mpstat', [self.tools['mpstat'], '-P', 'ALL', n], 'mpstat.txt')
        else:
            self.notes.append('mpstat not installed; no system-wide CPU breakdown')
        if self.tools.get('perf'):
            self._spawn('perf', [self.tools['perf'], 'stat', '-x', ',', '-e', ','.join(PERF_EVENTS),
                                 '-p', str(pid)], 'perf_stat.csv')
        else:
            self.notes.append('perf not installed: no cycles/instructions/cache-misses/'
                              'branch-misses/IPC (context switches come from /proc and pidstat)')

    def stop(self, gpu_busy_fraction: Optional[float] = None) -> dict[str, Any]:
        """Stop sampling. Returns {pid, wall_s, interval_s, tools, notes,
        raw_files, proc_delta, pidstat, mpstat, perf_stat, busiest_thread,
        submission_bound_hint}."""
        after = proc_snapshot(self.pid) if self.pid is not None else {}
        wall = time.time() - self._t0
        try:
            for proc in self._procs.values():
                _stop_proc(proc)
        finally:
            for fh in self._files:
                fh.close()
        result: dict[str, Any] = {'pid': self.pid, 'wall_s': wall, 'interval_s': self.interval_s,
                                  'tools': self.tools, 'notes': list(self.notes),
                                  'raw_files': {}}
        for key, name in (('pidstat', 'pidstat.txt'), ('mpstat', 'mpstat.txt'),
                          ('perf', 'perf_stat.csv')):
            path = self.out_dir / name
            if key in self._procs and path.exists():
                result['raw_files'][key] = str(path)
        if self._before is not None and after and 'error' not in after:
            result['proc_delta'] = snapshot_delta(self._before, after)
        else:
            result['proc_delta'] = None
            result['notes'].append('process exited before stop(); /proc delta unavailable')
        result['pidstat'] = (parse_pidstat(Path(result['raw_files']['pidstat']).read_text())
                             if 'pidstat' in result['raw_files'] else None)
        if result['pidstat']:
            result['pidstat'].pop('samples', None)
        result['mpstat'] = (parse_mpstat(Path(result['raw_files']['mpstat']).read_text())
                            if 'mpstat' in result['raw_files'] else None)
        result['perf_stat'] = (parse_perf_stat_csv(Path(result['raw_files']['perf']).read_text())
                               if 'perf' in result['raw_files'] else None)
        result['busiest_thread'] = _busiest_thread(result)
        busiest = result['busiest_thread']
        result['submission_bound_hint'] = submission_bound_hint(
            busiest['cpu_pct'] if busiest else None, gpu_busy_fraction)
        self._procs.clear()
        self._files.clear()
        return result


def _busiest_thread(result: dict[str, Any]) -> Optional[dict[str, Any]]:
    ps = result.get('pidstat')
    if ps and ps.get('threads'):
        t = ps['threads'][0]
        return {'tid': t['tid'], 'name': t['name'], 'cpu_pct': t['cpu'], 'source': 'pidstat'}
    delta = result.get('proc_delta')
    wall = delta['totals'].get('wall_s') if delta else None
    if delta and wall:
        tid, t = max(delta['threads'].items(),
                     key=lambda kv: kv[1]['utime_s'] + kv[1]['stime_s'], default=(None, None))
        if t is not None:
            return {'tid': tid, 'name': t['name'], 'source': 'proc',
                    'cpu_pct': 100.0 * (t['utime_s'] + t['stime_s']) / wall}
    return None


# --------------------------------------------------------------------------
# strace -c
# --------------------------------------------------------------------------

STRACE_OVERHEAD_NOTE = (
    'strace uses ptrace: every syscall of every thread stops the tracee twice, '
    'so syscall-heavy runs (ioctl-driven GPU submission) slow down substantially. '
    'Use the call counts and the relative ranking; do not compare its wall time '
    'or throughput with untraced runs. -w reports wall-clock time per syscall '
    '(includes blocking), not CPU time.')

_STRACE_ROW = re.compile(
    r'^\s*(?P<pct>[\d.]+)\s+(?P<sec>[\d.]+)\s+(?P<usecs>\d+)\s+(?P<calls>\d+)\s+'
    r'(?:(?P<errors>\d+)\s+)?(?P<name>\S+)\s*$')


def parse_strace_summary(text: str) -> dict[str, Any]:
    """Parse the ``strace -c`` summary table.

    Returns {'syscalls': {name: {calls, errors, seconds, usecs_per_call,
    pct}}, 'total': {...} or None}."""
    syscalls: dict[str, dict[str, Any]] = {}
    total = None
    for line in text.splitlines():
        m = _STRACE_ROW.match(line)
        if not m:
            continue
        row = {'calls': int(m['calls']), 'errors': int(m['errors'] or 0),
               'seconds': float(m['sec']), 'usecs_per_call': int(m['usecs']),
               'pct': float(m['pct'])}
        if m['name'] == 'total':
            total = row
        else:
            prev = syscalls.get(m['name'])
            if prev:  # strace -f prints one table per personality; merge
                for k in ('calls', 'errors', 'seconds', 'pct'):
                    prev[k] += row[k]
            else:
                syscalls[m['name']] = row
    return {'syscalls': syscalls, 'total': total}


def _run_bounded(cmd: list[str], env: Optional[dict[str, str]], timeout_s: float,
                 stdout: Any, stderr: Any, grace_s: float = 30.0) -> tuple[Optional[int], bool]:
    """Run ``cmd`` in its own session. On timeout, SIGINT the leader first so
    profilers can write their summary, then SIGTERM/SIGKILL the group."""
    proc = subprocess.Popen(cmd, env=env, stdin=subprocess.DEVNULL, stdout=stdout,
                            stderr=stderr, start_new_session=True)
    try:
        return proc.wait(timeout=timeout_s), False
    except subprocess.TimeoutExpired:
        pass
    except BaseException:
        # Interrupted (signal handler exception, KeyboardInterrupt): kill and reap the whole group
        # before the caller releases its GPU lock.
        try:
            os.killpg(proc.pid, signal.SIGKILL)
        except (ProcessLookupError, PermissionError):
            pass
        try:
            proc.wait(timeout=30.0)
        except subprocess.TimeoutExpired:
            pass
        raise
    for sig, wait_s in ((signal.SIGINT, grace_s), (signal.SIGTERM, 10.0), (signal.SIGKILL, 10.0)):
        try:
            if sig == signal.SIGINT:
                proc.send_signal(sig)
            else:
                os.killpg(proc.pid, sig)
        except ProcessLookupError:
            break
        try:
            proc.wait(timeout=wait_s)
            break
        except subprocess.TimeoutExpired:
            continue
    try:  # tracees detached by strace/nsys may still be alive
        os.killpg(proc.pid, signal.SIGKILL)
    except (ProcessLookupError, PermissionError):
        pass
    return proc.returncode, True


def run_strace_syscalls(cmd: list[str], env: Optional[dict[str, str]], out_dir: Path,
                        timeout_s: float) -> dict[str, Any]:
    """Run ``cmd`` under ``strace -f -c -w`` and parse the summary.

    Returns {'cmd', 'returncode', 'timed_out', 'wall_s', 'summary_file',
    'stdout_file', 'syscalls', 'total', 'ioctl', 'top', 'overhead_note'} or
    {'error', 'overhead_note'} if strace is missing."""
    strace = _which('strace')
    if not strace:
        return {'error': 'strace not installed', 'overhead_note': STRACE_OVERHEAD_NOTE}
    out_dir = Path(out_dir)
    out_dir.mkdir(parents=True, exist_ok=True)
    summary = out_dir / 'strace_summary.txt'
    log = out_dir / 'strace_cmd_output.txt'
    full = [strace, '-f', '-c', '-w', '-o', str(summary), '--'] + list(cmd)
    t0 = time.monotonic()
    with open(log, 'w') as fh:
        rc, timed_out = _run_bounded(full, env, timeout_s, fh, subprocess.STDOUT)
    parsed = parse_strace_summary(summary.read_text()) if summary.exists() else {
        'syscalls': {}, 'total': None}
    top = sorted(parsed['syscalls'].items(), key=lambda kv: kv[1]['seconds'], reverse=True)
    return {'cmd': full, 'returncode': rc, 'timed_out': timed_out,
            'wall_s': time.monotonic() - t0, 'summary_file': str(summary),
            'stdout_file': str(log), 'syscalls': parsed['syscalls'], 'total': parsed['total'],
            'ioctl': parsed['syscalls'].get('ioctl'),
            'top': [dict(name=k, **v) for k, v in top[:15]],
            'overhead_note': STRACE_OVERHEAD_NOTE}


# --------------------------------------------------------------------------
# Nsight Systems
# --------------------------------------------------------------------------

GAP_BUCKETS: tuple[tuple[str, int, Optional[int]], ...] = (
    ('<10us', 0, 10_000), ('10-100us', 10_000, 100_000), ('100us-1ms', 100_000, 1_000_000),
    ('1-10ms', 1_000_000, 10_000_000), ('>10ms', 10_000_000, None))

_COPY_KIND_FALLBACK = {0: 'Unknown', 1: 'Host-to-Device', 2: 'Device-to-Host', 8: 'Device-to-Device',
                       9: 'Host-to-Host', 10: 'Peer-to-Peer'}


def nsys_profile_flags(nsys: str, timeout_s: float = 60.0) -> set[str]:
    """Long options accepted by ``nsys profile`` (from its --help)."""
    try:
        res = subprocess.run([nsys, 'profile', '--help'], stdin=subprocess.DEVNULL,
                             capture_output=True, text=True, timeout=timeout_s, check=False)
    except (OSError, subprocess.TimeoutExpired):
        return set()
    return set(re.findall(r'(--[a-z][a-z0-9-]*)', res.stdout + res.stderr))


def merge_intervals(intervals: Iterable[tuple[int, int]]) -> list[tuple[int, int]]:
    merged: list[list[int]] = []
    for s, e in sorted(intervals):
        if e < s:
            continue
        if merged and s <= merged[-1][1]:
            if e > merged[-1][1]:
                merged[-1][1] = e
        else:
            merged.append([s, e])
    return [(s, e) for s, e in merged]


def gap_stats(merged: Sequence[tuple[int, int]], top_n: int = 10) -> dict[str, Any]:
    """Idle gaps between consecutive merged busy intervals."""
    gaps = [(merged[i + 1][0] - merged[i][1], merged[i][1], merged[i + 1][0])
            for i in range(len(merged) - 1)]
    hist = {label: {'count': 0, 'total_ns': 0} for label, _, _ in GAP_BUCKETS}
    for g, _, _ in gaps:
        for label, lo, hi in GAP_BUCKETS:
            if g >= lo and (hi is None or g < hi):
                hist[label]['count'] += 1
                hist[label]['total_ns'] += g
                break
    gaps_sorted = sorted(gaps, reverse=True)
    total = sum(g for g, _, _ in gaps)
    return {'count': len(gaps), 'total_idle_ns': total,
            'mean_ns': total / len(gaps) if gaps else None,
            'histogram': hist,
            'top': [{'gap_ns': g, 'start_ns': s, 'end_ns': e} for g, s, e in gaps_sorted[:top_n]]}


def _tables(conn: sqlite3.Connection) -> set[str]:
    return {r[0] for r in conn.execute("SELECT name FROM sqlite_master WHERE type='table'")}


def _columns(conn: sqlite3.Connection, table: str) -> set[str]:
    return {r[1] for r in conn.execute(f'PRAGMA table_info("{table}")')}


def nsys_session_start_ns(conn: sqlite3.Connection) -> Optional[int]:
    if 'TARGET_INFO_SESSION_START_TIME' not in _tables(conn):
        return None
    row = conn.execute('SELECT utcEpochNs FROM TARGET_INFO_SESSION_START_TIME LIMIT 1').fetchone()
    return int(row[0]) if row and row[0] is not None else None


def windows_from_unix(db_path: Path, windows: Sequence[tuple[str, float, float]]
                      ) -> list[tuple[str, int, int]]:
    """Convert (label, unix_start_s, unix_end_s) into nsys trace-relative ns
    using TARGET_INFO_SESSION_START_TIME (approximate: host clock based)."""
    conn = sqlite3.connect(f'file:{db_path}?mode=ro', uri=True)
    try:
        base = nsys_session_start_ns(conn)
    finally:
        conn.close()
    if base is None:
        return []
    return [(lbl, int(s * 1e9) - base, int(e * 1e9) - base) for lbl, s, e in windows]


def _clip(rows: Iterable[tuple], lo: Optional[int], hi: Optional[int]) -> list[tuple]:
    """Clip (start, end, ...) rows to [lo, hi); drop rows outside it."""
    out = []
    for r in rows:
        s, e = r[0], r[1]
        if (lo is not None and e <= lo) or (hi is not None and s >= hi):
            continue
        if lo is not None and s < lo:
            s = lo
        if hi is not None and e > hi:
            e = hi
        out.append((s, e) + tuple(r[2:]))
    return out


def _stats_for_window(data: dict[str, list[tuple]], strings: dict[int, str],
                      copy_kinds: dict[int, str], device_map: dict[int, int],
                      lo: Optional[int], hi: Optional[int], top_n: int) -> dict[str, Any]:
    kernels = _clip(data['kernel'], lo, hi)
    memcpy = _clip(data['memcpy'], lo, hi)
    memset = _clip(data['memset'], lo, hi)
    runtime = _clip(data['runtime'], lo, hi)
    per_dev: dict[int, list[tuple[int, int]]] = {}
    counts: dict[int, dict[str, int]] = {}
    for name, rows in (('kernels', kernels), ('memcpy', memcpy), ('memset', memset)):
        for r in rows:
            per_dev.setdefault(r[2], []).append((r[0], r[1]))
            counts.setdefault(r[2], {'kernels': 0, 'memcpy': 0, 'memset': 0})[name] += 1
    devices: dict[str, Any] = {}
    all_iv: list[tuple[int, int]] = []
    for dev in sorted(per_dev):
        merged = merge_intervals(per_dev[dev])
        all_iv.extend(merged)
        busy = sum(e - s for s, e in merged)
        span_lo = lo if lo is not None else merged[0][0]
        span_hi = hi if hi is not None else merged[-1][1]
        span = max(span_hi - span_lo, 0)
        devices[str(dev)] = {
            'device_id': dev, 'physical_gpu': device_map.get(dev),
            'busy_ns': busy, 'span_ns': span, 'busy_fraction': busy / span if span else None,
            'first_ns': merged[0][0], 'last_ns': merged[-1][1], **counts[dev],
            'gaps': gap_stats(merged, top_n=10)}
    any_merged = merge_intervals(all_iv)
    any_busy = sum(e - s for s, e in any_merged)
    if any_merged:
        span = (hi if hi is not None else any_merged[-1][1]) - (lo if lo is not None else any_merged[0][0])
    else:
        span = (hi - lo) if lo is not None and hi is not None else 0
    k_agg: dict[str, list[int]] = {}
    for r in kernels:
        name = strings.get(r[3], str(r[3]))
        a = k_agg.setdefault(name, [0, 0, 0])
        a[0] += 1
        a[1] += r[1] - r[0]
        a[2] = max(a[2], r[1] - r[0])
    kernel_total = sum(a[1] for a in k_agg.values())
    top_kernels = [{'name': n, 'count': a[0], 'total_ns': a[1], 'avg_ns': a[1] / a[0],
                    'max_ns': a[2], 'pct': 100.0 * a[1] / kernel_total if kernel_total else 0.0}
                   for n, a in sorted(k_agg.items(), key=lambda kv: kv[1][1], reverse=True)[:top_n]]
    api: dict[str, list[int]] = {}
    for r in runtime:
        name = strings.get(r[2], str(r[2]))
        a = api.setdefault(name, [0, 0, 0])
        a[0] += 1
        a[1] += r[1] - r[0]
        a[2] = max(a[2], r[1] - r[0])
    cuda_api = [{'name': n, 'count': a[0], 'total_ns': a[1], 'avg_ns': a[1] / a[0], 'max_ns': a[2]}
                for n, a in sorted(api.items(), key=lambda kv: kv[1][1], reverse=True)[:top_n]]
    mc: dict[str, dict[str, Any]] = {}
    for r in memcpy:
        label = copy_kinds.get(r[4], _COPY_KIND_FALLBACK.get(r[4], str(r[4])))
        d = mc.setdefault(label, {'count': 0, 'bytes': 0, 'total_ns': 0})
        d['count'] += 1
        d['bytes'] += r[3]
        d['total_ns'] += r[1] - r[0]
    for d in mc.values():
        d['gbps'] = d['bytes'] / d['total_ns'] if d['total_ns'] else None  # B/ns == GB/s
    return {'window_ns': [lo, hi], 'devices': devices,
            'any_device_busy_ns': any_busy, 'any_device_span_ns': span,
            'top_kernels': top_kernels, 'kernel_total_ns': kernel_total,
            'cuda_api': cuda_api, 'memcpy_by_kind': mc}


def analyze_nsys_sqlite(db_path: Path, device_map: Optional[dict[int, int]] = None,
                        windows: Optional[Sequence[tuple[str, int, int]]] = None,
                        top_n: int = 20) -> dict[str, Any]:
    """Analyse an ``nsys export --type sqlite`` database (read-only).

    Returns {'db', 'tables_present', 'missing_tables', 'session_start_utc_ns',
    'gpus': {deviceId: {name, bus, physical_gpu}}, 'overall': window_stats,
    'windows': {label: window_stats}}; window_stats = {window_ns, devices:
    {deviceId: {busy_ns, span_ns, busy_fraction, kernels, memcpy, memset,
    gaps: {count, total_idle_ns, mean_ns, histogram, top}}}, any_device_busy_ns,
    any_device_span_ns, top_kernels, kernel_total_ns, cuda_api,
    memcpy_by_kind}. Timestamps are nsys trace-relative ns."""
    device_map = dict(device_map or {})
    conn = sqlite3.connect(f'file:{db_path}?mode=ro', uri=True)
    try:
        tables = _tables(conn)
        wanted = ('CUPTI_ACTIVITY_KIND_KERNEL', 'CUPTI_ACTIVITY_KIND_MEMCPY',
                  'CUPTI_ACTIVITY_KIND_MEMSET', 'CUPTI_ACTIVITY_KIND_RUNTIME', 'StringIds')
        strings: dict[int, str] = {}
        if 'StringIds' in tables:
            strings = {int(i): v for i, v in conn.execute('SELECT id, value FROM StringIds')}
        copy_kinds: dict[int, str] = {}
        if 'ENUM_CUDA_MEMCPY_OPER' in tables:
            copy_kinds = {int(i): lbl for i, lbl in
                          conn.execute('SELECT id, COALESCE(label, name) FROM ENUM_CUDA_MEMCPY_OPER')}
        data: dict[str, list[tuple]] = {'kernel': [], 'memcpy': [], 'memset': [], 'runtime': []}
        if 'CUPTI_ACTIVITY_KIND_KERNEL' in tables:
            name_col = 'shortName' if 'shortName' in _columns(conn, 'CUPTI_ACTIVITY_KIND_KERNEL') \
                else 'demangledName'
            data['kernel'] = conn.execute(
                f'SELECT start, end, deviceId, {name_col} FROM CUPTI_ACTIVITY_KIND_KERNEL').fetchall()
        if 'CUPTI_ACTIVITY_KIND_MEMCPY' in tables:
            data['memcpy'] = conn.execute(
                'SELECT start, end, deviceId, bytes, copyKind FROM CUPTI_ACTIVITY_KIND_MEMCPY').fetchall()
        if 'CUPTI_ACTIVITY_KIND_MEMSET' in tables:
            data['memset'] = conn.execute(
                'SELECT start, end, deviceId, bytes FROM CUPTI_ACTIVITY_KIND_MEMSET').fetchall()
        if 'CUPTI_ACTIVITY_KIND_RUNTIME' in tables:
            data['runtime'] = conn.execute(
                'SELECT start, end, nameId FROM CUPTI_ACTIVITY_KIND_RUNTIME').fetchall()
        gpus: dict[str, Any] = {}
        if 'TARGET_INFO_GPU' in tables:
            cols = _columns(conn, 'TARGET_INFO_GPU')
            bus = 'busLocation' if 'busLocation' in cols else 'NULL'
            for dev, name, loc in conn.execute(f'SELECT id, name, {bus} FROM TARGET_INFO_GPU'):
                gpus[str(dev)] = {'name': name, 'bus': loc, 'physical_gpu': device_map.get(int(dev))}
        start_ns = nsys_session_start_ns(conn)
    finally:
        conn.close()
    result: dict[str, Any] = {
        'db': str(db_path), 'tables_present': sorted(t for t in wanted if t in tables),
        'missing_tables': sorted(t for t in wanted if t not in tables),
        'session_start_utc_ns': start_ns, 'gpus': gpus,
        'overall': _stats_for_window(data, strings, copy_kinds, device_map, None, None, top_n),
        'windows': {}}
    for label, lo, hi in windows or ():
        result['windows'][label] = _stats_for_window(data, strings, copy_kinds, device_map,
                                                     int(lo), int(hi), top_n)
    return result


_NSYS_TAG = re.compile(r'^\[QuadDCommon::tag_message\*\]\s*=\s*(?P<msg>.+)$', re.M)


def nsys_failure(log_text: str) -> Optional[str]:
    """The most specific fatal-error line of an nsys log, or None.

    Prefers the ``tag_message`` detail (e.g. "Time conversion from GPU UUID ... is
    not supported from CTA") over the generic ``FATAL ERROR:`` header."""
    tag = _NSYS_TAG.search(log_text)
    if tag:
        return tag.group('msg').strip()
    for line in log_text.splitlines():
        if line.startswith('FATAL ERROR') or 'is not supported from CTA' in line:
            return line.strip()
    return None


def run_nsys(cmd: list[str], env: Optional[dict[str, str]], out_dir: Path, timeout_s: float,
             device_map: Optional[dict[int, int]] = None,
             windows: Optional[Sequence[tuple[str, int, int]]] = None,
             graph_trace: str = 'node') -> dict[str, Any]:
    """Profile ``cmd`` with nsys (CUDA + NVTX + OS runtime), export sqlite and
    analyse it with :func:`analyze_nsys_sqlite`.

    Returns {'cmd', 'returncode', 'timed_out', 'wall_s', 'report', 'sqlite',
    'log', 'flags_used', 'notes', 'analysis'} or {'error', ...}."""
    nsys = _which('nsys', NSYS_DEFAULT)
    if not nsys:
        return {'error': 'nsys not installed'}
    out_dir = Path(out_dir)
    out_dir.mkdir(parents=True, exist_ok=True)
    base = out_dir / 'nsys_report'
    flags = nsys_profile_flags(nsys)
    notes: list[str] = []
    full = [nsys, 'profile']
    if '--trace' not in flags:
        return {'error': 'nsys profile --help does not list --trace', 'flags_seen': sorted(flags)}
    full.append('--trace=cuda,nvtx,osrt')
    optional = [('--sample', 'none'), ('--cpuctxsw', 'none'), ('--force-overwrite', 'true'),
                ('--cuda-graph-trace', graph_trace), ('--export', 'sqlite')]
    for flag, val in optional:
        if flag in flags:
            full.append(f'{flag}={val}')
        else:
            notes.append(f'{flag} not supported by this nsys')
    full += ['--output', str(base), '--'] + list(cmd)
    log = out_dir / 'nsys_output.txt'
    t0 = time.monotonic()
    with open(log, 'w') as fh:
        rc, timed_out = _run_bounded(full, env, timeout_s, fh, subprocess.STDOUT, grace_s=180.0)
    wall = time.monotonic() - t0
    report, sqlite_path = Path(str(base) + '.nsys-rep'), Path(str(base) + '.sqlite')
    if report.exists() and not sqlite_path.exists():
        notes.append('sqlite not produced by profile --export; running nsys export')
        with open(log, 'a') as fh:
            _run_bounded([nsys, 'export', '--type', 'sqlite', '--force-overwrite', 'true',
                          '--output', str(sqlite_path), str(report)], None, 600.0,
                         fh, subprocess.STDOUT)
    result: dict[str, Any] = {'cmd': full, 'returncode': rc, 'timed_out': timed_out,
                              'wall_s': wall, 'report': str(report) if report.exists() else None,
                              'sqlite': str(sqlite_path) if sqlite_path.exists() else None,
                              'log': str(log), 'flags_used': full[2:full.index('--output')],
                              'notes': notes, 'analysis': None}
    failure = nsys_failure(log.read_text(errors='replace') if log.exists() else '')
    if failure or not report.exists():
        # nsys can exit 0 after a fatal error in its daemon and write no report.
        result['status'] = 'failed'
        result['reason'] = failure or 'nsys produced no report'
    else:
        result['status'] = 'ok'
    if sqlite_path.exists():
        try:
            result['analysis'] = analyze_nsys_sqlite(sqlite_path, device_map, windows)
        except sqlite3.Error as exc:
            result['notes'].append(f'sqlite analysis failed: {exc}')
    return result


# --------------------------------------------------------------------------
# Opt-in ftrace function profiler for nvidia_rs
# --------------------------------------------------------------------------

_TRACE_STAT_ROW = re.compile(
    r'^\s*(?P<name>\S+)\s+(?P<hit>\d+)'
    r'(?:\s+(?P<time>[\d.]+)\s*(?P<tu>[un]s)\s+(?P<avg>[\d.]+)\s*(?P<au>[un]s)'
    r'\s+(?P<s2>[\d.]+)\s*(?P<su>[un]s))?\s*$')


def _to_us(val: str, unit: str) -> float:
    return float(val) / 1000.0 if unit == 'ns' else float(val)


def parse_trace_stat(texts: Sequence[str]) -> dict[str, Any]:
    """Parse trace_stat/function<cpu> outputs (one string per CPU) and merge
    them per function. Times are microseconds (ftrace prints ``us``).

    Returns {name: {hit, time_us, avg_us, s2_us, cpus}}; time fields are None
    when the kernel profiles hit counts only. ``s2_us`` is the pooled
    variance across CPUs as printed by ftrace (its unit is us^2 although
    ftrace labels it ``us``)."""
    per_fn: dict[str, list[tuple[int, Optional[float], Optional[float], Optional[float]]]] = {}
    for text in texts:
        for line in text.splitlines():
            m = _TRACE_STAT_ROW.match(line)
            if not m or m['name'] in ('Function', '--------'):
                continue
            hit = int(m['hit'])
            if m['time'] is None:
                per_fn.setdefault(m['name'], []).append((hit, None, None, None))
            else:
                per_fn.setdefault(m['name'], []).append(
                    (hit, _to_us(m['time'], m['tu']), _to_us(m['avg'], m['au']),
                     _to_us(m['s2'], m['su'])))
    out: dict[str, Any] = {}
    for name, parts in per_fn.items():
        hits = sum(p[0] for p in parts)
        timed = [p for p in parts if p[1] is not None]
        if timed and hits:
            total = 0.0
            ss_parts: list[float] = []
            for hit, t_us, avg, s2_part in timed:
                total += t_us or 0.0
            mean = total / hits
            for hit, t_us, avg, s2_part in timed:
                ss_parts.append(max(hit - 1, 0) * (s2_part or 0.0) + hit * ((avg or 0.0) - mean) ** 2)
            ss = sum(ss_parts)
            s2: Optional[float] = ss / (hits - 1) if hits > 1 else 0.0
            out[name] = {'hit': hits, 'time_us': total, 'avg_us': mean, 's2_us': s2,
                         'cpus': len(parts)}
        else:
            out[name] = {'hit': hits, 'time_us': None, 'avg_us': None, 's2_us': None,
                         'cpus': len(parts)}
    return out


def parse_available_filter_functions(text: str, module: str = 'nvidia_rs') -> list[str]:
    """Function names from available_filter_functions owned by ``module``."""
    names = []
    for line in text.splitlines():
        parts = line.split()
        if len(parts) >= 2 and parts[1] == f'[{module}]':
            names.append(parts[0])
    return names


def _load_probe_plan() -> Any:
    path = REPO_ROOT / 'tools' / 'hotpath_probe_plan.py'
    spec = importlib.util.spec_from_file_location('_nv_hotpath_probe_plan', path)
    if spec is None or spec.loader is None:
        raise ImportError(f'cannot load {path}')
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


def driver_symbols_from_plan(available: Sequence[str]) -> list[str]:
    """Resolve tools/hotpath_probe_plan.py's targets (TARGETS patterns plus
    the RM API lock wrappers its ``resolve`` pairs) against ``available``."""
    plan_mod = _load_probe_plan()
    # Reuse the plan's resolver by feeding it nm-style lines.
    plan = plan_mod.resolve('\n'.join(f'0 t {s}' for s in available))
    chosen = list(plan['targets'].values()) + list(plan['lock_hold_targets'].values())
    for matches in plan['ambiguous'].values():
        chosen.extend(matches)
    return list(dict.fromkeys(chosen))


def _sudo_read(path: Path, timeout_s: float = 10.0) -> Optional[str]:
    try:
        res = subprocess.run(['sudo', '-n', 'cat', str(path)], stdin=subprocess.DEVNULL,
                             capture_output=True, text=True, timeout=timeout_s, check=False)
    except (OSError, subprocess.TimeoutExpired):
        return None
    return res.stdout if res.returncode == 0 else None


def _sudo_write(path: Path, data: str, timeout_s: float = 10.0) -> bool:
    try:
        res = subprocess.run(['sudo', '-n', 'tee', str(path)], input=data, text=True,
                             stdout=subprocess.DEVNULL, stderr=subprocess.PIPE,
                             timeout=timeout_s, check=False)
    except (OSError, subprocess.TimeoutExpired):
        return False
    return res.returncode == 0


def default_driver_symbols(module: str = 'nvidia_rs',
                           available_text: Optional[str] = None) -> list[str]:
    """Probe-plan symbols that ftrace can actually filter on (needs sudo -n to
    read available_filter_functions unless ``available_text`` is given)."""
    if available_text is None:
        available_text = _sudo_read(TRACEFS / 'available_filter_functions', timeout_s=60.0) or ''
    return driver_symbols_from_plan(parse_available_filter_functions(available_text, module))


def _possible_cpus(text: Optional[str] = None) -> list[int]:
    if text is None:
        try:
            text = Path('/sys/devices/system/cpu/possible').read_text()
        except OSError:
            return list(range(os.cpu_count() or 1))
    cpus: list[int] = []
    for part in text.strip().split(','):
        lo, _, hi = part.partition('-')
        if lo.isdigit():
            cpus.extend(range(int(lo), int(hi or lo) + 1))
    return cpus


class DriverFtrace:
    """OPT-IN kernel function profiler for nvidia_rs functions via the
    tracefs function profiler (``set_ftrace_filter`` +
    ``function_profile_enabled``), driven through ``sudo -n tee``.

    Refuses to start if ftrace is already in use (non-empty filter or
    profiling already on). Always restores (profiling off, filter cleared)
    in stop()'s finally block and via atexit. Hit counts are exact; times
    (if the kernel has the function-graph tracer) are inclusive wall time and
    include sleeping."""

    def __init__(self, symbols: Sequence[str], out_dir: Path, tracefs: Path = TRACEFS,
                 module: str = 'nvidia_rs') -> None:
        self.symbols = list(symbols)
        self.out_dir = Path(out_dir)
        self.tracefs = Path(tracefs)
        self.module = module
        self.selected: list[str] = []
        self.skipped: list[str] = []
        self._armed = False
        self._atexit = False
        self._t0 = 0.0

    def start(self) -> dict[str, Any]:
        if not _sudo_ok():
            raise RuntimeError('DriverFtrace needs passwordless sudo (sudo -n true failed)')
        avail_text = _sudo_read(self.tracefs / 'available_filter_functions', timeout_s=60.0)
        if avail_text is None:
            raise RuntimeError('cannot read available_filter_functions')
        avail = set(parse_available_filter_functions(avail_text, self.module))
        self.selected = [s for s in self.symbols if s in avail]
        self.skipped = [s for s in self.symbols if s not in avail]
        if not self.selected:
            raise RuntimeError('none of the requested symbols is traceable in ' + self.module)
        enabled = (_sudo_read(self.tracefs / 'function_profile_enabled') or '').strip()
        current = (_sudo_read(self.tracefs / 'set_ftrace_filter') or '').strip()
        if enabled not in ('', '0') or (current and not current.startswith('####')):
            raise RuntimeError('ftrace already in use (filter set or profiler on); refusing')
        if not self._atexit:
            atexit.register(self.restore)
            self._atexit = True
        self._armed = True
        try:
            if not _sudo_write(self.tracefs / 'set_ftrace_filter', '\n'.join(self.selected) + '\n'):
                raise RuntimeError('writing set_ftrace_filter failed')
            if not _sudo_write(self.tracefs / 'function_profile_enabled', '1\n'):
                raise RuntimeError('enabling function_profile_enabled failed')
        except BaseException:
            self.restore()
            raise
        self._t0 = time.monotonic()
        return {'selected': self.selected, 'skipped': self.skipped}

    def restore(self) -> bool:
        """Profiler off and filter cleared. Safe to call repeatedly."""
        if not self._armed:
            return True
        ok = _sudo_write(self.tracefs / 'function_profile_enabled', '0\n')
        ok = _sudo_write(self.tracefs / 'set_ftrace_filter', '') and ok
        if ok:
            self._armed = False
        return ok

    def stop(self) -> dict[str, Any]:
        """Returns {selected, skipped, duration_s, raw_file, functions:
        {name: {hit, time_us, avg_us, s2_us, cpus}}, restored, note}."""
        result: dict[str, Any] = {'selected': self.selected, 'skipped': self.skipped,
                                  'duration_s': time.monotonic() - self._t0}
        try:
            texts = []
            for cpu in _possible_cpus():
                txt = _sudo_read(self.tracefs / 'trace_stat' / f'function{cpu}')
                if txt:
                    texts.append(txt)
            self.out_dir.mkdir(parents=True, exist_ok=True)
            raw = self.out_dir / 'ftrace_trace_stat.txt'
            raw.write_text('\n'.join(texts))
            result['raw_file'] = str(raw)
            result['functions'] = parse_trace_stat(texts)
        finally:
            result['restored'] = self.restore()
        result['note'] = ('ftrace function profiler: exact hit counts; time is inclusive '
                          'wall time (includes sleeps/waits) and adds per-call overhead')
        return result


# --------------------------------------------------------------------------
# Driver counters (read-only)
# --------------------------------------------------------------------------

_EXPOSE_C = re.compile(
    r'\b(proc_create(?:_single(?:_data)?|_data)?|debugfs_create_\w+|DEVICE_ATTR(?:_RO|_RW|_WO)?|'
    r'sysfs_create_\w+)\s*\(\s*(?:"(?P<name>[^"]*)"|(?P<expr>[A-Za-z0-9_]+)\s*[,)])')
_COUNTER_HINT = re.compile(r'fault|replay|dma|uvm|migrat|evict|counter', re.I)


def _read_small(path: Path, limit: int = 65536) -> Optional[str]:
    try:
        with open(path, 'rb') as fh:
            return fh.read(limit).decode('utf-8', 'replace')
    except OSError:
        return None


def scan_exposed_interfaces(repo_root: Path = REPO_ROOT) -> list[dict[str, Any]]:
    """procfs/sysfs/debugfs entries created by the driver sources (C shim and
    the integrated UVM node), with a flag for fault/DMA/UVM-counter-like names."""
    files = sorted((repo_root / 'kernel-open' / 'nvidia').glob('*.c'))
    files.append(repo_root / 'src' / 'nvidia' / 'kernel' / 'uvm_node.rs')
    found = []
    for f in files:
        text = _read_small(f, limit=1 << 26)
        if not text:
            continue
        for lineno, line in enumerate(text.splitlines(), 1):
            for m in _EXPOSE_C.finditer(line):
                # DEVICE_ATTR_* takes a bare identifier; other calls a string literal
                # (a non-literal first argument has no static name).
                name = m['name'] if m['name'] is not None else (
                    m['expr'] if m.group(1).startswith('DEVICE_ATTR') else None)
                found.append({'file': str(f.relative_to(repo_root)), 'line': lineno,
                              'kind': m.group(1), 'name': name,
                              'counter_like': bool(name and _COUNTER_HINT.search(name))})
    return found


def driver_counters(proc_root: Path = Path('/proc'), sys_root: Path = Path('/sys'),
                    repo_root: Path = REPO_ROOT,
                    gpu_bdfs: Optional[Sequence[str]] = None) -> dict[str, Any]:
    """Read-only snapshot of driver-exposed state. Never opens /dev/nvidia*.

    Note: gpus/<bdf>/information briefly takes the nvidia_rs RM API lock;
    pass ``gpu_bdfs`` to limit it to the GPUs under test and call this
    outside timed regions. Returns {'time_unix', 'proc': {relpath: text},
    'gpus': {bdf: information text}, 'module_params': {module: {param:
    value}}, 'exposed_interfaces': [...], 'uvm_fault_dma_counters': {path:
    text}, 'notes'}."""
    out: dict[str, Any] = {'time_unix': time.time(), 'proc': {}, 'gpus': {},
                           'module_params': {}, 'uvm_fault_dma_counters': {}, 'notes': []}
    base = proc_root / 'driver' / 'nvidia'
    for name in ('version', 'params', 'registry'):
        txt = _read_small(base / name)
        if txt is not None:
            out['proc'][name] = txt
    gpus_dir = base / 'gpus'
    if gpus_dir.is_dir():
        for d in sorted(gpus_dir.iterdir()):
            if gpu_bdfs is not None and d.name not in gpu_bdfs:
                continue
            txt = _read_small(d / 'information')
            if txt is not None:
                out['gpus'][d.name] = txt
    for mod_dir in sorted((sys_root / 'module').glob('nvidia_rs*')):
        params = {}
        pdir = mod_dir / 'parameters'
        if pdir.is_dir():
            for p in sorted(pdir.iterdir()):
                txt = _read_small(p, limit=4096)
                if txt is not None:
                    params[p.name] = txt.strip()
        out['module_params'][mod_dir.name] = params
    exposed = scan_exposed_interfaces(repo_root)
    out['exposed_interfaces'] = exposed
    candidates = [proc_root / 'driver' / 'nvidia-uvm']
    for e in exposed:
        if e['counter_like']:
            candidates.extend(base.rglob(e['name']) if base.is_dir() else [])
    for cand in candidates:
        paths = [cand] if cand.is_file() else (sorted(p for p in cand.rglob('*') if p.is_file())
                                               if cand.is_dir() else [])
        for p in paths:
            txt = _read_small(p)
            if txt is not None:
                out['uvm_fault_dma_counters'][str(p)] = txt
    if not any(e['counter_like'] for e in exposed):
        out['notes'].append('no UVM fault/replay/DMA counters are exposed via procfs, sysfs or '
                            'debugfs by kernel-open/nvidia/*.c or src/nvidia/kernel/uvm_node.rs')
    return out


# --------------------------------------------------------------------------
# Formatting
# --------------------------------------------------------------------------

def _f(v: Any, fmt: str = '{:.1f}') -> str:
    return 'n/a' if v is None else fmt.format(v)


def format_cpu_profile(data: dict[str, Any]) -> str:
    """Human-readable summary of a CpuSampler.stop() result."""
    lines = [f"CPU profile pid={data.get('pid')} wall={_f(data.get('wall_s'), '{:.2f}')}s"]
    delta = data.get('proc_delta')
    if delta:
        t = delta['totals']
        lines.append(f"  /proc: user {_f(t['utime_s'], '{:.2f}')}s  kernel {_f(t['stime_s'], '{:.2f}')}s"
                     f"  (kernel {_f((t['kernel_fraction'] or 0) * 100 if t['kernel_fraction'] is not None else None)}%)"
                     f"  avg cores busy {_f(t['cores_busy_avg'], '{:.2f}')}"
                     f"  vol/invol ctxsw {t['voluntary_ctxt_switches']}/{t['nonvoluntary_ctxt_switches']}")
    ps = data.get('pidstat')
    if ps and ps.get('threads'):
        lines.append('  top threads (pidstat avg):  tid  name  %usr %sys %CPU cswch/s nvcswch/s')
        for th in ps['threads'][:8]:
            lines.append(f"    {th['tid']:>7} {th['name'][:16]:<16} {_f(th['usr']):>6} {_f(th['system']):>5}"
                         f" {_f(th['cpu']):>6} {_f(th['cswch_s']):>8} {_f(th['nvcswch_s']):>8}")
    mp = data.get('mpstat')
    if mp and mp.get('all'):
        a = mp['all']
        lines.append(f"  system: usr {_f(a.get('usr'))}% sys {_f(a.get('sys'))}% "
                     f"iowait {_f(a.get('iowait'))}% idle {_f(a.get('idle'))}%")
    perf = data.get('perf_stat')
    if perf:
        lines.append('  perf: ' + ' '.join(f'{k}={_f(perf.get(k), "{:.0f}")}' for k in PERF_EVENTS)
                     + f" IPC={_f(perf.get('ipc'), '{:.2f}')}")
    hint = data.get('submission_bound_hint')
    if hint:
        lines.append(f"  {hint['label']}: {hint['likely_submission_bound']} ({hint['reason']})")
    for note in data.get('notes', []):
        lines.append(f'  note: {note}')
    return '\n'.join(lines)


def format_driver_profile(data: dict[str, Any]) -> str:
    """Summary of a DriverFtrace.stop() and/or driver_counters() result
    (pass {'ftrace': ..., 'counters': ...} or either dict directly)."""
    ftrace = data.get('ftrace') if 'ftrace' in data else (data if 'functions' in data else None)
    counters = data.get('counters') if 'counters' in data else (
        data if 'module_params' in data else None)
    lines = ['Driver profile']
    if ftrace:
        lines.append(f"  ftrace over {_f(ftrace.get('duration_s'), '{:.2f}')}s, restored="
                     f"{ftrace.get('restored')}; skipped (not traceable): {ftrace.get('skipped') or []}")
        fns = sorted(ftrace.get('functions', {}).items(),
                     key=lambda kv: (kv[1]['time_us'] or 0, kv[1]['hit']), reverse=True)
        for name, st in fns[:20]:
            lines.append(f"    {name[:60]:<60} hit={st['hit']:>9} time={_f(st['time_us'], '{:.0f}')}us"
                         f" avg={_f(st['avg_us'], '{:.2f}')}us")
        if ftrace.get('note'):
            lines.append(f"  note: {ftrace['note']}")
    if counters:
        ver = (counters.get('proc', {}).get('version') or '').strip().splitlines()
        if ver:
            lines.append(f'  version: {ver[0]}')
        for mod, params in counters.get('module_params', {}).items():
            lines.append(f'  /sys/module/{mod}/parameters: {len(params)} entries')
        lines.append(f"  gpus with information: {sorted(counters.get('gpus', {}))}")
        uvm = counters.get('uvm_fault_dma_counters', {})
        lines.append(f'  UVM fault/DMA counter files read: {len(uvm)}')
        for note in counters.get('notes', []):
            lines.append(f'  note: {note}')
    return '\n'.join(lines)
