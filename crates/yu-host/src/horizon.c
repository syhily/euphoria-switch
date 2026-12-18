#include <switch.h>
#include <stddef.h>

long sysconf(int name) {
    switch (name) {
    case 8:
        return 0x1000;
    case 9:
    case 10: {
        u64 mask = 0;
        if (R_FAILED(svcGetInfo(&mask, InfoType_CoreMask, CUR_PROCESS_HANDLE, 0))) {
            return 1;
        }
        return (long)__builtin_popcountll(mask);
    }
    default:
        return -1;
    }
}

int getrandom(void *buf, size_t buflen, unsigned int flags) {
    (void)flags;
    randomGet(buf, buflen);
    return (int)buflen;
}

void wotlknx_release_start_screen(void) {
}
