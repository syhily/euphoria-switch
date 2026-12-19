#ifndef WORKER_H
#define WORKER_H

#include <windows.h>
#include <stdint.h>
#include <setjmp.h>
#include <stdio.h>
#include <stddef.h>

#define MAP_NAME "Local\\YurisWorkerControl"
#define COUNTS_ADDR 0x10f00000U

typedef struct {
    volatile uint32_t state;
    volatile uint32_t worker_tid;
    volatile uint32_t mode;
} ControlBlock;

enum {
    CB_INIT = 0,
    CB_READY_FOR_BPS = 1,
    CB_GO = 2,
    CB_ALL_DONE = 3
};

typedef struct {
    uint32_t orig_esp;
    uint32_t esp_at_call;
    uint32_t eax;
    uint32_t edx;
    uint32_t ecx;
    uint32_t stack_delta;
    uint8_t st0_80[10];
    uint16_t fpcw;
    uint16_t pad;
} CallOut;

typedef char assert_callout_st0_offset[(offsetof(CallOut, st0_80) == 24) ? 1 : -1];
typedef char assert_callout_fpcw_offset[(offsetof(CallOut, fpcw) == 34) ? 1 : -1];
typedef char assert_callout_delta_offset[(offsetof(CallOut, stack_delta) == 20) ? 1 : -1];

extern void call_engine(CallOut *out, uint32_t fn, uint32_t eax_v, uint32_t edx_v, uint32_t ecx_v, const uint32_t *args, uint32_t nargs);

extern jmp_buf g_jmp;
extern volatile int g_jmp_active;
extern volatile uint32_t g_fault_code;
extern volatile uint32_t g_fault_eip;

static __inline void wr_u32(uint32_t addr, uint32_t val) {
    *(volatile uint32_t *)(uintptr_t)addr = val;
}

static __inline uint32_t rd_u32(uint32_t addr) {
    return *(volatile uint32_t *)(uintptr_t)addr;
}

static __inline void wr_u16(uint32_t addr, uint16_t val) {
    *(volatile uint16_t *)(uintptr_t)addr = val;
}

static __inline uint16_t rd_u16(uint32_t addr) {
    return *(volatile uint16_t *)(uintptr_t)addr;
}

static __inline void wr_u8(uint32_t addr, uint8_t val) {
    *(volatile uint8_t *)(uintptr_t)addr = val;
}

static __inline uint8_t rd_u8(uint32_t addr) {
    return *(volatile uint8_t *)(uintptr_t)addr;
}

void install_veh(void);
void write_hex_bytes(FILE *f, const uint8_t *p, uint32_t n);
int parse_hex_line_bytes(const char *s, uint8_t *dst, uint32_t max_n);

#endif
