#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Offline tests for tools/llama_turing_2gpu/profiling.py.

The pidstat/mpstat/strace fixtures are real outputs captured on this host
(sysstat 12.6.1, strace) from ``sleep 1`` and a two-thread Python spinner;
the mpstat fixtures keep only the all/CPU 0-3 rows. No GPU is used.
"""
import importlib.util
import sqlite3
import unittest
from pathlib import Path
import tempfile

ROOT = Path(__file__).resolve().parents[1]
_SPEC = importlib.util.spec_from_file_location(
    'llama_turing_2gpu_profiling', ROOT / 'tools' / 'llama_turing_2gpu' / 'profiling.py')
prof = importlib.util.module_from_spec(_SPEC)
_SPEC.loader.exec_module(prof)

PIDSTAT_12H_SLEEP = 'Linux 6.8.0-155-generic (algore-8000) \t12/18/2026 \t_x86_64_\t(36 CPU)\n\n# Time        UID      TGID       TID    %usr %system  %guest   %wait    %CPU   CPU   cswch/s nvcswch/s  Command\n03:25:46 PM  1000     86433         -    0.00    0.00    0.00    0.00    0.00    20      0.00      0.00  sleep\n03:25:46 PM  1000         -     86433    0.00    0.00    0.00    0.00    0.00    20      0.00      0.00  |__sleep\n\n# Time        UID      TGID       TID    %usr %system  %guest   %wait    %CPU   CPU   cswch/s nvcswch/s  Command\n03:25:47 PM  1000     86433         -    0.00    0.00    0.00    0.00    0.00    20      0.00      0.00  sleep\n03:25:47 PM  1000         -     86433    0.00    0.00    0.00    0.00    0.00    20      0.00      0.00  |__sleep\n'

PIDSTAT_24H_THREADS = 'Linux 6.8.0-155-generic (algore-8000) \t12/18/26 \t_x86_64_\t(36 CPU)\n\n# Time        UID      TGID       TID    %usr %system  %guest   %wait    %CPU   CPU   cswch/s nvcswch/s  Command\n15:26:06     1000     86961         -  100.00    1.00    0.00    0.00  101.00     6      0.00      0.00  python3\n15:26:06     1000         -     86961    0.00    0.00    0.00    0.00    0.00     6      0.00      0.00  |__python3\n15:26:06     1000         -     86964   50.00    0.00    0.00    0.00   50.00     4    169.00     13.00  |__python3\n15:26:06     1000         -     86965   50.00    0.00    0.00    0.00   50.00    13    164.00     18.00  |__python3\n\n# Time        UID      TGID       TID    %usr %system  %guest   %wait    %CPU   CPU   cswch/s nvcswch/s  Command\n15:26:07     1000     86961         -  100.00    0.00    0.00    0.00  100.00     6      0.00      0.00  python3\n15:26:07     1000         -     86961    0.00    0.00    0.00    0.00    0.00     6      0.00      0.00  |__python3\n15:26:07     1000         -     86964   50.00    0.00    0.00    0.00   50.00    15    195.00     14.00  |__python3\n15:26:07     1000         -     86965   50.00    0.00    0.00    0.00   50.00     4    183.00      6.00  |__python3\n'

MPSTAT_12H = 'Linux 6.8.0-155-generic (algore-8000) \t12/18/2026 \t_x86_64_\t(36 CPU)\n\n03:25:48 PM  CPU    %usr   %nice    %sys %iowait    %irq   %soft  %steal  %guest  %gnice   %idle\n03:25:49 PM  all   14.11    0.00    2.93    0.00    0.00    0.00    0.00    0.00    0.00   82.96\n03:25:49 PM    0    4.17    0.00    0.00    0.00    0.00    0.00    0.00    0.00    0.00   95.83\n03:25:49 PM    1    3.03    0.00    1.01    0.00    0.00    0.00    0.00    0.00    0.00   95.96\n\nAverage:     CPU    %usr   %nice    %sys %iowait    %irq   %soft  %steal  %guest  %gnice   %idle\nAverage:     all   14.11    0.00    2.93    0.00    0.00    0.00    0.00    0.00    0.00   82.96\nAverage:       0    4.17    0.00    0.00    0.00    0.00    0.00    0.00    0.00    0.00   95.83\nAverage:       1    3.03    0.00    1.01    0.00    0.00    0.00    0.00    0.00    0.00   95.96\n'

MPSTAT_24H_2INTERVALS = 'Linux 6.8.0-155-generic (algore-8000) \t12/18/26 \t_x86_64_\t(36 CPU)\n\n15:25:59     CPU    %usr   %nice    %sys %iowait    %irq   %soft  %steal  %guest  %gnice   %idle\n15:26:00     all   10.56    0.00    2.42    0.00    0.00    0.00    0.00    0.00    0.00   87.02\n15:26:00       0    3.06    0.00    1.02    0.00    0.00    0.00    0.00    0.00    0.00   95.92\n15:26:00       1    6.06    0.00    1.01    0.00    0.00    0.00    0.00    0.00    0.00   92.93\n15:26:00       2    0.00    0.00    0.00    0.00    0.00    0.00    0.00    0.00    0.00  100.00\n15:26:00       3   12.12    0.00    1.01    0.00    0.00    0.00    0.00    0.00    0.00   86.87\n\n15:26:00     CPU    %usr   %nice    %sys %iowait    %irq   %soft  %steal  %guest  %gnice   %idle\n15:26:01     all    9.99    0.00    2.37    0.00    0.00    0.00    0.00    0.00    0.00   87.64\n15:26:01       0    3.12    0.00    1.04    0.00    0.00    0.00    0.00    0.00    0.00   95.83\n15:26:01       1    7.92    0.00    0.99    0.00    0.00    0.00    0.00    0.00    0.00   91.09\n15:26:01       2    1.01    0.00    0.00    0.00    0.00    0.00    0.00    0.00    0.00   98.99\n15:26:01       3    6.00    0.00    1.00    0.00    0.00    0.00    0.00    0.00    0.00   93.00\n\nAverage:     CPU    %usr   %nice    %sys %iowait    %irq   %soft  %steal  %guest  %gnice   %idle\nAverage:     all   10.28    0.00    2.39    0.00    0.00    0.00    0.00    0.00    0.00   87.33\nAverage:       0    3.09    0.00    1.03    0.00    0.00    0.00    0.00    0.00    0.00   95.88\nAverage:       1    7.00    0.00    1.00    0.00    0.00    0.00    0.00    0.00    0.00   92.00\nAverage:       2    0.50    0.00    0.00    0.00    0.00    0.00    0.00    0.00    0.00   99.50\nAverage:       3    9.05    0.00    1.01    0.00    0.00    0.00    0.00    0.00    0.00   89.95\n'

STRACE_SLEEP = '% time     seconds  usecs/call     calls    errors syscall\n------ ----------- ----------- --------- --------- ----------------\n 99.83    1.000156     1000156         1           clock_nanosleep\n  0.06    0.000574         573         1           execve\n  0.03    0.000344          19        18        14 openat\n  0.02    0.000215          23         9           mmap\n  0.01    0.000099          16         6           close\n  0.01    0.000080          26         3           mprotect\n  0.01    0.000068          16         4           fstat\n  0.01    0.000055          18         3           read\n  0.00    0.000049          16         3         3 newfstatat\n  0.00    0.000049          16         3           brk\n  0.00    0.000031          15         2           pread64\n  0.00    0.000020          20         1         1 access\n  0.00    0.000016          16         1           getrandom\n  0.00    0.000016          15         1           prlimit64\n  0.00    0.000015          15         1           arch_prctl\n  0.00    0.000015          14         1           rseq\n  0.00    0.000015          14         1           set_tid_address\n  0.00    0.000015          14         1           set_robust_list\n------ ----------- ----------- --------- --------- ----------------\n100.00    1.001831       16697        60        18 total\n'

TRACE_STAT_CPU0 = """  Function                               Hit    Time            Avg             s^2
  --------                               ---    ----            ---             ---
  nv_rs_rmapi_ioctl                     1000    5000.000 us     5.000 us        4.000 us    
  nv_rs_rmapi_node_lock                  500    250.500 us      0.501 us        0.010 us    
"""
TRACE_STAT_CPU1 = """  Function                               Hit    Time            Avg             s^2
  --------                               ---    ----            ---             ---
  nv_rs_rmapi_ioctl                     1000    7000.000 us     7.000 us        4.000 us    
"""
TRACE_STAT_HITS_ONLY = """  Function                               Hit
  --------                               ---
  nv_rs_uvm_cpu_to_dma                    42
"""


class PidstatTests(unittest.TestCase):
    def test_threads_24h(self):
        r = prof.parse_pidstat(PIDSTAT_24H_THREADS)
        self.assertEqual(r['process']['cpu'], 100.5)
        self.assertEqual([t['tid'] for t in r['threads']][:2], [86964, 86965])
        top = r['threads'][0]
        self.assertEqual(top['name'], 'python3')
        self.assertEqual(top['samples'], 2)
        self.assertAlmostEqual(top['cpu'], 50.0)
        self.assertAlmostEqual(top['cswch_s'], 182.0)
        self.assertAlmostEqual(top['nvcswch_s'], 13.5)
        self.assertEqual(top['cores'], [4, 15])
        self.assertEqual(r['threads'][-1]['cpu'], 0.0)

    def test_12h_time_with_am_pm(self):
        r = prof.parse_pidstat(PIDSTAT_12H_SLEEP)
        self.assertEqual(r['process']['name'], 'sleep')
        self.assertEqual(r['process']['samples'], 2)
        self.assertEqual(len(r['threads']), 1)
        self.assertEqual(r['threads'][0]['tid'], 86433)
        self.assertEqual(r['threads'][0]['cores'], [20])


class MpstatTests(unittest.TestCase):
    def test_average_block_preferred(self):
        r = prof.parse_mpstat(MPSTAT_24H_2INTERVALS)
        self.assertEqual(r['source'], 'average')
        self.assertEqual(r['all']['usr'], 10.28)
        self.assertEqual(r['all']['idle'], 87.33)
        self.assertEqual(sorted(r['per_cpu']), [0, 1, 2, 3])
        self.assertEqual(r['per_cpu'][3]['usr'], 9.05)
        self.assertEqual(r['intervals'], 2)

    def test_mean_without_average(self):
        text = '\n'.join(l for l in MPSTAT_24H_2INTERVALS.splitlines()
                         if not l.startswith('Average:'))
        r = prof.parse_mpstat(text)
        self.assertEqual(r['source'], 'mean')
        self.assertAlmostEqual(r['all']['usr'], (10.56 + 9.99) / 2)

    def test_12h(self):
        r = prof.parse_mpstat(MPSTAT_12H)
        self.assertEqual(r['all']['sys'], 2.93)
        self.assertEqual(r['per_cpu'][1]['usr'], 3.03)


class StraceTests(unittest.TestCase):
    def test_summary(self):
        r = prof.parse_strace_summary(STRACE_SLEEP)
        self.assertEqual(r['total']['calls'], 60)
        self.assertEqual(r['total']['errors'], 18)
        self.assertEqual(r['syscalls']['openat'],
                         {'calls': 18, 'errors': 14, 'seconds': 0.000344,
                          'usecs_per_call': 19, 'pct': 0.03})
        self.assertEqual(r['syscalls']['clock_nanosleep']['errors'], 0)
        self.assertEqual(len(r['syscalls']), 18)
        self.assertNotIn('total', r['syscalls'])


class SubmissionHintTests(unittest.TestCase):
    def test_hint(self):
        self.assertTrue(prof.submission_bound_hint(97.0, 0.3)['likely_submission_bound'])
        self.assertFalse(prof.submission_bound_hint(97.0, 0.9)['likely_submission_bound'])
        self.assertIsNone(prof.submission_bound_hint(97.0, None)['likely_submission_bound'])
        self.assertIn('HEURISTIC', prof.submission_bound_hint(None, None)['label'])


class TraceStatTests(unittest.TestCase):
    def test_merge_cpus(self):
        r = prof.parse_trace_stat([TRACE_STAT_CPU0, TRACE_STAT_CPU1])
        io = r['nv_rs_rmapi_ioctl']
        self.assertEqual(io['hit'], 2000)
        self.assertEqual(io['cpus'], 2)
        self.assertAlmostEqual(io['time_us'], 12000.0)
        self.assertAlmostEqual(io['avg_us'], 6.0)
        # pooled: (999*4 + 1000*1 + 999*4 + 1000*1) / 1999
        self.assertAlmostEqual(io['s2_us'], (2 * 999 * 4 + 2000) / 1999)
        self.assertEqual(r['nv_rs_rmapi_node_lock']['hit'], 500)
        self.assertNotIn('Function', r)

    def test_hits_only(self):
        r = prof.parse_trace_stat([TRACE_STAT_HITS_ONLY])
        self.assertEqual(r['nv_rs_uvm_cpu_to_dma'], {'hit': 42, 'time_us': None, 'avg_us': None,
                                                     's2_us': None, 'cpus': 1})

    def test_available_filter_functions_and_plan_symbols(self):
        text = ('nv_rs_rmapi_ioctl [nvidia_rs]\nnv_rs_rmapi_node_lock [nvidia_rs]\n'
                'nv_rs_rmapi_node_trylock [nvidia_rs]\nnv_rs_rmapi_node_unlock [nvidia_rs]\n'
                'nv_rs_uvm_cpu_to_dma [nvidia_rs]\nnv_rs_other [nvidia_rs]\n'
                'nv_rs_uvm_dma_find [nvidia]\nschedule\n')
        names = prof.parse_available_filter_functions(text)
        self.assertNotIn('nv_rs_uvm_dma_find', names)
        self.assertNotIn('schedule', names)
        syms = prof.default_driver_symbols(available_text=text)
        self.assertEqual(sorted(syms), sorted([
            'nv_rs_rmapi_ioctl', 'nv_rs_rmapi_node_lock', 'nv_rs_rmapi_node_trylock',
            'nv_rs_rmapi_node_unlock', 'nv_rs_uvm_cpu_to_dma']))


def _make_nsys_db(path):
    c = sqlite3.connect(path)
    c.executescript("""
    CREATE TABLE StringIds (id INTEGER NOT NULL PRIMARY KEY, value TEXT NOT NULL);
    CREATE TABLE CUPTI_ACTIVITY_KIND_KERNEL (start INTEGER NOT NULL, end INTEGER NOT NULL,
        deviceId INTEGER NOT NULL, contextId INTEGER NOT NULL, streamId INTEGER NOT NULL,
        correlationId INTEGER, demangledName INTEGER NOT NULL, shortName INTEGER NOT NULL);
    CREATE TABLE CUPTI_ACTIVITY_KIND_MEMCPY (start INTEGER NOT NULL, end INTEGER NOT NULL,
        deviceId INTEGER NOT NULL, contextId INTEGER NOT NULL, streamId INTEGER NOT NULL,
        correlationId INTEGER, bytes INTEGER NOT NULL, copyKind INTEGER NOT NULL);
    CREATE TABLE CUPTI_ACTIVITY_KIND_RUNTIME (start INTEGER NOT NULL, end INTEGER NOT NULL,
        eventClass INTEGER NOT NULL, globalTid INTEGER, correlationId INTEGER,
        nameId INTEGER NOT NULL, returnValue INTEGER NOT NULL);
    CREATE TABLE ENUM_CUDA_MEMCPY_OPER (id INTEGER NOT NULL PRIMARY KEY, name TEXT, label TEXT);
    CREATE TABLE TARGET_INFO_GPU (vmId INTEGER NOT NULL, id INTEGER NOT NULL, name TEXT,
        busLocation TEXT);
    CREATE TABLE TARGET_INFO_SESSION_START_TIME (utcEpochNs INTEGER, utcTime TEXT,
        localTime TEXT, systemClockNs INTEGER);
    INSERT INTO StringIds VALUES (1, 'gemm'), (2, 'softmax'), (3, 'cudaLaunchKernel'),
        (4, 'cudaStreamSynchronize');
    INSERT INTO ENUM_CUDA_MEMCPY_OPER VALUES (1, 'CUDA_MEMCPY_KIND_HTOD', 'Host-to-Device'),
        (10, 'CUDA_MEMCPY_KIND_PTOP', 'Peer-to-Peer');
    INSERT INTO TARGET_INFO_GPU VALUES (0, 2, 'Quadro RTX 8000', '0000:67:00.0'),
        (0, 3, 'Quadro RTX 8000', '0000:68:00.0');
    INSERT INTO TARGET_INFO_SESSION_START_TIME VALUES (1000000000000, '', '', 0);
    -- device 2: [0,100) [50,150) overlap -> [0,150); gap 5ns; [155,200); gap 20us;
    --           [20155,20200); gap 2ms; [2020200, 2020300)
    INSERT INTO CUPTI_ACTIVITY_KIND_KERNEL VALUES
        (0, 100, 2, 1, 7, 1, 1, 1), (50, 150, 2, 1, 8, 2, 2, 2),
        (155, 200, 2, 1, 7, 3, 1, 1), (2020200, 2020300, 2, 1, 7, 5, 2, 2),
        (0, 1000, 3, 1, 7, 6, 1, 1);
    INSERT INTO CUPTI_ACTIVITY_KIND_MEMCPY VALUES
        (20155, 20200, 2, 1, 7, 4, 4500, 1), (2000, 3000, 3, 1, 7, 7, 64000, 10);
    INSERT INTO CUPTI_ACTIVITY_KIND_RUNTIME VALUES
        (0, 10, 0, 1, 1, 3, 0), (10, 30, 0, 1, 2, 3, 0), (40, 1040, 0, 1, 0, 4, 0);
    """)
    c.commit()
    c.close()


class NsysTests(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory(dir=ROOT / 'target') if (ROOT / 'target').is_dir() \
            else tempfile.TemporaryDirectory()
        self.db = Path(self.tmp.name) / 'r.sqlite'
        _make_nsys_db(self.db)

    def tearDown(self):
        self.tmp.cleanup()

    def test_busy_and_gaps(self):
        r = prof.analyze_nsys_sqlite(self.db, device_map={2: 2, 3: 3})
        self.assertEqual(r['missing_tables'], ['CUPTI_ACTIVITY_KIND_MEMSET'])
        d2 = r['overall']['devices']['2']
        self.assertEqual(d2['physical_gpu'], 2)
        self.assertEqual(d2['busy_ns'], 150 + 45 + 45 + 100)
        self.assertEqual(d2['span_ns'], 2020300)
        self.assertEqual(d2['kernels'], 4)
        self.assertEqual(d2['memcpy'], 1)
        g = d2['gaps']
        self.assertEqual(g['count'], 3)
        self.assertEqual(g['total_idle_ns'], 5 + 19955 + 2000000)
        self.assertEqual(g['histogram']['<10us']['count'], 1)
        self.assertEqual(g['histogram']['10-100us']['count'], 1)
        self.assertEqual(g['histogram']['1-10ms']['count'], 1)
        self.assertEqual(g['histogram']['>10ms']['count'], 0)
        self.assertEqual(g['top'][0], {'gap_ns': 2000000, 'start_ns': 20200, 'end_ns': 2020200})
        d3 = r['overall']['devices']['3']
        self.assertEqual(d3['busy_ns'], 2000)
        self.assertEqual(d3['gaps']['count'], 1)
        self.assertEqual(r['gpus']['3']['bus'], '0000:68:00.0')

    def test_kernels_api_memcpy(self):
        o = prof.analyze_nsys_sqlite(self.db)['overall']
        self.assertEqual(o['top_kernels'][0]['name'], 'gemm')
        self.assertEqual(o['top_kernels'][0]['count'], 3)
        self.assertEqual(o['top_kernels'][0]['total_ns'], 1000 + 100 + 45)
        api = {a['name']: a for a in o['cuda_api']}
        self.assertEqual(api['cudaLaunchKernel']['count'], 2)
        self.assertEqual(api['cudaLaunchKernel']['avg_ns'], 15)
        self.assertEqual(api['cudaStreamSynchronize']['total_ns'], 1000)
        self.assertEqual(o['memcpy_by_kind']['Peer-to-Peer']['gbps'], 64.0)
        self.assertEqual(o['memcpy_by_kind']['Host-to-Device']['bytes'], 4500)

    def test_windows(self):
        r = prof.analyze_nsys_sqlite(self.db, windows=[('prefill', 0, 1000), ('decode', 1000, 3000000)])
        pre = r['windows']['prefill']['devices']
        self.assertEqual(pre['2']['busy_ns'], 195)
        self.assertEqual(pre['2']['span_ns'], 1000)
        self.assertEqual(pre['3']['busy_ns'], 1000)
        dec = r['windows']['decode']['devices']
        self.assertEqual(dec['2']['busy_ns'], 145)
        self.assertEqual(dec['3']['busy_ns'], 1000)
        self.assertEqual(r['windows']['decode']['memcpy_by_kind']['Peer-to-Peer']['count'], 1)
        w = prof.windows_from_unix(self.db, [('x', 1000.0, 1000.5)])
        self.assertEqual(w, [('x', 0, 500000000)])

    def test_missing_tables(self):
        empty = Path(self.tmp.name) / 'empty.sqlite'
        sqlite3.connect(empty).close()
        r = prof.analyze_nsys_sqlite(empty)
        self.assertEqual(r['overall']['devices'], {})
        self.assertEqual(len(r['missing_tables']), 5)


class FormatTests(unittest.TestCase):
    def test_format_cpu_profile(self):
        data = {'pid': 1, 'wall_s': 2.0, 'pidstat': prof.parse_pidstat(PIDSTAT_24H_THREADS),
                'mpstat': prof.parse_mpstat(MPSTAT_24H_2INTERVALS), 'proc_delta': None,
                'perf_stat': None, 'notes': ['perf not installed'],
                'submission_bound_hint': prof.submission_bound_hint(50.0, 0.2)}
        text = prof.format_cpu_profile(data)
        self.assertIn('86964', text)
        self.assertIn('idle 87.3%', text)
        self.assertIn('HEURISTIC', text)

    def test_format_driver_profile(self):
        ft = {'duration_s': 1.0, 'restored': True, 'skipped': [], 'note': 'n',
              'functions': prof.parse_trace_stat([TRACE_STAT_CPU0])}
        text = prof.format_driver_profile({'ftrace': ft, 'counters': {
            'proc': {'version': 'NVRM version: x\\n'}, 'module_params': {'nvidia_rs': {'a': '1'}},
            'gpus': {}, 'uvm_fault_dma_counters': {}, 'notes': []}})
        self.assertIn('nv_rs_rmapi_ioctl', text)
        self.assertIn('NVRM version: x', text)


class ProcTests(unittest.TestCase):
    def test_stat_with_spaces_in_comm(self):
        line = ('123 (cuda Evt) S 1 2 3 4 5 6 7 8 9 10 250 50 0 0 20 0 3 0 100 0 0 '
                + ' '.join(['0'] * 20) + ' 7 0 0')
        st = prof.parse_proc_stat(line, clk_tck=100)
        self.assertEqual(st['name'], 'cuda Evt')
        self.assertAlmostEqual(st['utime_s'], 2.5)
        self.assertAlmostEqual(st['stime_s'], 0.5)

    def test_snapshot_delta(self):
        b = {'time_unix': 0.0, 'threads': {1: {'name': 'a', 'utime_s': 1.0, 'stime_s': 0.0,
             'voluntary_ctxt_switches': 5, 'nonvoluntary_ctxt_switches': 1}}}
        a = {'time_unix': 2.0, 'threads': {1: {'name': 'a', 'utime_s': 2.5, 'stime_s': 0.5,
             'voluntary_ctxt_switches': 15, 'nonvoluntary_ctxt_switches': 2}}}
        d = prof.snapshot_delta(b, a)['totals']
        self.assertAlmostEqual(d['kernel_fraction'], 0.25)
        self.assertAlmostEqual(d['cores_busy_avg'], 1.0)
        self.assertEqual(d['voluntary_ctxt_switches'], 10)


if __name__ == '__main__':
    unittest.main()
