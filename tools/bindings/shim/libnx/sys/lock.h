/* newlib <sys/lock.h> stand-in matching devkitA64 newlib: libnx mutex.h names these types; none of them are bound. */
#ifndef _SYS_LOCK_H_
#define _SYS_LOCK_H_
typedef int _LOCK_T;
typedef struct {
    int lock;
    int counter;
} _LOCK_RECURSIVE_T;
#endif
