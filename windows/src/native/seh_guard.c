#ifdef _WIN32
#include <windows.h>

typedef long long (*yu_guarded_fn)(void *);

static unsigned long guard_exc_code;
static void *guard_exc_addr;

static int capture_filter(unsigned long code, struct _EXCEPTION_POINTERS *info) {
    switch (code) {
        case 0xC0000005UL:
        case 0xC000001DUL:
        case 0xC0000094UL:
        case 0xC0000374UL:
        case 0xC00000FDUL:
            guard_exc_code = code;
            guard_exc_addr = (info && info->ExceptionRecord) ? (void *)info->ExceptionRecord->ExceptionAddress : NULL;
            return EXCEPTION_EXECUTE_HANDLER;
        default:
            return EXCEPTION_CONTINUE_SEARCH;
    }
}

long long yu_seh_guard_run(yu_guarded_fn fn, void *ctx, unsigned long *out_code, void **out_addr) {
    guard_exc_code = 0;
    guard_exc_addr = NULL;
    __try {
        *out_code = 0;
        *out_addr = NULL;
        return fn(ctx);
    } __except(capture_filter(GetExceptionCode(), GetExceptionInformation())) {
        *out_code = guard_exc_code ? guard_exc_code : (unsigned long)GetExceptionCode();
        *out_addr = guard_exc_addr;
        return 0;
    }
}
#else
typedef long long (*yu_guarded_fn)(void *);
long long yu_seh_guard_run(yu_guarded_fn fn, void *ctx, unsigned long *out_code, void **out_addr) {
    *out_code = 0;
    *out_addr = 0;
    return fn(ctx);
}
#endif
