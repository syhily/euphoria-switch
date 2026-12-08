#include <pthread.h>
#include <stdlib.h>
#include <switch.h>

extern void *__aarch64_read_tp(void);
extern int __real_pthread_create(pthread_t *thread, const pthread_attr_t *attr, void *(*start)(void *), void *arg);

static inline void set_thread_pointer(void) {
    void *tp = __aarch64_read_tp();
    __asm__ volatile("msr tpidr_el0, %0" ::"r"(tp));
}

extern unsigned int __nx_applet_exit_mode;
extern void __libnx_exit(int rc) __attribute__((noreturn));

static void exit_through_applet(void) {
    __nx_applet_exit_mode = 1;
    __libnx_exit(0);
}

__attribute__((constructor(101))) static void main_thread_pointer(void) {
    set_thread_pointer();
    atexit(exit_through_applet);
}

typedef struct {
    void *(*start)(void *);
    void *arg;
} Start;

static void *trampoline(void *p) {
    Start s = *(Start *)p;
    free(p);
    set_thread_pointer();
    return s.start(s.arg);
}

int __wrap_pthread_create(pthread_t *thread, const pthread_attr_t *attr, void *(*start)(void *), void *arg) {
    Start *s = malloc(sizeof(Start));
    if (!s) {
        return 11;
    }
    s->start = start;
    s->arg = arg;
    int result = __real_pthread_create(thread, attr, trampoline, s);
    if (result != 0) {
        free(s);
    }
    return result;
}

int __wrap_pthread_atfork(void (*prepare)(void), void (*parent)(void), void (*child)(void)) {
    (void)prepare;
    (void)parent;
    (void)child;
    return 0;
}
