#include <stdint.h>
#include <stddef.h>
#include <stdlib.h>
#include <string.h>
#include <stdio.h>
#include <malloc.h>
#include <time.h>
#include <sys/time.h>
#include <errno.h>

#include "quickjs.h"

/* --------------------------------------------------------------------------
 * OS-tail stubs for 0-import wasm32-wasi reactor build
 * -------------------------------------------------------------------------- */

#include <wasi/api.h>

static double host_wall_ms = 0.0;
static double host_mono_ms = 0.0;

/* OS-tail stubs for __imported_wasi_snapshot_preview1_* so quickjs-ng.wasm has 0 imports. */
int32_t __imported_wasi_snapshot_preview1_clock_time_get(int32_t id, int64_t precision, int32_t retptr0) {
    (void)precision;
    if (retptr0) {
        double ms = ((uint32_t)id == __WASI_CLOCKID_MONOTONIC) ? host_mono_ms : host_wall_ms;
        if (ms < 0.0) ms = 0.0;
        uint64_t ns = (uint64_t)(ms * 1000000.0);
        memcpy((void *)(uintptr_t)retptr0, &ns, sizeof(ns));
    }
    return 0;
}

int32_t __imported_wasi_snapshot_preview1_fd_close(int32_t fd) {
    (void)fd;
    return __WASI_ERRNO_BADF;
}

int32_t __imported_wasi_snapshot_preview1_fd_fdstat_get(int32_t fd, int32_t retptr0) {
    (void)fd;
    if (retptr0) {
        memset((void *)(uintptr_t)retptr0, 0, sizeof(__wasi_fdstat_t));
    }
    return __WASI_ERRNO_BADF;
}

int32_t __imported_wasi_snapshot_preview1_fd_seek(int32_t fd, int64_t offset, int32_t whence, int32_t retptr0) {
    (void)fd;
    (void)offset;
    (void)whence;
    if (retptr0) {
        uint64_t z = 0;
        memcpy((void *)(uintptr_t)retptr0, &z, sizeof(z));
    }
    return __WASI_ERRNO_SPIPE;
}

int32_t __imported_wasi_snapshot_preview1_fd_write(int32_t fd, int32_t iovs_ptr, int32_t iovs_len, int32_t retptr0) {
    (void)fd;
    const __wasi_ciovec_t *iovs = (const __wasi_ciovec_t *)(uintptr_t)iovs_ptr;
    uint32_t total = 0;
    for (int32_t i = 0; i < iovs_len; i++) {
        total += (uint32_t)iovs[i].buf_len;
    }
    if (retptr0) {
        memcpy((void *)(uintptr_t)retptr0, &total, sizeof(total));
    }
    return 0;
}

int32_t __imported_wasi_snapshot_preview1_random_get(int32_t buf_ptr, int32_t buf_len) {
    uint8_t *buf = (uint8_t *)(uintptr_t)buf_ptr;
    static uint64_t seed = 0x9e3779b97f4a7c15ULL;
    for (int32_t i = 0; i < buf_len; i++) {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        buf[i] = (uint8_t)(seed & 0xff);
    }
    return 0;
}

int close(int fd) {
    (void)fd;
    errno = EBADF;
    return -1;
}

_Noreturn void __imported_wasi_snapshot_preview1_proc_exit(int32_t rval) {
    (void)rval;
    __builtin_trap();
}

/* --------------------------------------------------------------------------
 * Host ABI & Result Header
 * -------------------------------------------------------------------------- */

typedef struct {
    uint32_t diff_ptr;
    uint32_t diff_len;
    uint32_t canvas_ptr;
    uint32_t canvas_len;
    uint32_t meta_ptr;
    uint32_t meta_len;
    uint32_t err_ptr;
    uint32_t err_len;
    uint32_t event_mask_lo;
    uint32_t event_mask_hi;
} HostResult;

static JSRuntime *g_rt = NULL;
static JSContext *g_ctx = NULL;
static HostResult g_res;
static size_t g_mem_limit = 0;
static int g_oom_flag = 0;

static void *qjs_rt_calloc(void *opaque, size_t count, size_t size) {
    (void)opaque;
    void *p = calloc(count, size);
    if (!p && count != 0 && size != 0) g_oom_flag = 1;
    return p;
}

static void *qjs_rt_malloc(void *opaque, size_t size) {
    (void)opaque;
    void *p = malloc(size);
    if (!p && size != 0) g_oom_flag = 1;
    return p;
}

static void qjs_rt_free(void *opaque, void *ptr) {
    (void)opaque;
    free(ptr);
}

static void *qjs_rt_realloc(void *opaque, void *ptr, size_t size) {
    (void)opaque;
    void *p = realloc(ptr, size);
    if (!p && size != 0) g_oom_flag = 1;
    return p;
}

static size_t qjs_rt_malloc_usable_size(const void *ptr) {
    return ptr ? malloc_usable_size((void *)ptr) : 0;
}

static const JSMallocFunctions qjs_malloc_funcs = {
    qjs_rt_calloc,
    qjs_rt_malloc,
    qjs_rt_free,
    qjs_rt_realloc,
    qjs_rt_malloc_usable_size
};

static const char *g_diff_cstr = NULL;
static const char *g_meta_cstr = NULL;
static const char *g_err_cstr = NULL;
static JSValue g_canvas_val = JS_UNDEFINED;
static JSValue g_dispatch_fn = JS_UNDEFINED;
static JSValue g_flush_fn = JS_UNDEFINED;

static void clear_outputs(void) {
    if (g_ctx) {
        if (g_diff_cstr) {
            JS_FreeCString(g_ctx, g_diff_cstr);
            g_diff_cstr = NULL;
        }
        if (g_meta_cstr) {
            JS_FreeCString(g_ctx, g_meta_cstr);
            g_meta_cstr = NULL;
        }
        if (g_err_cstr) {
            JS_FreeCString(g_ctx, g_err_cstr);
            g_err_cstr = NULL;
        }
        if (!JS_IsUndefined(g_canvas_val)) {
            JS_FreeValue(g_ctx, g_canvas_val);
            g_canvas_val = JS_UNDEFINED;
        }
    }
    g_res.diff_ptr = 0;
    g_res.diff_len = 0;
    g_res.canvas_ptr = 0;
    g_res.canvas_len = 0;
    g_res.meta_ptr = 0;
    g_res.meta_len = 0;
    g_res.err_ptr = 0;
    g_res.err_len = 0;
}

static int capture_exception(JSContext *ctx) {
    if (g_err_cstr) {
        JS_FreeCString(ctx, g_err_cstr);
        g_err_cstr = NULL;
    }
    JSValue exc = JS_GetException(ctx);
    int is_oom = g_oom_flag;
    if (JS_IsNull(exc) && g_rt && g_mem_limit > 0) {
        JSMemoryUsage stats;
        JS_ComputeMemoryUsage(g_rt, &stats);
        if ((size_t)stats.malloc_size + 4096 >= g_mem_limit) {
            is_oom = 1;
        }
    }
    if (!is_oom && JS_IsUncatchableError(exc)) {
        JSValue msg_prop = JS_GetPropertyStr(ctx, exc, "message");
        if (JS_IsString(msg_prop)) {
            const char *mc = JS_ToCString(ctx, msg_prop);
            if (!mc || strstr(mc, "out of memory") != NULL) {
                is_oom = 1;
            }
            if (mc) JS_FreeCString(ctx, mc);
        } else {
            is_oom = 1;
        }
        JS_FreeValue(ctx, msg_prop);
    }
    JSValue stack = JS_GetPropertyStr(ctx, exc, "stack");
    size_t msg_len = 0;
    const char *msg = JS_ToCStringLen(ctx, &msg_len, exc);
    if (!msg && JS_IsUncatchableError(exc)) {
        is_oom = 1;
    }
    if (JS_IsString(stack)) {
        size_t stack_len = 0;
        const char *st = JS_ToCStringLen(ctx, &stack_len, stack);
        if (st && stack_len > 0) {
            JSValue combined = JS_UNDEFINED;
            if (msg) {
                size_t total = msg_len + 1 + stack_len;
                if (total > 4096) total = 4096;
                char *buf = (char *)js_malloc(ctx, total + 1);
                if (buf) {
                    size_t m = msg_len < total ? msg_len : total;
                    memcpy(buf, msg, m);
                    if (m < total) {
                        buf[m++] = '\n';
                        size_t s = total - m;
                        if (s > stack_len) s = stack_len;
                        memcpy(buf + m, st, s);
                        m += s;
                    }
                    buf[m] = '\0';
                    combined = JS_NewStringLen(ctx, buf, m);
                    js_free(ctx, buf);
                }
            }
            if (!JS_IsUndefined(combined)) {
                if (msg) JS_FreeCString(ctx, msg);
                msg = JS_ToCStringLen(ctx, &msg_len, combined);
                JS_FreeValue(ctx, combined);
            }
        }
        if (st) JS_FreeCString(ctx, st);
    }
    JS_FreeValue(ctx, stack);
    if (msg) {
        g_err_cstr = msg;
        g_res.err_ptr = (uint32_t)(uintptr_t)msg;
        g_res.err_len = (uint32_t)msg_len;
    } else if (is_oom) {
        static const char oom_fallback[] = "out of memory";
        g_res.err_ptr = (uint32_t)(uintptr_t)oom_fallback;
        g_res.err_len = (uint32_t)(sizeof(oom_fallback) - 1);
    } else {
        static const char fallback[] = "JavaScript exception";
        g_res.err_ptr = (uint32_t)(uintptr_t)fallback;
        g_res.err_len = (uint32_t)(sizeof(fallback) - 1);
    }
    JS_FreeValue(ctx, exc);
    g_oom_flag = 0;
    return is_oom ? -2 : -1;
}

static int drain_jobs(void) {
    JSContext *job_ctx = NULL;
    int err;
    while ((err = JS_ExecutePendingJob(g_rt, &job_ctx)) > 0) {
        /* continue draining microtasks */
    }
    if (err < 0) {
        return capture_exception(job_ctx ? job_ctx : g_ctx);
    }
    return 0;
}

/* __nana_native.set_diff(str) */
static JSValue js_native_set_diff(JSContext *ctx, JSValueConst this_val, int argc, JSValueConst *argv) {
    (void)this_val;
    if (g_diff_cstr) {
        JS_FreeCString(ctx, g_diff_cstr);
        g_diff_cstr = NULL;
    }
    g_res.diff_ptr = 0;
    g_res.diff_len = 0;
    if (argc >= 1 && JS_IsString(argv[0])) {
        size_t len = 0;
        const char *s = JS_ToCStringLen(ctx, &len, argv[0]);
        if (!s) return JS_EXCEPTION;
        g_diff_cstr = s;
        g_res.diff_ptr = (uint32_t)(uintptr_t)s;
        g_res.diff_len = (uint32_t)len;
    }
    return JS_UNDEFINED;
}

/* __nana_native.set_meta(str) */
static JSValue js_native_set_meta(JSContext *ctx, JSValueConst this_val, int argc, JSValueConst *argv) {
    (void)this_val;
    if (g_meta_cstr) {
        JS_FreeCString(ctx, g_meta_cstr);
        g_meta_cstr = NULL;
    }
    g_res.meta_ptr = 0;
    g_res.meta_len = 0;
    if (argc >= 1 && JS_IsString(argv[0])) {
        size_t len = 0;
        const char *s = JS_ToCStringLen(ctx, &len, argv[0]);
        if (!s) return JS_EXCEPTION;
        g_meta_cstr = s;
        g_res.meta_ptr = (uint32_t)(uintptr_t)s;
        g_res.meta_len = (uint32_t)len;
    }
    return JS_UNDEFINED;
}

/* __nana_native.set_canvas(arrayBuffer, byteLen) */
static JSValue js_native_set_canvas(JSContext *ctx, JSValueConst this_val, int argc, JSValueConst *argv) {
    (void)this_val;
    if (!JS_IsUndefined(g_canvas_val)) {
        JS_FreeValue(ctx, g_canvas_val);
        g_canvas_val = JS_UNDEFINED;
    }
    g_res.canvas_ptr = 0;
    g_res.canvas_len = 0;
    if (argc >= 2 && !JS_IsUndefined(argv[0]) && !JS_IsNull(argv[0])) {
        size_t buf_size = 0;
        uint8_t *buf = JS_GetArrayBuffer(ctx, &buf_size, argv[0]);
        if (!buf) {
            return JS_ThrowTypeError(ctx, "set_canvas expects ArrayBuffer");
        }
        uint32_t used_len = 0;
        if (JS_ToUint32(ctx, &used_len, argv[1]) != 0) {
            return JS_EXCEPTION;
        }
        if ((size_t)used_len > buf_size) {
            return JS_ThrowRangeError(ctx, "canvas byteLen exceeds ArrayBuffer");
        }
        if (used_len > 0) {
            g_canvas_val = JS_DupValue(ctx, argv[0]);
            g_res.canvas_ptr = (uint32_t)(uintptr_t)buf;
            g_res.canvas_len = used_len;
        }
    }
    return JS_UNDEFINED;
}

/* 1 capability-free read-only data query import */
__attribute__((import_module("nanatype"), import_name("host_data_query")))
extern int32_t host_data_query(uint32_t req_ptr, uint32_t req_len, uint32_t out_ptr, uint32_t out_cap);

#define DATA_QUERY_MAX_REQ_BYTES 2048u
#define DATA_QUERY_OUT_CAP (64u * 1024u + 512u)

static char g_data_query_out[DATA_QUERY_OUT_CAP + 1u];

/* __nana_native.data_query(reqJson) -> parsed JS value or throws Error */
static JSValue js_native_data_query(JSContext *ctx, JSValueConst this_val, int argc, JSValueConst *argv) {
    (void)this_val;
    if (argc < 1 || !JS_IsString(argv[0])) {
        return JS_ThrowTypeError(ctx, "data_query requires a JSON string");
    }
    size_t req_len = 0;
    const char *req_str = JS_ToCStringLen(ctx, &req_len, argv[0]);
    if (!req_str) return JS_EXCEPTION;
    if (req_len > DATA_QUERY_MAX_REQ_BYTES) {
        JS_FreeCString(ctx, req_str);
        return JS_ThrowRangeError(ctx, "data query exceeds budget");
    }

    int32_t rc = host_data_query(
        (uint32_t)(uintptr_t)req_str,
        (uint32_t)req_len,
        (uint32_t)(uintptr_t)g_data_query_out,
        (uint32_t)DATA_QUERY_OUT_CAP
    );
    JS_FreeCString(ctx, req_str);

    if (rc < 0) {
        size_t err_len = (size_t)(-(int64_t)rc);
        if (err_len > DATA_QUERY_OUT_CAP) err_len = DATA_QUERY_OUT_CAP;
        JSValue err = JS_NewError(ctx);
        if (!JS_IsException(err)) {
            JSValue msg = JS_NewStringLen(ctx, g_data_query_out, err_len);
            JS_SetPropertyStr(ctx, err, "message", msg);
        }
        return JS_Throw(ctx, err);
    }

    size_t out_len = (size_t)rc;
    if (out_len > DATA_QUERY_OUT_CAP) {
        return JS_ThrowRangeError(ctx, "data result exceeds budget");
    }
    g_data_query_out[out_len] = '\0';
    return JS_ParseJSON(ctx, g_data_query_out, out_len, "<data>");
}

/* __nana_native.set_event_mask(lo, hi) */
static JSValue js_native_set_event_mask(JSContext *ctx, JSValueConst this_val, int argc, JSValueConst *argv) {
    (void)this_val;
    uint32_t lo = 0, hi = 0;
    if (argc >= 1 && JS_ToUint32(ctx, &lo, argv[0]) != 0) return JS_EXCEPTION;
    if (argc >= 2 && JS_ToUint32(ctx, &hi, argv[1]) != 0) return JS_EXCEPTION;
    g_res.event_mask_lo = lo;
    g_res.event_mask_hi = hi;
    return JS_UNDEFINED;
}

/* __nana_native.mono_now() -> host monotonic clock in ms */
static JSValue js_native_mono_now(JSContext *ctx, JSValueConst this_val, int argc, JSValueConst *argv) {
    (void)this_val;
    (void)argc;
    (void)argv;
    return JS_NewFloat64(ctx, host_mono_ms);
}

__attribute__((export_name("qjs_init")))
uint32_t qjs_init(uint32_t mem_limit, uint32_t stack_limit) {
    if (g_rt) return 0;
    memset(&g_res, 0, sizeof(g_res));
    g_oom_flag = 0;
    g_rt = JS_NewRuntime2(&qjs_malloc_funcs, NULL);
    if (!g_rt) return 0;
    if (mem_limit > 0) {
        g_mem_limit = (size_t)mem_limit;
        JS_SetMemoryLimit(g_rt, (size_t)mem_limit);
    }
    if (stack_limit > 0) {
        JS_SetMaxStackSize(g_rt, (size_t)stack_limit);
    }
    g_ctx = JS_NewContext(g_rt);
    if (!g_ctx) {
        JS_FreeRuntime(g_rt);
        g_rt = NULL;
        return 0;
    }

    JSValue global = JS_GetGlobalObject(g_ctx);
    JSValue native = JS_NewObject(g_ctx);
    JS_SetPropertyStr(g_ctx, native, "set_diff",
        JS_NewCFunction(g_ctx, js_native_set_diff, "set_diff", 1));
    JS_SetPropertyStr(g_ctx, native, "set_meta",
        JS_NewCFunction(g_ctx, js_native_set_meta, "set_meta", 1));
    JS_SetPropertyStr(g_ctx, native, "set_canvas",
        JS_NewCFunction(g_ctx, js_native_set_canvas, "set_canvas", 2));
    JS_SetPropertyStr(g_ctx, native, "set_event_mask",
        JS_NewCFunction(g_ctx, js_native_set_event_mask, "set_event_mask", 2));
    JS_SetPropertyStr(g_ctx, native, "data_query",
        JS_NewCFunction(g_ctx, js_native_data_query, "data_query", 1));
    JS_SetPropertyStr(g_ctx, native, "mono_now",
        JS_NewCFunction(g_ctx, js_native_mono_now, "mono_now", 0));
    JS_SetPropertyStr(g_ctx, global, "__nana_native", native);
    JS_FreeValue(g_ctx, global);

    return (uint32_t)(uintptr_t)&g_res;
}

__attribute__((export_name("qjs_set_clock")))
void qjs_set_clock(double wall_ms, double mono_ms) {
    host_wall_ms = wall_ms;
    host_mono_ms = mono_ms;
}

__attribute__((export_name("qjs_set_memory_limit")))
void qjs_set_memory_limit(uint32_t mem_limit) {
    if (g_rt && mem_limit > 0) {
        g_mem_limit = (size_t)mem_limit;
        JS_SetMemoryLimit(g_rt, (size_t)mem_limit);
    }
}

__attribute__((export_name("qjs_alloc")))
uint32_t qjs_alloc(uint32_t size) {
    void *p = malloc((size_t)size);
    return (uint32_t)(uintptr_t)p;
}

__attribute__((export_name("qjs_free")))
void qjs_free(uint32_t ptr) {
    free((void *)(uintptr_t)ptr);
}

static void cache_prelude_fns(void) {
    if (!g_ctx) return;
    if (JS_IsUndefined(g_dispatch_fn) || JS_IsUndefined(g_flush_fn)) {
        JSValue global = JS_GetGlobalObject(g_ctx);
        if (JS_IsUndefined(g_dispatch_fn)) {
            JSValue fn = JS_GetPropertyStr(g_ctx, global, "__nana_dispatch");
            if (JS_IsFunction(g_ctx, fn)) {
                g_dispatch_fn = fn;
            } else {
                JS_FreeValue(g_ctx, fn);
            }
        }
        if (JS_IsUndefined(g_flush_fn)) {
            JSValue fn = JS_GetPropertyStr(g_ctx, global, "__nana_flush");
            if (JS_IsFunction(g_ctx, fn)) {
                g_flush_fn = fn;
            } else {
                JS_FreeValue(g_ctx, fn);
            }
        }
        JS_FreeValue(g_ctx, global);
    }
}

static int run_flush(void) {
    cache_prelude_fns();
    if (!JS_IsUndefined(g_flush_fn)) {
        JSValue ret = JS_Call(g_ctx, g_flush_fn, JS_UNDEFINED, 0, NULL);
        if (JS_IsException(ret)) {
            return capture_exception(g_ctx);
        }
        JS_FreeValue(g_ctx, ret);
    }
    return 0;
}

__attribute__((export_name("qjs_eval")))
int32_t qjs_eval(uint32_t code_ptr, uint32_t code_len, uint32_t name_ptr, int32_t flags) {
    if (!g_ctx) return -1;
    g_oom_flag = 0;
    clear_outputs();
    const char *code = (const char *)(uintptr_t)code_ptr;
    const char *name = name_ptr ? (const char *)(uintptr_t)name_ptr : "<plugin>";
    JSValue val = JS_Eval(g_ctx, code, (size_t)code_len, name, flags);
    if (JS_IsException(val)) {
        return capture_exception(g_ctx);
    }
    JS_FreeValue(g_ctx, val);
    if (flags & JS_EVAL_FLAG_COMPILE_ONLY) {
        return 0;
    }
    int rc = drain_jobs();
    if (rc != 0) {
        return rc;
    }
    rc = run_flush();
    if (rc != 0) {
        return rc;
    }
    return 0;
}

__attribute__((export_name("qjs_dispatch")))
int32_t qjs_dispatch(uint32_t json_ptr, uint32_t json_len) {
    if (!g_ctx) return -1;
    g_oom_flag = 0;
    clear_outputs();
    cache_prelude_fns();
    if (JS_IsUndefined(g_dispatch_fn)) {
        static const char missing[] = "__nana_dispatch is not defined";
        g_res.err_ptr = (uint32_t)(uintptr_t)missing;
        g_res.err_len = (uint32_t)(sizeof(missing) - 1);
        return -1;
    }
    const char *json = (const char *)(uintptr_t)json_ptr;
    JSValue arg = JS_ParseJSON(g_ctx, json, (size_t)json_len, "<event>");
    if (JS_IsException(arg)) {
        return capture_exception(g_ctx);
    }
    JSValue ret = JS_Call(g_ctx, g_dispatch_fn, JS_UNDEFINED, 1, &arg);
    JS_FreeValue(g_ctx, arg);
    if (JS_IsException(ret)) {
        return capture_exception(g_ctx);
    }
    JS_FreeValue(g_ctx, ret);
    int rc = drain_jobs();
    if (rc != 0) {
        return rc;
    }
    rc = run_flush();
    if (rc != 0) {
        return rc;
    }
    return 0;
}

__attribute__((export_name("qjs_run_gc")))
void qjs_run_gc(void) {
    if (g_rt) {
        JS_RunGC(g_rt);
    }
}

__attribute__((export_name("qjs_mem_used")))
uint32_t qjs_mem_used(void) {
    if (!g_rt) return 0;
    JSMemoryUsage stats;
    JS_ComputeMemoryUsage(g_rt, &stats);
    return (uint32_t)stats.malloc_size;
}

__attribute__((export_name("qjs_clear_outputs")))
void qjs_clear_outputs(void) {
    clear_outputs();
}
