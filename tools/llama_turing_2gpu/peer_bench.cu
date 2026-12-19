// Peer-to-peer communication bench for the two CUDA devices visible to the
// llama_turing_2gpu suite (CUDA_DEVICE_ORDER=PCI_BUS_ID CUDA_VISIBLE_DEVICES=2,3).
//
// Emits one JSON document on stdout (schema: llama_turing_2gpu contracts,
// "Peer bench"). Diagnostics go to stderr. Every CUDA call is checked; failures
// are recorded in "errors" instead of aborting. Every wait on the GPU is a
// bounded host poll, so a stuck copy is reported (exit code 3) rather than
// hanging the process forever.
//
// Build: nvcc -O2 -arch=sm_75 -o target/llama_turing_2gpu/bin/peer_bench \
//            tools/llama_turing_2gpu/peer_bench.cu

#include <cuda_runtime.h>
#include <unistd.h>

#include <algorithm>
#include <chrono>
#include <cmath>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <sstream>
#include <string>
#include <vector>

namespace {

// ---------------------------------------------------------------- options
struct Options {
    bool quick = false;
    size_t max_bytes = size_t(1) << 30;
    int iters = 0;      // bandwidth iterations cap (0 = default)
    int lat_iters = 0;  // latency iterations (0 = default)
    double wait_timeout_s = 30.0;
    std::string expect_bus;
};

void usage() {
    fprintf(stderr,
            "usage: peer_bench [--quick] [--max-bytes N] [--iters N] [--lat-iters N]\n"
            "                  [--wait-timeout S] [--expect-bus BUS0,BUS1]\n");
}

bool parse_size(const char* s, size_t* out) {
    char* end = nullptr;
    unsigned long long v = strtoull(s, &end, 10);
    if (end == s) return false;
    std::string suf(end);
    if (suf == "" ) {}
    else if (suf == "K" || suf == "KiB") v <<= 10;
    else if (suf == "M" || suf == "MiB") v <<= 20;
    else if (suf == "G" || suf == "GiB") v <<= 30;
    else return false;
    *out = size_t(v);
    return true;
}

// ---------------------------------------------------------------- JSON helpers
std::string jstr(const std::string& s) {
    std::string o = "\"";
    for (char c : s) {
        switch (c) {
            case '"': o += "\\\""; break;
            case '\\': o += "\\\\"; break;
            case '\n': o += "\\n"; break;
            case '\t': o += "\\t"; break;
            default:
                if ((unsigned char)c < 0x20) {
                    char b[8];
                    snprintf(b, sizeof b, "\\u%04x", c);
                    o += b;
                } else {
                    o += c;
                }
        }
    }
    return o + "\"";
}

std::string jnum(double v) {
    if (!std::isfinite(v)) return "null";
    char b[64];
    snprintf(b, sizeof b, "%.6g", v);
    return b;
}

std::string jbool(bool b) { return b ? "true" : "false"; }

// ---------------------------------------------------------------- state
std::vector<std::string> g_errors;
std::vector<std::string> g_notes;
std::vector<std::string> g_results;
std::vector<std::string> g_latency;
std::vector<std::string> g_verify;
std::string g_devices = "[]";
std::string g_can_access = "{}";
std::string g_attrs = "{}";
std::string g_concurrent = "null";
bool g_peer_enabled = false;
Options g_opt;

bool ck(cudaError_t e, const char* what) {
    if (e == cudaSuccess) return true;
    std::string m = std::string(what) + ": " + cudaGetErrorName(e) + " (" + cudaGetErrorString(e) + ")";
    fprintf(stderr, "peer_bench: error: %s\n", m.c_str());
    g_errors.push_back(m);
    cudaGetLastError();  // clear non-sticky error
    return false;
}
#define CK(x) ck((x), #x)

void emit(bool aborted, int code) {
    std::ostringstream o;
    o << "{\"tool\":\"peer_bench\",\"devices\":" << g_devices << ",\"can_access_peer\":" << g_can_access
      << ",\"p2p_attributes\":" << g_attrs << ",\"peer_enabled\":" << jbool(g_peer_enabled)
      << ",\"options\":{\"quick\":" << jbool(g_opt.quick) << ",\"max_bytes\":" << g_opt.max_bytes
      << ",\"iters\":" << g_opt.iters << ",\"lat_iters\":" << g_opt.lat_iters << "}";
    auto arr = [&](const char* k, const std::vector<std::string>& v) {
        o << ",\"" << k << "\":[";
        for (size_t i = 0; i < v.size(); ++i) o << (i ? "," : "") << v[i];
        o << "]";
    };
    arr("verify", g_verify);
    arr("results", g_results);
    arr("latency", g_latency);
    o << ",\"concurrent_compute\":" << g_concurrent;
    std::vector<std::string> errs;
    for (auto& e : g_errors) errs.push_back(jstr(e));
    arr("errors", errs);
    std::vector<std::string> notes;
    for (auto& e : g_notes) notes.push_back(jstr(e));
    arr("notes", notes);
    o << ",\"aborted\":" << jbool(aborted) << ",\"exit_code\":" << code << "}\n";
    fputs(o.str().c_str(), stdout);
    fflush(stdout);
}

[[noreturn]] void abort_run(const std::string& why) {
    g_errors.push_back("ABORT: " + why);
    fprintf(stderr, "peer_bench: ABORT: %s\n", why.c_str());
    emit(true, 3);
    // The GPU may be wedged; do not attempt teardown that could block.
    _exit(3);
}

double now_s() {
    return std::chrono::duration<double>(std::chrono::steady_clock::now().time_since_epoch()).count();
}

// Bounded spin-wait; a timeout aborts the run (never retried).
void wait_stream(cudaStream_t s, const char* what) {
    double deadline = now_s() + g_opt.wait_timeout_s;
    for (;;) {
        cudaError_t e = cudaStreamQuery(s);
        if (e == cudaSuccess) return;
        if (e != cudaErrorNotReady) {
            ck(e, what);
            abort_run(std::string("stream error during ") + what);
        }
        if (now_s() > deadline) abort_run(std::string("timeout waiting for ") + what);
    }
}

struct Stats {
    double median = NAN, p95 = NAN, min = NAN, mean = NAN;
};

Stats stats(std::vector<double> v) {
    Stats s;
    if (v.empty()) return s;
    std::sort(v.begin(), v.end());
    s.min = v.front();
    s.median = v.size() % 2 ? v[v.size() / 2] : 0.5 * (v[v.size() / 2 - 1] + v[v.size() / 2]);
    size_t i95 = size_t(std::ceil(0.95 * v.size())) - 1;
    s.p95 = v[std::min(i95, v.size() - 1)];
    double sum = 0;
    for (double x : v) sum += x;
    s.mean = sum / v.size();
    return s;
}

// ---------------------------------------------------------------- kernels
__global__ void fill_pattern(uint32_t* p, size_t n, uint32_t seed) {
    for (size_t i = blockIdx.x * size_t(blockDim.x) + threadIdx.x; i < n; i += size_t(gridDim.x) * blockDim.x)
        p[i] = uint32_t(i) * 2654435761u ^ seed;
}

__global__ void check_pattern(const uint32_t* p, size_t n, uint32_t seed, unsigned long long* bad) {
    unsigned long long local = 0;
    for (size_t i = blockIdx.x * size_t(blockDim.x) + threadIdx.x; i < n; i += size_t(gridDim.x) * blockDim.x)
        if (p[i] != (uint32_t(i) * 2654435761u ^ seed)) ++local;
    if (local) atomicAdd(bad, local);
}

// Compute-bound busy kernel: register FMA chain, writes one value per thread.
__global__ void busy_kernel(float* out, int loops) {
    float a = threadIdx.x * 1e-3f, b = 1.0001f, c = 0.9999f;
    for (int i = 0; i < loops; ++i) {
        a = fmaf(a, b, c);
        b = fmaf(b, c, a * 1e-7f);
    }
    out[blockIdx.x * blockDim.x + threadIdx.x] = a + b;
}

// ---------------------------------------------------------------- context
struct Ctx {
    void* a[2] = {nullptr, nullptr};  // per-device source buffers
    void* b[2] = {nullptr, nullptr};  // per-device destination buffers
    void* host = nullptr;             // pinned staging buffer
    cudaStream_t s[2] = {nullptr, nullptr};
    cudaEvent_t e0[2] = {nullptr, nullptr}, e1[2] = {nullptr, nullptr};
    size_t bytes = 0;
};

std::vector<size_t> bw_sizes(size_t maxb) {
    std::vector<size_t> v;
    for (size_t s = size_t(64) << 10; s <= maxb; s <<= 2) v.push_back(s);
    if (v.empty() || v.back() != maxb) v.push_back(maxb);
    return v;
}

int bw_iters(size_t bytes) {
    int cap = g_opt.iters;
    size_t budget = g_opt.quick ? (size_t(1) << 30) : (size_t(4) << 30);
    long long it = (long long)(budget / bytes);
    return int(std::max<long long>(3, std::min<long long>(cap, it)));
}

const char* dir_name(int src) { return src == 0 ? "0->1" : "1->0"; }

// Issue one copy of `bytes` from device src to the other device on stream of src.
bool issue_copy(Ctx& c, int src, size_t bytes, const char* mode, cudaStream_t s) {
    int dst = 1 - src;
    if (!strcmp(mode, "staged_host")) {
        if (!CK(cudaMemcpyAsync(c.host, c.a[src], bytes, cudaMemcpyDeviceToHost, s))) return false;
        return CK(cudaMemcpyAsync(c.b[dst], c.host, bytes, cudaMemcpyHostToDevice, s));
    }
    return CK(cudaMemcpyPeerAsync(c.b[dst], dst, c.a[src], src, bytes, s));
}

// Unidirectional bandwidth: events on the source device's stream bracket each copy;
// the host wall time per iteration (issue -> completion observed) is also reported.
void bw_one(Ctx& c, int src, size_t bytes, const char* mode, int iters) {
    if (!CK(cudaSetDevice(src))) return;
    cudaStream_t s = c.s[src];
    if (!issue_copy(c, src, bytes, mode, s)) return;  // warmup
    wait_stream(s, "bw warmup");
    std::vector<double> ev_us, wall_us;
    for (int i = 0; i < iters; ++i) {
        double t0 = now_s();
        if (!CK(cudaEventRecord(c.e0[src], s))) return;
        if (!issue_copy(c, src, bytes, mode, s)) return;
        if (!CK(cudaEventRecord(c.e1[src], s))) return;
        wait_stream(s, "bw copy");
        double t1 = now_s();
        float ms = 0;
        if (!CK(cudaEventElapsedTime(&ms, c.e0[src], c.e1[src]))) return;
        ev_us.push_back(ms * 1e3);
        wall_us.push_back((t1 - t0) * 1e6);
    }
    Stats se = stats(ev_us), sw = stats(wall_us);
    std::ostringstream o;
    o << "{\"direction\":" << jstr(dir_name(src)) << ",\"mode\":" << jstr(mode) << ",\"bytes\":" << bytes
      << ",\"iters\":" << iters << ",\"median_us\":" << jnum(se.median) << ",\"p95_us\":" << jnum(se.p95)
      << ",\"min_us\":" << jnum(se.min) << ",\"gbps\":" << jnum(bytes / (se.median * 1e3))
      << ",\"wall_median_us\":" << jnum(sw.median) << ",\"wall_gbps\":" << jnum(bytes / (sw.median * 1e3))
      << ",\"timer\":\"cuda_event\"}";
    g_results.push_back(o.str());
    fprintf(stderr, "peer_bench: bw %s %-11s %11zu B  %8.3f GB/s\n", dir_name(src), mode, bytes,
            bytes / (se.median * 1e3));
}

// Bidirectional: 0->1 on dev0's stream and 1->0 on dev1's stream concurrently.
// Aggregate bandwidth = 2*bytes / host wall time until both complete.
void bw_bidir(Ctx& c, size_t bytes, const char* mode, int iters) {
    if (!strcmp(mode, "staged_host")) return;  // single staging buffer; not meaningful
    for (int d = 0; d < 2; ++d) {
        if (!CK(cudaSetDevice(d))) return;
        if (!issue_copy(c, d, bytes, mode, c.s[d])) return;
    }
    wait_stream(c.s[0], "bidir warmup");
    wait_stream(c.s[1], "bidir warmup");
    std::vector<double> wall_us, ev_us[2];
    for (int i = 0; i < iters; ++i) {
        double t0 = now_s();
        for (int d = 0; d < 2; ++d) {
            if (!CK(cudaSetDevice(d))) return;
            if (!CK(cudaEventRecord(c.e0[d], c.s[d]))) return;
            if (!issue_copy(c, d, bytes, mode, c.s[d])) return;
            if (!CK(cudaEventRecord(c.e1[d], c.s[d]))) return;
        }
        wait_stream(c.s[0], "bidir copy");
        wait_stream(c.s[1], "bidir copy");
        wall_us.push_back((now_s() - t0) * 1e6);
        for (int d = 0; d < 2; ++d) {
            float ms = 0;
            if (!CK(cudaEventElapsedTime(&ms, c.e0[d], c.e1[d]))) return;
            ev_us[d].push_back(ms * 1e3);
        }
    }
    Stats sw = stats(wall_us), s0 = stats(ev_us[0]), s1 = stats(ev_us[1]);
    std::ostringstream o;
    o << "{\"direction\":\"bidir\",\"mode\":" << jstr(mode) << ",\"bytes\":" << bytes << ",\"iters\":" << iters
      << ",\"median_us\":" << jnum(sw.median) << ",\"p95_us\":" << jnum(sw.p95)
      << ",\"gbps\":" << jnum(2.0 * bytes / (sw.median * 1e3))
      << ",\"per_direction\":{\"0->1\":{\"median_us\":" << jnum(s0.median)
      << ",\"gbps\":" << jnum(bytes / (s0.median * 1e3)) << "},\"1->0\":{\"median_us\":" << jnum(s1.median)
      << ",\"gbps\":" << jnum(bytes / (s1.median * 1e3)) << "}},\"timer\":\"host_wall_aggregate\"}";
    g_results.push_back(o.str());
    fprintf(stderr, "peer_bench: bw bidir %-11s %11zu B  %8.3f GB/s aggregate\n", mode, bytes,
            2.0 * bytes / (sw.median * 1e3));
}

// Small-message latency: per-iteration event time and host wall time
// (issue -> completion observed by spin poll).
void latency(Ctx& c, int src, size_t bytes, const char* mode, int iters) {
    if (!CK(cudaSetDevice(src))) return;
    cudaStream_t s = c.s[src];
    for (int w = 0; w < 10; ++w)
        if (!issue_copy(c, src, bytes, mode, s)) return;
    wait_stream(s, "latency warmup");
    std::vector<double> ev_us, wall_us;
    for (int i = 0; i < iters; ++i) {
        double t0 = now_s();
        if (!CK(cudaEventRecord(c.e0[src], s))) return;
        if (!issue_copy(c, src, bytes, mode, s)) return;
        if (!CK(cudaEventRecord(c.e1[src], s))) return;
        wait_stream(s, "latency copy");
        wall_us.push_back((now_s() - t0) * 1e6);
        float ms = 0;
        if (!CK(cudaEventElapsedTime(&ms, c.e0[src], c.e1[src]))) return;
        ev_us.push_back(ms * 1e3);
    }
    Stats se = stats(ev_us), sw = stats(wall_us);
    std::ostringstream o;
    o << "{\"direction\":" << jstr(dir_name(src)) << ",\"mode\":" << jstr(mode) << ",\"bytes\":" << bytes
      << ",\"iters\":" << iters << ",\"median_us\":" << jnum(se.median) << ",\"p95_us\":" << jnum(se.p95)
      << ",\"min_us\":" << jnum(se.min) << ",\"wall_median_us\":" << jnum(sw.median)
      << ",\"wall_p95_us\":" << jnum(sw.p95) << ",\"wall_min_us\":" << jnum(sw.min) << "}";
    g_latency.push_back(o.str());
}

// Bounded wait for all prior legacy-stream work on both devices. cudaMemcpyPeer
// may return to the host before a device-to-device copy completes.
void wait_legacy_both(Ctx& c, const char* what) {
    for (int d = 0; d < 2; ++d) {
        if (!CK(cudaSetDevice(d)) || !CK(cudaEventRecord(c.e1[d], 0))) abort_run(std::string("sync setup ") + what);
        double deadline = now_s() + g_opt.wait_timeout_s;
        for (;;) {
            cudaError_t e = cudaEventQuery(c.e1[d]);
            if (e == cudaSuccess) break;
            if (e != cudaErrorNotReady) {
                ck(e, what);
                abort_run(std::string("event error during ") + what);
            }
            if (now_s() > deadline) abort_run(std::string("timeout waiting for ") + what);
        }
    }
}

// Synchronous cudaMemcpyPeer (the API without a stream) used for the
// "peer disabled" measurement, timed by host wall clock until both devices'
// legacy streams have drained.
void bw_sync_peer(Ctx& c, int src, size_t bytes, const char* mode, int iters) {
    int dst = 1 - src;
    if (!CK(cudaSetDevice(src))) return;
    if (!CK(cudaMemcpyPeer(c.b[dst], dst, c.a[src], src, bytes))) return;  // warmup
    wait_legacy_both(c, "sync peer warmup");
    std::vector<double> wall_us;
    for (int i = 0; i < iters; ++i) {
        if (!CK(cudaSetDevice(src))) return;
        double t0 = now_s();
        if (!CK(cudaMemcpyPeer(c.b[dst], dst, c.a[src], src, bytes))) return;
        wait_legacy_both(c, "sync peer copy");
        wall_us.push_back((now_s() - t0) * 1e6);
    }
    Stats sw = stats(wall_us);
    std::ostringstream o;
    o << "{\"direction\":" << jstr(dir_name(src)) << ",\"mode\":" << jstr(mode) << ",\"bytes\":" << bytes
      << ",\"iters\":" << iters << ",\"median_us\":" << jnum(sw.median) << ",\"p95_us\":" << jnum(sw.p95)
      << ",\"gbps\":" << jnum(bytes / (sw.median * 1e3)) << ",\"timer\":\"host_wall_sync\"}";
    g_results.push_back(o.str());
    fprintf(stderr, "peer_bench: bw %s %-13s %11zu B  %8.3f GB/s\n", dir_name(src), mode, bytes,
            bytes / (sw.median * 1e3));
}

// Copy a known pattern src -> dst and count mismatches on dst.
void verify_copy(Ctx& c, int src, size_t bytes, const char* mode) {
    int dst = 1 - src;
    size_t n = bytes / 4;
    uint32_t seed = 0x5eed0000u + src;
    unsigned long long* bad = nullptr;
    unsigned long long h_bad = ~0ull;
    bool ok = false;
    if (!CK(cudaSetDevice(src))) return;
    fill_pattern<<<1024, 256, 0, c.s[src]>>>((uint32_t*)c.a[src], n, seed);
    if (!CK(cudaGetLastError())) return;
    if (!CK(cudaSetDevice(dst))) return;
    if (!CK(cudaMemsetAsync(c.b[dst], 0, bytes, c.s[dst]))) return;
    wait_stream(c.s[dst], "verify memset");
    if (!CK(cudaSetDevice(src))) return;
    if (!strcmp(mode, "peer_disabled")) {
        wait_stream(c.s[src], "verify fill");
        if (!CK(cudaMemcpyPeer(c.b[dst], dst, c.a[src], src, bytes))) return;
        wait_legacy_both(c, "verify sync peer");
    } else {
        if (!issue_copy(c, src, bytes, mode, c.s[src])) return;
        wait_stream(c.s[src], "verify copy");
    }
    if (!CK(cudaSetDevice(dst))) return;
    if (CK(cudaMalloc(&bad, sizeof *bad))) {
        if (CK(cudaMemsetAsync(bad, 0, sizeof *bad, c.s[dst]))) {
            check_pattern<<<1024, 256, 0, c.s[dst]>>>((const uint32_t*)c.b[dst], n, seed, bad);
            if (CK(cudaGetLastError()) &&
                CK(cudaMemcpyAsync(&h_bad, bad, sizeof h_bad, cudaMemcpyDeviceToHost, c.s[dst]))) {
                wait_stream(c.s[dst], "verify check");
                ok = h_bad == 0;
            }
        }
        CK(cudaFree(bad));
    }
    std::ostringstream o;
    o << "{\"direction\":" << jstr(dir_name(src)) << ",\"mode\":" << jstr(mode) << ",\"bytes\":" << bytes
      << ",\"mismatched_words\":" << (h_bad == ~0ull ? std::string("null") : std::to_string(h_bad))
      << ",\"ok\":" << jbool(ok) << "}";
    g_verify.push_back(o.str());
    if (!ok) g_errors.push_back(std::string("data verification failed: ") + dir_name(src) + " " + mode);
}

// Busy kernel on dev0 alone, a stream of 0->1 peer copies alone, then both at once.
void concurrent_compute(Ctx& c, const char* mode) {
    const int blocks = 80 * 8, threads = 256;  // TU102: 72 SMs; oversubscribe
    float* out = nullptr;
    cudaStream_t ks = nullptr;
    cudaEvent_t k0 = nullptr, k1 = nullptr;
    size_t bytes = std::min<size_t>(c.bytes, size_t(256) << 20);
    if (!CK(cudaSetDevice(0))) return;
    if (!CK(cudaMalloc(&out, sizeof(float) * blocks * threads))) return;
    if (!CK(cudaStreamCreateWithFlags(&ks, cudaStreamNonBlocking)) || !CK(cudaEventCreate(&k0)) ||
        !CK(cudaEventCreate(&k1))) {
        CK(cudaFree(out));
        return;
    }
    auto run_kernel = [&](int loops) -> double {  // returns event ms, launches on ks
        CK(cudaEventRecord(k0, ks));
        busy_kernel<<<blocks, threads, 0, ks>>>(out, loops);
        CK(cudaGetLastError());
        CK(cudaEventRecord(k1, ks));
        wait_stream(ks, "busy kernel");
        float ms = 0;
        CK(cudaEventElapsedTime(&ms, k0, k1));
        return ms;
    };
    // Calibrate the kernel to ~target duration.
    double target_ms = g_opt.quick ? 100.0 : 300.0;
    int loops = 1 << 14;
    double ms = run_kernel(loops);
    for (int i = 0; i < 8 && ms < target_ms * 0.5; ++i) {
        loops = int(std::min<double>(1 << 30, loops * std::max(2.0, target_ms / std::max(ms, 0.01))));
        ms = run_kernel(loops);
    }
    int reps = g_opt.quick ? 3 : 5;
    std::vector<double> k_alone, copy_alone, k_conc, copy_conc;
    int copies_per_rep = 0;
    for (int r = 0; r < reps; ++r) k_alone.push_back(run_kernel(loops));
    // Copy throughput alone: number of copies that fit in the kernel's duration.
    {
        float cms = 0;
        CK(cudaEventRecord(c.e0[0], c.s[0]));
        issue_copy(c, 0, bytes, mode, c.s[0]);
        CK(cudaEventRecord(c.e1[0], c.s[0]));
        wait_stream(c.s[0], "copy calibrate");
        CK(cudaEventElapsedTime(&cms, c.e0[0], c.e1[0]));
        copies_per_rep = std::max(1, int(stats(k_alone).median / std::max<double>(cms, 1e-3)));
        copies_per_rep = std::min(copies_per_rep, 4096);
    }
    auto run_copies = [&]() {
        CK(cudaEventRecord(c.e0[0], c.s[0]));
        for (int i = 0; i < copies_per_rep; ++i) issue_copy(c, 0, bytes, mode, c.s[0]);
        CK(cudaEventRecord(c.e1[0], c.s[0]));
    };
    auto copy_ms = [&]() {
        float cms = 0;
        CK(cudaEventElapsedTime(&cms, c.e0[0], c.e1[0]));
        return double(cms);
    };
    for (int r = 0; r < reps; ++r) {
        run_copies();
        wait_stream(c.s[0], "copies alone");
        copy_alone.push_back(copy_ms());
    }
    for (int r = 0; r < reps; ++r) {
        CK(cudaEventRecord(k0, ks));
        busy_kernel<<<blocks, threads, 0, ks>>>(out, loops);
        CK(cudaGetLastError());
        CK(cudaEventRecord(k1, ks));
        run_copies();
        wait_stream(ks, "concurrent kernel");
        wait_stream(c.s[0], "concurrent copies");
        float kms = 0;
        CK(cudaEventElapsedTime(&kms, k0, k1));
        k_conc.push_back(kms);
        copy_conc.push_back(copy_ms());
    }
    Stats ka = stats(k_alone), kc = stats(k_conc), ca = stats(copy_alone), cc = stats(copy_conc);
    double moved = double(bytes) * copies_per_rep;
    std::ostringstream o;
    o << "{\"device\":0,\"mode\":" << jstr(mode) << ",\"direction\":\"0->1\",\"copy_bytes\":" << bytes
      << ",\"copies_per_rep\":" << copies_per_rep << ",\"reps\":" << reps << ",\"kernel_loops\":" << loops
      << ",\"kernel_grid\":[" << blocks << "," << threads << "]"
      << ",\"kernel_alone_ms\":" << jnum(ka.median) << ",\"kernel_concurrent_ms\":" << jnum(kc.median)
      << ",\"kernel_slowdown\":" << jnum(kc.median / ka.median) << ",\"copy_alone_ms\":" << jnum(ca.median)
      << ",\"copy_concurrent_ms\":" << jnum(cc.median) << ",\"copy_slowdown\":" << jnum(cc.median / ca.median)
      << ",\"copy_alone_gbps\":" << jnum(moved / (ca.median * 1e6))
      << ",\"copy_concurrent_gbps\":" << jnum(moved / (cc.median * 1e6)) << "}";
    g_concurrent = o.str();
    fprintf(stderr, "peer_bench: concurrent: kernel %.2f -> %.2f ms, copies %.2f -> %.2f ms\n", ka.median,
            kc.median, ca.median, cc.median);
    CK(cudaEventDestroy(k0));
    CK(cudaEventDestroy(k1));
    CK(cudaStreamDestroy(ks));
    CK(cudaFree(out));
}

std::vector<size_t> lat_sizes() {
    std::vector<size_t> v;
    for (size_t s = 4; s <= 65536; s <<= 2) v.push_back(s);
    return v;
}

}  // namespace

int main(int argc, char** argv) {
    Options& opt = g_opt;
    bool max_given = false;
    for (int i = 1; i < argc; ++i) {
        std::string a = argv[i];
        auto need = [&]() -> const char* {
            if (i + 1 >= argc) {
                usage();
                exit(2);
            }
            return argv[++i];
        };
        if (a == "--quick") opt.quick = true;
        else if (a == "--max-bytes") {
            if (!parse_size(need(), &opt.max_bytes) || opt.max_bytes < 4096) {
                usage();
                return 2;
            }
            max_given = true;
        } else if (a == "--iters") opt.iters = atoi(need());
        else if (a == "--lat-iters") opt.lat_iters = atoi(need());
        else if (a == "--wait-timeout") opt.wait_timeout_s = atof(need());
        else if (a == "--expect-bus") opt.expect_bus = need();
        else if (a == "-h" || a == "--help") {
            usage();
            return 0;
        } else {
            usage();
            return 2;
        }
    }
    if (!max_given && opt.quick) opt.max_bytes = size_t(64) << 20;
    if (opt.iters <= 0) opt.iters = opt.quick ? 5 : 20;
    if (opt.lat_iters <= 0) opt.lat_iters = opt.quick ? 100 : 1000;
    opt.max_bytes &= ~size_t(3);

    // ---- device discovery
    int n = 0;
    if (!CK(cudaGetDeviceCount(&n))) {
        emit(false, 2);
        return 2;
    }
    std::ostringstream dev;
    dev << "[";
    std::vector<std::string> bus(n);
    for (int d = 0; d < n; ++d) {
        cudaDeviceProp p{};
        char b[32] = {0};
        CK(cudaGetDeviceProperties(&p, d));
        CK(cudaDeviceGetPCIBusId(b, sizeof b, d));
        bus[d] = b;
        for (auto& ch : bus[d]) ch = (char)tolower(ch);
        dev << (d ? "," : "") << "{\"cuda_index\":" << d << ",\"name\":" << jstr(p.name)
            << ",\"pci_bus_id\":" << jstr(bus[d]) << ",\"cc\":\"" << p.major << "." << p.minor << "\""
            << ",\"total_mem\":" << p.totalGlobalMem << ",\"multiprocessors\":" << p.multiProcessorCount << "}";
        fprintf(stderr, "peer_bench: device %d: %s %s\n", d, p.name, bus[d].c_str());
    }
    dev << "]";
    g_devices = dev.str();
    if (n != 2) {
        g_errors.push_back("expected exactly 2 visible CUDA devices, found " + std::to_string(n));
        emit(false, 2);
        return 2;
    }
    if (!opt.expect_bus.empty()) {
        std::string want = opt.expect_bus;
        for (auto& ch : want) ch = (char)tolower(ch);
        if (want != bus[0] + "," + bus[1]) {
            g_errors.push_back("bus id mismatch: expected " + want + ", got " + bus[0] + "," + bus[1]);
            emit(false, 2);
            return 2;
        }
    }

    // ---- capabilities
    int can01 = 0, can10 = 0;
    CK(cudaDeviceCanAccessPeer(&can01, 0, 1));
    CK(cudaDeviceCanAccessPeer(&can10, 1, 0));
    g_can_access = "{\"0->1\":" + jbool(can01) + ",\"1->0\":" + jbool(can10) + "}";
    {
        struct A {
            const char* k;
            cudaDeviceP2PAttr a;
        } attrs[] = {{"performance_rank", cudaDevP2PAttrPerformanceRank},
                     {"access_supported", cudaDevP2PAttrAccessSupported},
                     {"native_atomic_supported", cudaDevP2PAttrNativeAtomicSupported},
                     {"cuda_array_access_supported", cudaDevP2PAttrCudaArrayAccessSupported},
                     {"only_partial_native_atomic_supported", cudaDevP2PAttrOnlyPartialNativeAtomicSupported}};
        std::ostringstream o;
        o << "{";
        for (int src = 0; src < 2; ++src) {
            o << (src ? "," : "") << jstr(dir_name(src)) << ":{";
            for (size_t i = 0; i < sizeof attrs / sizeof attrs[0]; ++i) {
                int v = 0;
                bool ok = ck(cudaDeviceGetP2PAttribute(&v, attrs[i].a, src, 1 - src), attrs[i].k);
                o << (i ? "," : "") << jstr(attrs[i].k) << ":" << (ok ? std::to_string(v) : std::string("null"));
            }
            o << "}";
        }
        o << "}";
        g_attrs = o.str();
    }

    // ---- resources
    Ctx c;
    c.bytes = opt.max_bytes;
    bool ready = true;
    for (int d = 0; d < 2 && ready; ++d) {
        ready = CK(cudaSetDevice(d)) && CK(cudaMalloc(&c.a[d], c.bytes)) && CK(cudaMalloc(&c.b[d], c.bytes)) &&
                CK(cudaStreamCreateWithFlags(&c.s[d], cudaStreamNonBlocking)) && CK(cudaEventCreate(&c.e0[d])) &&
                CK(cudaEventCreate(&c.e1[d])) && CK(cudaMemset(c.a[d], 0x11, c.bytes)) &&
                CK(cudaMemset(c.b[d], 0, c.bytes));
    }
    if (ready) ready = CK(cudaMallocHost(&c.host, c.bytes));
    if (ready) ready = CK(cudaSetDevice(0)) && CK(cudaDeviceSynchronize()) && CK(cudaSetDevice(1)) &&
                       CK(cudaDeviceSynchronize());

    std::vector<size_t> sizes = bw_sizes(c.bytes);
    if (ready) {
        // ---- peer access disabled: cudaMemcpyPeer stages through the host inside the runtime.
        verify_copy(c, 0, std::min<size_t>(c.bytes, size_t(16) << 20), "peer_disabled");
        for (size_t s : sizes)
            for (int src = 0; src < 2; ++src) bw_sync_peer(c, src, s, "peer_disabled", bw_iters(s));
        if (!(can01 && can10)) {
            for (size_t s : lat_sizes())
                for (int src = 0; src < 2; ++src) latency(c, src, s, "peer_disabled_async", opt.lat_iters);
        }

        // ---- staged through pinned host (explicit D2H then H2D on the source stream)
        verify_copy(c, 0, std::min<size_t>(c.bytes, size_t(16) << 20), "staged_host");
        for (size_t s : sizes)
            for (int src = 0; src < 2; ++src) bw_one(c, src, s, "staged_host", bw_iters(s));
        for (size_t s : lat_sizes()) latency(c, 0, s, "staged_host", std::min(opt.lat_iters, 200));

        // ---- peer enabled
        if (can01 && can10) {
            bool e0 = CK(cudaSetDevice(0)) && CK(cudaDeviceEnablePeerAccess(1, 0));
            bool e1 = CK(cudaSetDevice(1)) && CK(cudaDeviceEnablePeerAccess(0, 0));
            g_peer_enabled = e0 && e1;
            if (g_peer_enabled) {
                verify_copy(c, 0, c.bytes, "peer");
                verify_copy(c, 1, c.bytes, "peer");
                for (size_t s : sizes) {
                    for (int src = 0; src < 2; ++src) bw_one(c, src, s, "peer", bw_iters(s));
                    bw_bidir(c, s, "peer", bw_iters(s));
                }
                for (size_t s : lat_sizes())
                    for (int src = 0; src < 2; ++src) latency(c, src, s, "peer", opt.lat_iters);
                concurrent_compute(c, "peer");
            }
        } else {
            g_notes.push_back("cudaDeviceCanAccessPeer reports no peer access; peer mode skipped");
            // cudaMemcpyPeerAsync without peer access (runtime-staged), the path
            // frameworks such as llama.cpp take when peer access is unavailable.
            verify_copy(c, 1, std::min<size_t>(c.bytes, size_t(16) << 20), "peer_disabled_async");
            for (size_t s : sizes) {
                for (int src = 0; src < 2; ++src) bw_one(c, src, s, "peer_disabled_async", bw_iters(s));
                bw_bidir(c, s, "peer_disabled_async", bw_iters(s));
            }
            concurrent_compute(c, "peer_disabled_async");
        }
    }

    // ---- teardown
    if (g_peer_enabled) {
        CK(cudaSetDevice(0));
        CK(cudaDeviceDisablePeerAccess(1));
        CK(cudaSetDevice(1));
        CK(cudaDeviceDisablePeerAccess(0));
    }
    for (int d = 0; d < 2; ++d) {
        CK(cudaSetDevice(d));
        if (c.a[d]) CK(cudaFree(c.a[d]));
        if (c.b[d]) CK(cudaFree(c.b[d]));
        if (c.e0[d]) CK(cudaEventDestroy(c.e0[d]));
        if (c.e1[d]) CK(cudaEventDestroy(c.e1[d]));
        if (c.s[d]) CK(cudaStreamDestroy(c.s[d]));
    }
    if (c.host) CK(cudaFreeHost(c.host));
    int code = g_errors.empty() ? 0 : 1;
    emit(false, code);
    return code;
}
