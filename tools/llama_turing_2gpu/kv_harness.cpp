// llama_kv_harness: fixed-KV prefill/decode benchmark harness over libllama.
//
// Contract: see docs/LLAMA_TURING_2GPU_BENCH.md. Stdout carries JSON lines only
// (one object per line, each with an "event" key); llama.cpp logs go to stderr
// or --llama-log. Token hashes are SHA-256 over the decimal token ids, each
// followed by '\n' (byte-identical to the --tokens-out file).

#include "ggml-backend.h"
#include "llama.h"

#include <algorithm>
#include <chrono>
#include <cerrno>
#include <cinttypes>
#include <clocale>
#include <cmath>
#include <cstdarg>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <fstream>
#include <sstream>
#include <stdexcept>
#include <string>
#include <vector>

#ifndef LLAMA_CPP_COMMIT
#define LLAMA_CPP_COMMIT "unknown"
#endif
#ifndef LLAMA_CPP_BUILD
#define LLAMA_CPP_BUILD "unknown"
#endif

namespace {

// ---------------------------------------------------------------- errors

struct HarnessError : std::runtime_error {
    std::string stage;
    HarnessError(std::string s, const std::string & msg) : std::runtime_error(msg), stage(std::move(s)) {}
};

[[noreturn]] void fail(const std::string & stage, const std::string & msg) { throw HarnessError(stage, msg); }

std::string fmt(const char * f, ...) {
    va_list ap;
    va_start(ap, f);
    char buf[1024];
    vsnprintf(buf, sizeof(buf), f, ap);
    va_end(ap);
    return buf;
}

// ---------------------------------------------------------------- JSON

// Replaces invalid UTF-8 with U+FFFD so the output is always valid JSON text.
std::string sanitize_utf8(const std::string & s) {
    std::string out;
    out.reserve(s.size());
    size_t i = 0;
    while (i < s.size()) {
        const unsigned char c = s[i];
        size_t n = c < 0x80 ? 1 : (c >> 5) == 0x6 ? 2 : (c >> 4) == 0xE ? 3 : (c >> 3) == 0x1E ? 4 : 0;
        bool ok = n > 0 && i + n <= s.size();
        for (size_t k = 1; ok && k < n; ++k) {
            ok = (static_cast<unsigned char>(s[i + k]) & 0xC0) == 0x80;
        }
        if (ok) {
            out.append(s, i, n);
            i += n;
        } else {
            out += "\xEF\xBF\xBD";
            i += 1;
        }
    }
    return out;
}

std::string json_str(const std::string & raw) {
    const std::string s = sanitize_utf8(raw);
    std::string o = "\"";
    for (const unsigned char c : s) {
        switch (c) {
            case '"': o += "\\\""; break;
            case '\\': o += "\\\\"; break;
            case '\n': o += "\\n"; break;
            case '\r': o += "\\r"; break;
            case '\t': o += "\\t"; break;
            default:
                if (c < 0x20) {
                    o += fmt("\\u%04x", c);
                } else {
                    o += static_cast<char>(c);
                }
        }
    }
    return o + "\"";
}

std::string json_num(double v, const char * f = "%.9g") {
    return std::isfinite(v) ? fmt(f, v) : std::string("null");
}

// Minimal ordered JSON object builder; values are pre-encoded JSON fragments.
struct Obj {
    std::string body;
    Obj & raw(const char * k, const std::string & v) {
        body += body.empty() ? "" : ",";
        body += json_str(k) + ":" + v;
        return *this;
    }
    Obj & str(const char * k, const std::string & v) { return raw(k, json_str(v)); }
    Obj & num(const char * k, double v) { return raw(k, json_num(v)); }
    Obj & unix_ts(const char * k, double v) { return raw(k, json_num(v, "%.6f")); }
    Obj & i64(const char * k, long long v) { return raw(k, fmt("%lld", v)); }
    Obj & u64(const char * k, unsigned long long v) { return raw(k, fmt("%llu", v)); }
    Obj & boolean(const char * k, bool v) { return raw(k, v ? "true" : "false"); }
    Obj & null(const char * k) { return raw(k, "null"); }
    std::string done() const { return "{" + body + "}"; }
};

void emit(const Obj & o) {
    const std::string line = o.done();
    fwrite(line.data(), 1, line.size(), stdout);
    fputc('\n', stdout);
    fflush(stdout);
}

// ---------------------------------------------------------------- SHA-256

class Sha256 {
  public:
    Sha256() { reset(); }
    void update(const void * data, size_t len) {
        const auto * p = static_cast<const uint8_t *>(data);
        total_ += len;
        while (len > 0) {
            const size_t take = std::min(len, sizeof(buf_) - used_);
            memcpy(buf_ + used_, p, take);
            used_ += take;
            p += take;
            len -= take;
            if (used_ == sizeof(buf_)) {
                block(buf_);
                used_ = 0;
            }
        }
    }
    std::string hex() {
        const uint64_t bits = total_ * 8;
        const uint8_t pad = 0x80;
        update(&pad, 1);
        const uint8_t zero = 0;
        while (used_ != 56) {
            update(&zero, 1);
        }
        uint8_t len[8];
        for (int i = 0; i < 8; ++i) {
            len[i] = static_cast<uint8_t>(bits >> (56 - 8 * i));
        }
        update(len, 8);
        std::string out;
        for (const uint32_t w : h_) {
            out += fmt("%08x", w);
        }
        reset();
        return out;
    }

  private:
    uint32_t h_[8];
    uint8_t buf_[64];
    size_t used_;
    uint64_t total_;

    void reset() {
        static const uint32_t init[8] = {0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a,
                                         0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19};
        memcpy(h_, init, sizeof(h_));
        used_ = 0;
        total_ = 0;
    }
    static uint32_t rotr(uint32_t x, int n) { return (x >> n) | (x << (32 - n)); }
    void block(const uint8_t * p) {
        static const uint32_t k[64] = {
            0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
            0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
            0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
            0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
            0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
            0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
            0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
            0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2};
        uint32_t w[64];
        for (int i = 0; i < 16; ++i) {
            w[i] = (uint32_t(p[4 * i]) << 24) | (uint32_t(p[4 * i + 1]) << 16) | (uint32_t(p[4 * i + 2]) << 8) | p[4 * i + 3];
        }
        for (int i = 16; i < 64; ++i) {
            const uint32_t s0 = rotr(w[i - 15], 7) ^ rotr(w[i - 15], 18) ^ (w[i - 15] >> 3);
            const uint32_t s1 = rotr(w[i - 2], 17) ^ rotr(w[i - 2], 19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16] + s0 + w[i - 7] + s1;
        }
        uint32_t a = h_[0], b = h_[1], c = h_[2], d = h_[3], e = h_[4], f = h_[5], g = h_[6], h = h_[7];
        for (int i = 0; i < 64; ++i) {
            const uint32_t t1 = h + (rotr(e, 6) ^ rotr(e, 11) ^ rotr(e, 25)) + ((e & f) ^ (~e & g)) + k[i] + w[i];
            const uint32_t t2 = (rotr(a, 2) ^ rotr(a, 13) ^ rotr(a, 22)) + ((a & b) ^ (a & c) ^ (b & c));
            h = g;
            g = f;
            f = e;
            e = d + t1;
            d = c;
            c = b;
            b = a;
            a = t1 + t2;
        }
        h_[0] += a; h_[1] += b; h_[2] += c; h_[3] += d;
        h_[4] += e; h_[5] += f; h_[6] += g; h_[7] += h;
    }
};

std::string tokens_text(const std::vector<llama_token> & toks) {
    std::string s;
    for (const llama_token t : toks) {
        s += std::to_string(t);
        s += '\n';
    }
    return s;
}

std::string tokens_sha256(const std::vector<llama_token> & toks) {
    const std::string s = tokens_text(toks);
    Sha256 h;
    h.update(s.data(), s.size());
    return h.hex();
}

// ---------------------------------------------------------------- clocks

using Steady = std::chrono::steady_clock;

double unix_now() {
    return std::chrono::duration<double>(std::chrono::system_clock::now().time_since_epoch()).count();
}

double secs(Steady::time_point a, Steady::time_point b) { return std::chrono::duration<double>(b - a).count(); }

// ---------------------------------------------------------------- options

struct Options {
    std::string model;
    std::string mode;
    std::string prompt_file;
    int prompt_tokens = 32768;
    int gen_tokens = 512;
    int ctx_size = 0; // 0 = prompt + gen
    int batch_size = 2048;
    int ubatch_size = 512;
    std::string split_mode = "layer";
    std::vector<float> tensor_split;
    int main_gpu = 0;
    int n_gpu_layers = 999;
    std::string flash_attn = "on";
    int threads = 0; // 0 = llama.cpp default
    uint32_t seed = 42;
    int warmup = 1;
    int reps = 1;
    int expect_devices = 2;
    std::string tokens_out;
    std::string llama_log;
};

const char * kUsage =
    "usage: llama_kv_harness --mode {list-devices,prefill,decode,e2e} [--model PATH] [--prompt-file PATH]\n"
    "  [--prompt-tokens N=32768] [--gen-tokens N=512] [--ctx-size N=prompt+gen] [--batch-size N=2048]\n"
    "  [--ubatch-size N=512] [--split-mode {none,layer,row,tensor}] [--tensor-split a,b] [--main-gpu N=0]\n"
    "  [--n-gpu-layers N=999] [--flash-attn {on,off,auto}] [--threads N] [--seed N=42] [--warmup N=1]\n"
    "  [--reps N=1] [--expect-devices N=2] [--tokens-out PATH] [--llama-log PATH]\n";

int parse_int(const std::string & flag, const std::string & v, int lo) {
    char * end = nullptr;
    errno = 0;
    const long x = strtol(v.c_str(), &end, 10);
    if (errno != 0 || end == v.c_str() || *end != '\0' || x < lo || x > INT32_MAX) {
        fail("args", fmt("invalid value for %s: '%s' (integer >= %d expected)", flag.c_str(), v.c_str(), lo));
    }
    return static_cast<int>(x);
}

Options parse_args(int argc, char ** argv) {
    Options o;
    for (int i = 1; i < argc; ++i) {
        const std::string a = argv[i];
        if (a == "-h" || a == "--help") {
            fputs(kUsage, stderr);
            exit(0);
        }
        if (i + 1 >= argc) {
            fail("args", "missing value for " + a);
        }
        const std::string v = argv[++i];
        if (a == "--model") o.model = v;
        else if (a == "--mode") o.mode = v;
        else if (a == "--prompt-file") o.prompt_file = v;
        else if (a == "--prompt-tokens") o.prompt_tokens = parse_int(a, v, 1);
        else if (a == "--gen-tokens") o.gen_tokens = parse_int(a, v, 0);
        else if (a == "--ctx-size") o.ctx_size = parse_int(a, v, 0);
        else if (a == "--batch-size") o.batch_size = parse_int(a, v, 1);
        else if (a == "--ubatch-size") o.ubatch_size = parse_int(a, v, 1);
        else if (a == "--split-mode") o.split_mode = v;
        else if (a == "--tensor-split") {
            std::stringstream ss(v);
            std::string part;
            while (std::getline(ss, part, ',')) {
                char * end = nullptr;
                const float f = strtof(part.c_str(), &end);
                if (part.empty() || *end != '\0' || !(f >= 0.0f)) {
                    fail("args", "invalid --tensor-split: " + v);
                }
                o.tensor_split.push_back(f);
            }
        }
        else if (a == "--main-gpu") o.main_gpu = parse_int(a, v, 0);
        else if (a == "--n-gpu-layers") o.n_gpu_layers = parse_int(a, v, -1);
        else if (a == "--flash-attn") o.flash_attn = v;
        else if (a == "--threads") o.threads = parse_int(a, v, 1);
        else if (a == "--seed") o.seed = static_cast<uint32_t>(parse_int(a, v, 0));
        else if (a == "--warmup") o.warmup = parse_int(a, v, 0);
        else if (a == "--reps") o.reps = parse_int(a, v, 0);
        else if (a == "--expect-devices") o.expect_devices = parse_int(a, v, 0);
        else if (a == "--tokens-out") o.tokens_out = v;
        else if (a == "--llama-log") o.llama_log = v;
        else fail("args", "unknown argument: " + a);
    }
    if (o.mode != "list-devices" && o.mode != "prefill" && o.mode != "decode" && o.mode != "e2e") {
        fail("args", "--mode must be one of list-devices, prefill, decode, e2e");
    }
    if (o.mode != "list-devices") {
        if (o.model.empty()) fail("args", "--model is required");
        if (o.prompt_file.empty()) fail("args", "--prompt-file is required");
        if (o.mode != "prefill" && o.gen_tokens < 1) fail("args", "--gen-tokens must be >= 1 for decode/e2e");
    }
    if (o.split_mode != "none" && o.split_mode != "layer" && o.split_mode != "row" && o.split_mode != "tensor") {
        fail("args", "--split-mode must be one of none, layer, row, tensor");
    }
    if (o.flash_attn != "on" && o.flash_attn != "off" && o.flash_attn != "auto") {
        fail("args", "--flash-attn must be one of on, off, auto");
    }
    if (o.ctx_size == 0) {
        o.ctx_size = o.prompt_tokens + o.gen_tokens;
    }
    return o;
}

// ---------------------------------------------------------------- logging

FILE * g_log = nullptr;

void log_cb(enum ggml_log_level, const char * text, void *) {
    FILE * f = g_log ? g_log : stderr;
    fputs(text, f);
    fflush(f);
}

// ---------------------------------------------------------------- devices

struct DeviceMem {
    size_t free = 0;
    size_t total = 0;
};

std::vector<ggml_backend_dev_t> gpu_devices() {
    std::vector<ggml_backend_dev_t> out;
    for (size_t i = 0; i < ggml_backend_dev_count(); ++i) {
        ggml_backend_dev_t d = ggml_backend_dev_get(i);
        if (ggml_backend_dev_type(d) == GGML_BACKEND_DEVICE_TYPE_GPU) {
            out.push_back(d);
        }
    }
    return out;
}

std::vector<DeviceMem> device_memory(const std::vector<ggml_backend_dev_t> & devs) {
    std::vector<DeviceMem> out(devs.size());
    for (size_t i = 0; i < devs.size(); ++i) {
        ggml_backend_dev_memory(devs[i], &out[i].free, &out[i].total);
    }
    return out;
}

void emit_devices(const std::vector<ggml_backend_dev_t> & devs) {
    std::string arr = "[";
    for (size_t i = 0; i < devs.size(); ++i) {
        ggml_backend_dev_props p{};
        ggml_backend_dev_get_props(devs[i], &p);
        Obj d;
        d.i64("index", static_cast<long long>(i))
            .str("name", p.name ? p.name : "")
            .str("description", p.description ? p.description : "");
        if (p.device_id) d.str("pci_bus_id", p.device_id); else d.null("pci_bus_id");
        d.u64("memory_total", p.memory_total).u64("memory_free", p.memory_free);
        arr += (i ? "," : "") + d.done();
    }
    emit(Obj().str("event", "devices").raw("devices", arr + "]"));
}

std::string memory_delta_json(const std::vector<DeviceMem> & before, const std::vector<DeviceMem> & after) {
    std::string arr = "[";
    for (size_t i = 0; i < after.size(); ++i) {
        const long long delta = static_cast<long long>(before[i].free) - static_cast<long long>(after[i].free);
        arr += (i ? "," : "") + Obj()
                                    .i64("index", static_cast<long long>(i))
                                    .u64("memory_free", after[i].free)
                                    .u64("memory_total", after[i].total)
                                    .i64("used_delta_bytes", delta)
                                    .done();
    }
    return arr + "]";
}

// ---------------------------------------------------------------- prompt

struct Prompt {
    std::vector<llama_token> tokens;
    int source_text_tokens = 0;
    int source_repeats = 0;
    bool bos_added = false;
};

Prompt build_prompt(const llama_vocab * vocab, const Options & o) {
    std::ifstream f(o.prompt_file, std::ios::binary);
    if (!f) fail("prompt", "cannot read prompt file: " + o.prompt_file);
    std::stringstream ss;
    ss << f.rdbuf();
    const std::string text = ss.str();
    if (text.size() > static_cast<size_t>(INT32_MAX)) fail("prompt", "prompt file too large");

    const int32_t len = static_cast<int32_t>(text.size());
    int32_t n = -llama_tokenize(vocab, text.data(), len, nullptr, 0, true, false);
    if (n <= 0) fail("prompt", fmt("tokenization size query failed (%d)", n));
    std::vector<llama_token> src(n);
    const int32_t got = llama_tokenize(vocab, text.data(), len, src.data(), n, true, false);
    if (got != n) fail("prompt", fmt("tokenization returned %d, expected %d", got, n));

    Prompt p;
    p.source_text_tokens = n;
    const llama_token bos = llama_vocab_bos(vocab);
    const llama_token eos = llama_vocab_eos(vocab);
    p.bos_added = llama_vocab_get_add_bos(vocab) && bos != LLAMA_TOKEN_NULL && !src.empty() && src.front() == bos;

    // The body excludes the special prefix/suffix so cycling never repeats BOS/EOS.
    size_t b = p.bos_added ? 1 : 0;
    size_t e = src.size();
    if (llama_vocab_get_add_eos(vocab) && eos != LLAMA_TOKEN_NULL && e > b && src[e - 1] == eos) {
        --e;
    }
    if (e <= b) fail("prompt", "prompt file has no body tokens");
    const size_t body_len = e - b;
    const size_t need = static_cast<size_t>(o.prompt_tokens);
    if (p.bos_added && need < 2) fail("prompt", "--prompt-tokens must be >= 2 when BOS is added");

    p.tokens.reserve(need);
    if (p.bos_added) p.tokens.push_back(bos);
    const size_t body_need = need - p.tokens.size();
    for (size_t i = 0; i < body_need; ++i) {
        p.tokens.push_back(src[b + (i % body_len)]);
    }
    p.source_repeats = static_cast<int>((body_need + body_len - 1) / body_len);
    if (p.tokens.size() != need) {
        fail("prompt", fmt("built %zu prompt tokens, expected exactly %zu", p.tokens.size(), need));
    }
    return p;
}

std::string detok_head(const llama_vocab * vocab, const std::vector<llama_token> & toks, size_t max_chars) {
    std::string s;
    char buf[256];
    for (const llama_token t : toks) {
        const int n = llama_token_to_piece(vocab, t, buf, sizeof(buf), 0, true);
        if (n > 0) s.append(buf, n);
        if (s.size() >= max_chars * 4) break;
    }
    // Truncate to max_chars code points (UTF-8 lead bytes), after sanitizing.
    s = sanitize_utf8(s);
    size_t cps = 0, i = 0;
    for (; i < s.size(); ++i) {
        if ((static_cast<unsigned char>(s[i]) & 0xC0) != 0x80) {
            if (cps == max_chars) break;
            ++cps;
        }
    }
    return s.substr(0, i);
}

// ---------------------------------------------------------------- runner

struct Runner {
    llama_context * ctx;
    const llama_vocab * vocab;
    llama_memory_t mem;
    llama_batch_ext * batch;
    int n_batch;
    int n_vocab;
    std::vector<uint8_t> is_eog; // precomputed EOG mask over the whole vocab

    // Reused across reps so the decode loop does not grow heap state per step.
    std::vector<double> step_s;
    std::vector<llama_token> out_ids;

    void process(const char * stage) {
        const int32_t rc = llama_process(ctx, LLAMA_PROCESS_TYPE_DECODE, batch);
        if (rc != 0) fail(stage, fmt("llama_process(DECODE) returned %d", rc));
    }

    void add(llama_token tok, llama_pos pos, bool output, const char * stage) {
        const int32_t idx = llama_batch_ext_add_token(batch, 0, tok);
        if (idx < 0) fail(stage, fmt("llama_batch_ext_add_token failed (%d)", idx));
        if (!llama_batch_ext_set_pos(batch, idx, &pos)) fail(stage, "llama_batch_ext_set_pos failed");
        if (output && !llama_batch_ext_set_output_logits(batch, idx, true)) {
            fail(stage, "llama_batch_ext_set_output_logits failed");
        }
    }

    // Greedy argmax with EOG masked; counts a suppression when the raw argmax was EOG.
    llama_token sample(int & eog_suppressed) {
        const float * logits = llama_get_logits_ith(ctx, -1);
        if (!logits) fail("sample", "llama_get_logits_ith(-1) returned NULL");
        int best = -1, best_raw = 0;
        float bv = -INFINITY, bv_raw = -INFINITY;
        for (int t = 0; t < n_vocab; ++t) {
            const float v = logits[t];
            if (v > bv_raw) { bv_raw = v; best_raw = t; }
            if (!is_eog[t] && v > bv) { bv = v; best = t; }
        }
        if (best < 0) fail("sample", "no non-EOG token with finite logit");
        if (is_eog[best_raw]) ++eog_suppressed;
        return best;
    }

    void run(const std::vector<llama_token> & prompt, int gen, const std::string & mode, int rep, bool warmup) {
        const bool do_decode = mode != "prefill";
        const int n_prompt = static_cast<int>(prompt.size());
        llama_memory_clear(mem, true);
        step_s.clear();
        out_ids.clear();
        int eog_suppressed = 0;

        const double t_start_unix = unix_now();
        const auto t0 = Steady::now();

        // Prefill: n_batch-sized chunks, logits only for the very last prompt token.
        const double prefill_start_unix = unix_now();
        const auto tp0 = Steady::now();
        for (int off = 0; off < n_prompt; off += n_batch) {
            const int end = std::min(n_prompt, off + n_batch);
            llama_batch_ext_clear(batch);
            for (int i = off; i < end; ++i) {
                add(prompt[i], i, i == n_prompt - 1, "prefill");
            }
            process("prefill");
        }
        llama_synchronize(ctx);
        const auto tp1 = Steady::now();
        const double prefill_end_unix = unix_now();

        double decode_start_unix = NAN, decode_end_unix = NAN, decode_elapsed = 0.0;
        if (do_decode) {
            // Step i: sample g_i from the current logits, run [g_i] at pos n_prompt+i-1, sync.
            // Step 1 starts at prefill end and the last step ends at the end of the last pass,
            // so sum(decode_step_s) == decode_elapsed_s.
            decode_start_unix = prefill_end_unix;
            auto ts = tp1;
            for (int i = 0; i < gen; ++i) {
                const llama_token g = sample(eog_suppressed);
                out_ids.push_back(g);
                llama_batch_ext_clear(batch);
                add(g, n_prompt + i, true, "decode");
                process("decode");
                llama_synchronize(ctx);
                const auto te = Steady::now();
                step_s.push_back(secs(ts, te));
                ts = te;
            }
            decode_end_unix = unix_now();
            decode_elapsed = secs(tp1, ts);
        }
        const auto t1 = Steady::now();
        const double t_end_unix = unix_now();

        const llama_pos pos_max = llama_memory_seq_pos_max(mem, 0);
        const long long kv_after = pos_max < 0 ? 0 : static_cast<long long>(pos_max) + 1;
        const int n_out = static_cast<int>(out_ids.size());

        std::string steps = "[";
        for (size_t i = 0; i < step_s.size(); ++i) {
            steps += (i ? "," : "") + json_num(step_s[i]);
        }
        steps += "]";
        std::string ids = "[";
        for (size_t i = 0; i < out_ids.size(); ++i) {
            ids += (i ? "," : "") + std::to_string(out_ids[i]);
        }
        ids += "]";

        Obj r;
        r.str("event", "run").str("mode", mode).i64("rep", rep).boolean("warmup", warmup)
            .unix_ts("t_start_unix", t_start_unix)
            .unix_ts("prefill_start_unix", prefill_start_unix)
            .unix_ts("prefill_end_unix", prefill_end_unix);
        if (do_decode) {
            r.unix_ts("decode_start_unix", decode_start_unix).unix_ts("decode_end_unix", decode_end_unix);
        } else {
            r.null("decode_start_unix").null("decode_end_unix");
        }
        r.unix_ts("t_end_unix", t_end_unix)
            .i64("prefill_tokens", n_prompt)
            .num("prefill_elapsed_s", secs(tp0, tp1))
            .i64("decode_context_tokens", do_decode ? n_prompt : 0)
            .i64("decode_output_tokens", n_out)
            .i64("decode_forward_passes", static_cast<long long>(step_s.size()))
            .num("decode_elapsed_s", decode_elapsed)
            .raw("decode_step_s", steps)
            .num("total_elapsed_s", secs(t0, t1))
            .i64("kv_tokens_after", kv_after)
            .i64("eog_suppressed", eog_suppressed)
            .raw("output_token_ids", ids)
            .str("output_token_sha256", tokens_sha256(out_ids))
            .str("output_text_head", detok_head(vocab, out_ids, 200));
        emit(r);

        const long long expect_kv = static_cast<long long>(n_prompt) + n_out;
        if (kv_after != expect_kv) {
            fail("verify", fmt("kv_tokens_after=%lld, expected %lld", kv_after, expect_kv));
        }
    }
};

enum llama_split_mode split_mode_of(const std::string & s) {
    if (s == "none") return LLAMA_SPLIT_MODE_NONE;
    if (s == "row") return LLAMA_SPLIT_MODE_ROW;
    if (s == "tensor") return LLAMA_SPLIT_MODE_TENSOR;
    return LLAMA_SPLIT_MODE_LAYER;
}

enum llama_flash_attn_type flash_attn_of(const std::string & s) {
    if (s == "on") return LLAMA_FLASH_ATTN_TYPE_ENABLED;
    if (s == "off") return LLAMA_FLASH_ATTN_TYPE_DISABLED;
    return LLAMA_FLASH_ATTN_TYPE_AUTO;
}

int harness_main(int argc, char ** argv) {
    const Options o = parse_args(argc, argv);

    if (!o.llama_log.empty()) {
        g_log = fopen(o.llama_log.c_str(), "a");
        if (!g_log) fail("args", "cannot open --llama-log: " + o.llama_log);
    }
    llama_log_set(log_cb, nullptr);
    llama_backend_init();
    ggml_backend_load_all(); // no-op for a static build; picks up dynamic backends otherwise

    std::vector<ggml_backend_dev_t> devs = gpu_devices();
    emit_devices(devs);
    if (o.expect_devices > 0 && static_cast<int>(devs.size()) != o.expect_devices) {
        fail("devices", fmt("found %zu GPU devices, expected %d", devs.size(), o.expect_devices));
    }
    if (o.mode == "list-devices") {
        llama_backend_free();
        return 0;
    }
    if (devs.empty() && o.n_gpu_layers != 0) fail("devices", "no GPU devices found");
    if (!o.tensor_split.empty() && o.tensor_split.size() > devs.size()) {
        fail("args", fmt("--tensor-split has %zu entries for %zu GPU devices", o.tensor_split.size(), devs.size()));
    }
    if (o.tensor_split.size() > llama_max_devices()) fail("args", "--tensor-split exceeds llama_max_devices()");

    // Model.
    std::vector<ggml_backend_dev_t> dev_list = devs;
    dev_list.push_back(nullptr);
    std::vector<float> ts(llama_max_devices(), 0.0f);
    std::copy(o.tensor_split.begin(), o.tensor_split.end(), ts.begin());

    llama_model_params mp = llama_model_default_params();
    mp.devices = dev_list.data();
    mp.n_gpu_layers = o.n_gpu_layers;
    mp.split_mode = split_mode_of(o.split_mode);
    mp.main_gpu = o.main_gpu;
    mp.tensor_split = o.tensor_split.empty() ? nullptr : ts.data();

    const std::vector<DeviceMem> mem_before = device_memory(devs);
    const auto tl0 = Steady::now();
    llama_model * model = llama_model_load_from_file(o.model.c_str(), mp);
    const auto tl1 = Steady::now();
    if (!model) fail("model_load", "llama_model_load_from_file failed: " + o.model);
    const std::vector<DeviceMem> mem_after_model = device_memory(devs);

    // Context.
    llama_context_params cp = llama_context_default_params();
    cp.n_ctx = static_cast<uint32_t>(o.ctx_size);
    cp.n_batch = static_cast<uint32_t>(o.batch_size);
    cp.n_ubatch = static_cast<uint32_t>(o.ubatch_size);
    cp.n_seq_max = 1;
    cp.flash_attn_type = flash_attn_of(o.flash_attn);
    cp.no_perf = true;
    if (o.threads > 0) {
        cp.n_threads = o.threads;
        cp.n_threads_batch = o.threads;
    }
    const auto tc0 = Steady::now();
    llama_context * ctx = llama_init_from_model(model, cp);
    const auto tc1 = Steady::now();
    if (!ctx) fail("context_init", "llama_init_from_model failed");
    const std::vector<DeviceMem> mem_after_ctx = device_memory(devs);

    const llama_vocab * vocab = llama_model_get_vocab(model);
    const int n_vocab = llama_vocab_n_tokens(vocab);
    const int needed = o.prompt_tokens + (o.mode == "prefill" && o.warmup == 0 ? 0 : o.gen_tokens);
    if (static_cast<int>(llama_n_ctx(ctx)) < needed) {
        fail("context_init", fmt("n_ctx=%u < required %d", llama_n_ctx(ctx), needed));
    }

    char desc[256] = {0};
    llama_model_desc(model, desc, sizeof(desc));
    std::vector<uint8_t> is_eog(n_vocab, 0);
    int n_eog = 0;
    for (int t = 0; t < n_vocab; ++t) {
        if (llama_vocab_is_eog(vocab, t)) {
            is_eog[t] = 1;
            ++n_eog;
        }
    }

    emit(Obj()
             .str("event", "model_loaded")
             .num("load_seconds", secs(tl0, tl1))
             .num("context_init_seconds", secs(tc0, tc1))
             .str("model_desc", desc)
             .u64("model_size_bytes", llama_model_size(model))
             .u64("n_params", llama_model_n_params(model))
             .i64("n_layer", llama_model_n_layer(model))
             .i64("n_ctx", llama_n_ctx(ctx))
             .i64("n_ctx_train", llama_model_n_ctx_train(model))
             .i64("n_vocab", n_vocab)
             .i64("n_eog_tokens", n_eog)
             .i64("n_batch", llama_n_batch(ctx))
             .i64("n_ubatch", llama_n_ubatch(ctx))
             .str("split_mode", o.split_mode)
             .str("flash_attn", o.flash_attn)
             .raw("device_memory_after_model", memory_delta_json(mem_before, mem_after_model))
             .raw("device_memory_after_load", memory_delta_json(mem_before, mem_after_ctx))
             .str("llama_cpp_build", LLAMA_CPP_BUILD)
             .str("llama_cpp_commit", LLAMA_CPP_COMMIT)
             .str("system_info", llama_print_system_info()));

    const Prompt p = build_prompt(vocab, o);
    if (!o.tokens_out.empty()) {
        std::ofstream tf(o.tokens_out, std::ios::binary | std::ios::trunc);
        const std::string s = tokens_text(p.tokens);
        tf.write(s.data(), static_cast<std::streamsize>(s.size()));
        if (!tf) fail("prompt", "cannot write --tokens-out: " + o.tokens_out);
    }
    emit(Obj()
             .str("event", "prompt")
             .i64("prompt_tokens", static_cast<long long>(p.tokens.size()))
             .i64("requested_tokens", o.prompt_tokens)
             .i64("source_text_tokens", p.source_text_tokens)
             .i64("source_repeats", p.source_repeats)
             .boolean("bos_added", p.bos_added)
             .str("token_sha256", tokens_sha256(p.tokens)));

    Runner r{ctx, vocab, llama_get_memory(ctx), llama_batch_ext_init(ctx), static_cast<int>(llama_n_batch(ctx)),
             n_vocab, std::move(is_eog), {}, {}};
    if (!r.batch) fail("context_init", "llama_batch_ext_init failed");
    r.step_s.reserve(o.gen_tokens);
    r.out_ids.reserve(o.gen_tokens);

    for (int i = 0; i < o.warmup; ++i) {
        r.run(p.tokens, o.gen_tokens, "e2e", i, true);
    }
    for (int i = 0; i < o.reps; ++i) {
        r.run(p.tokens, o.gen_tokens, o.mode, i, false);
    }

    llama_batch_ext_free(r.batch);
    llama_free(ctx);
    llama_model_free(model);
    llama_backend_free();
    return 0;
}

} // namespace

int main(int argc, char ** argv) {
    std::setlocale(LC_NUMERIC, "C");
    try {
        const int rc = harness_main(argc, argv);
        if (g_log) fclose(g_log);
        return rc;
    } catch (const HarnessError & e) {
        emit(Obj().str("event", "error").str("stage", e.stage).str("message", e.what()));
    } catch (const std::exception & e) {
        emit(Obj().str("event", "error").str("stage", "internal").str("message", e.what()));
    }
    if (g_log) fflush(g_log);
    return 1;
}
