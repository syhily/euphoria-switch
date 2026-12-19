#include "worker.h"
#include "sha256.h"
#include <tlhelp32.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

jmp_buf g_jmp;
volatile int g_jmp_active = 0;
volatile uint32_t g_fault_code = 0;
volatile uint32_t g_fault_eip = 0;
volatile uint32_t g_fault_addr = 0;
static volatile uint16_t g_fault_fpcw = 0x027f;
static volatile uint32_t g_fault_eax = 0, g_fault_edx = 0;

static LONG CALLBACK worker_veh(PEXCEPTION_POINTERS ep) {
    if (!g_jmp_active) return EXCEPTION_CONTINUE_SEARCH;
    __asm__ volatile("fnstcw %0" : "=m"(g_fault_fpcw));
    g_fault_eax = ep->ContextRecord->Eax;
    g_fault_edx = ep->ContextRecord->Edx;
    g_jmp_active = 0;
    g_fault_code = (uint32_t)ep->ExceptionRecord->ExceptionCode;
    g_fault_eip = (uint32_t)(uintptr_t)ep->ExceptionRecord->ExceptionAddress;
    g_fault_addr = ep->ExceptionRecord->NumberParameters >= 2 ? (uint32_t)ep->ExceptionRecord->ExceptionInformation[1] : 0;
    longjmp(g_jmp, 1);
}

void install_veh(void) {
    AddVectoredExceptionHandler(1, worker_veh);
}

void write_hex_bytes(FILE *f, const uint8_t *p, uint32_t n) {
    static const char hd[] = "0123456789abcdef";
    for (uint32_t i = 0; i < n; i++) {
        fputc(hd[p[i] >> 4], f);
        fputc(hd[p[i] & 15], f);
    }
}

int parse_hex_line_bytes(const char *s, uint8_t *dst, uint32_t max_n) {
    uint32_t n = 0;
    while (s[0] && s[1]) {
        if (s[0] == '\n' || s[0] == '\r' || s[0] == ' ' || s[0] == '\t') break;
        unsigned int byte = 0;
        if (sscanf(s, "%2x", &byte) != 1) return -1;
        if (n >= max_n) return -2;
        dst[n++] = (uint8_t)byte;
        s += 2;
    }
    return (int)n;
}

typedef struct {
    uint32_t addr;
    uint32_t size;
    uint8_t *data;
} Patch;

typedef struct {
    uint32_t addr;
    uint32_t size;
} ReadSpec;

static void free_patches(Patch *p, uint32_t n) {
    for (uint32_t i = 0; i < n; i++) free(p[i].data);
    free(p);
}

static int read_patch_line(FILE *f, Patch *out) {
    unsigned int addr = 0, size = 0;
    if (fscanf(f, "%x %x\n", &addr, &size) != 2) return -1;
    char *hexbuf = (char *)malloc(size * 2 + 32);
    if (!hexbuf) return -1;
    if (!fgets(hexbuf, (int)(size * 2 + 32), f)) { free(hexbuf); return -1; }
    out->addr = (uint32_t)addr;
    out->size = (uint32_t)size;
    out->data = (uint8_t *)malloc(size ? size : 1);
    int n = parse_hex_line_bytes(hexbuf, out->data, size);
    free(hexbuf);
    if (n != (int)size) return -1;
    return 0;
}

static void apply_patches(const Patch *patches, uint32_t n) {
    for (uint32_t i = 0; i < n; i++) {
        memcpy((void *)(uintptr_t)patches[i].addr, patches[i].data, patches[i].size);
    }
}

static uint32_t g_iat_dialog = 0, g_iat_sc = 0, g_orig_dialog = 0, g_orig_sc = 0;

static int __attribute__((stdcall)) stub_dialogbox(HINSTANCE a, LPCSTR b, HWND c, DLGPROC d, LPARAM e) {
    (void)a; (void)b; (void)c; (void)d; (void)e;
    wr_u32(COUNTS_ADDR, rd_u32(COUNTS_ADDR) + 1);
    wr_u32(COUNTS_ADDR + 8, (uint32_t)(uintptr_t)b);
    return 1;
}

static int __attribute__((stdcall)) stub_showcursor(BOOL a) {
    (void)a;
    wr_u32(COUNTS_ADDR + 4, rd_u32(COUNTS_ADDR + 4) + 1);
    return 1;
}

static void set_dialog_stub(int enable) {
    if (!g_iat_dialog) return;
    DWORD oldp = 0;
    VirtualProtect((LPVOID)(uintptr_t)g_iat_dialog, 8, PAGE_READWRITE, &oldp);
    if (enable) {
        wr_u32(g_iat_dialog, (uint32_t)(uintptr_t)&stub_dialogbox);
        wr_u32(g_iat_sc, (uint32_t)(uintptr_t)&stub_showcursor);
    } else {
        wr_u32(g_iat_dialog, g_orig_dialog);
        wr_u32(g_iat_sc, g_orig_sc);
    }
}

static void suspend_main_thread_only(void) {
    DWORD mtid = 0;
    HANDLE cmap = OpenFileMappingA(FILE_MAP_ALL_ACCESS, FALSE, MAP_NAME);
    if (cmap) {
        DWORD *mp = (DWORD *)MapViewOfFile(cmap, FILE_MAP_ALL_ACCESS, 0, 0, 4096);
        if (mp) {
            mtid = mp[0];
            UnmapViewOfFile(mp);
        }
        CloseHandle(cmap);
    }
    if (mtid && mtid != GetCurrentThreadId()) {
        HANDLE ht = OpenThread(THREAD_SUSPEND_RESUME, FALSE, mtid);
        if (ht) {
            SuspendThread(ht);
            CloseHandle(ht);
        }
    }
    Sleep(10);
}

static BOOL CALLBACK find_dialog_proc_cb(HWND hwnd, LPARAM lparam) {
    DWORD pid = 0;
    GetWindowThreadProcessId(hwnd, &pid);
    if (pid == GetCurrentProcessId()) {
        char cls[64] = {0};
        GetClassNameA(hwnd, cls, sizeof(cls) - 1);
        if (strcmp(cls, "#32770") == 0 && IsWindowVisible(hwnd)) {
            *(HWND *)lparam = hwnd;
            return FALSE;
        }
    }
    return TRUE;
}

static DWORD WINAPI dialog_autoclose_thread(LPVOID param) {
    (void)param;
    DWORD deadline = GetTickCount() + 15000;
    while (GetTickCount() < deadline) {
        HWND found = NULL;
        EnumWindows(find_dialog_proc_cb, (LPARAM)&found);
        if (found) {
            wr_u32(COUNTS_ADDR + 0x20, rd_u32(COUNTS_ADDR + 0x20) + 1);
            PostMessageA(found, WM_COMMAND, 0x40a, 0);
            Sleep(30);
        } else {
            Sleep(20);
        }
    }
    return 0;
}

static void maybe_start_dialog_autoclose(void) {
    char buf[8];
    DWORD n = GetEnvironmentVariableA("YURIS_WORKER_AUTOCLOSE", buf, sizeof(buf));
    if (n && atoi(buf) == 1) {
        wr_u32(COUNTS_ADDR + 0x20, 0);
        HANDLE th = CreateThread(NULL, 0, dialog_autoclose_thread, NULL, 0, NULL);
        if (th) CloseHandle(th);
    }
}

int run_case_file(const char *in_path, const char *out_path, int is_game, int suspend_main) {
    install_veh();

    void *arena = VirtualAlloc((LPVOID)(uintptr_t)0x10000000U, 0x08000000U, MEM_RESERVE | MEM_COMMIT, PAGE_EXECUTE_READWRITE);
    if (arena != (LPVOID)(uintptr_t)0x10000000U) {
        fprintf(stderr, "arena VirtualAlloc at 0x10000000 failed (got %p err=%lu)\n", arena, GetLastError());
        return 3;
    }
    memset(arena, 0x00, 0x08000000U);

    g_iat_dialog = is_game ? 0x57033cU : 0x56d334U;
    g_iat_sc = is_game ? 0x57031cU : 0x56d314U;
    g_orig_dialog = rd_u32(g_iat_dialog);
    g_orig_sc = rd_u32(g_iat_sc);

    FILE *fi = fopen(in_path, "rb");
    if (!fi) { fprintf(stderr, "open input failed %s err=%lu\n", in_path, GetLastError()); return 4; }
    FILE *fo = fopen(out_path, "wb");
    if (!fo) { fprintf(stderr, "open output failed %s err=%lu\n", out_path, GetLastError()); fclose(fi); return 5; }
    if (suspend_main) suspend_main_thread_only();

    unsigned int ncases = 0, ncommon = 0;
    unsigned int game_flag = 0;
    if (fscanf(fi, "CASES %u COMMON %u GAME %u\n", &ncases, &ncommon, &game_flag) != 3 || (int)game_flag != is_game) {
        fprintf(stderr, "header mismatch ncases=%u common=%u game=%u expected game=%d\n", ncases, ncommon, game_flag, is_game);
        fclose(fi); fclose(fo); return 6;
    }

    Patch *common = (Patch *)calloc(ncommon ? ncommon : 1, sizeof(Patch));
    for (uint32_t i = 0; i < ncommon; i++) {
        if (read_patch_line(fi, &common[i]) != 0) {
            fprintf(stderr, "bad common patch %u\n", i);
            fclose(fi); fclose(fo); return 7;
        }
    }

    apply_patches(common, ncommon);
    {
        CallOut init_out;
        memset(&init_out, 0, sizeof(init_out));
        uint32_t ta[1] = {1};
        g_jmp_active = 1;
        if (setjmp(g_jmp) == 0) {
            call_engine(&init_out, is_game ? 0x45CFB0U : 0x45AF90U, 0, 0, 0, ta, 1);
            g_jmp_active = 0;
        } else {
            g_jmp_active = 0;
        }
    }
    fprintf(fo, "HEADER\t%s\t%d\t%lu\t%lu\t%x\t%p\n", is_game ? "game" : "sdk", is_game, (unsigned long)GetCurrentProcessId(), (unsigned long)GetCurrentThreadId(), g_orig_dialog, arena);
    fflush(fo);

    volatile uint32_t completed_cases = 0, non_fault_completed = 0;
    for (volatile uint32_t ci = 0; ci < ncases; ci++) {
        char idbuf[256];
        unsigned int fn, ax, dx, cx, nst, npat, nread, use_stub, reset_arena;
        if (fscanf(fi, "CASE %255s %x %x %x %x %u %u %u %u %u\n", idbuf, &fn, &ax, &dx, &cx, &nst, &npat, &nread, &use_stub, &reset_arena) != 10) {
            fprintf(stderr, "bad case header %u\n", ci);
            fclose(fi); fclose(fo); return 8;
        }
        uint32_t stack_args[64];
        for (uint32_t s = 0; s < nst; s++) {
            unsigned int v = 0;
            if (fscanf(fi, "%x", &v) != 1) { fprintf(stderr, "bad stack arg\n"); return 9; }
            if (s < 64) stack_args[s] = v;
        }
        fscanf(fi, "\n");
        Patch *cp = (Patch *)calloc(npat ? npat : 1, sizeof(Patch));
        for (uint32_t p = 0; p < npat; p++) {
            if (read_patch_line(fi, &cp[p]) != 0) {
                fprintf(stderr, "bad case patch %u in %s\n", p, idbuf);
                return 10;
            }
        }
        ReadSpec *reads = (ReadSpec *)calloc(nread ? nread : 1, sizeof(ReadSpec));
        for (uint32_t r = 0; r < nread; r++) {
            unsigned int ra = 0, rs = 0;
            if (fscanf(fi, "READ %x %x\n", &ra, &rs) != 2) {
                fprintf(stderr, "bad read spec in %s\n", idbuf);
                return 11;
            }
            reads[r].addr = ra;
            reads[r].size = rs;
        }

        if (reset_arena) memset(arena, 0x00, 0x08000000U);
        set_dialog_stub(1);
        apply_patches(common, ncommon);
        apply_patches(cp, npat);
        wr_u32(is_game ? 0x7E8F8CU : 0x7E4FCCU, (uint32_t)(uintptr_t)GetProcessHeap());
        set_dialog_stub((int)use_stub);
        wr_u32(COUNTS_ADDR, 0);
        wr_u32(COUNTS_ADDR + 4, 0);
        wr_u32(COUNTS_ADDR + 8, 0);

        CallOut out;
        memset(&out, 0, sizeof(out));
        g_fault_code = 0;
        g_fault_eip = 0;
        g_fault_addr = 0;
        maybe_start_dialog_autoclose();
        g_jmp_active = 1;
        uint32_t completed = 0;
        if (setjmp(g_jmp) == 0) {
            call_engine(&out, fn, ax, dx, cx, stack_args, nst);
            g_jmp_active = 0;
            completed = 1;
        } else {
            g_jmp_active = 0;
            completed = 0;
            out.fpcw = g_fault_fpcw;
            out.eax = g_fault_eax;
            out.edx = g_fault_edx;
        }
        completed_cases++;
        if (completed) non_fault_completed++;

        fprintf(fo, "RESULT\t%s\t%u\t%x\t%x\t%x\t%x\t%x\t", idbuf, completed, out.eax, out.edx, out.ecx, out.stack_delta, out.fpcw);
        write_hex_bytes(fo, out.st0_80, 10);
        fprintf(fo, "\t%x\t%x\t%x\t%x\t%x\t%x", g_fault_code, g_fault_eip, g_fault_addr, rd_u32(COUNTS_ADDR), rd_u32(COUNTS_ADDR + 4), rd_u32(COUNTS_ADDR + 0x20));
        for (uint32_t r = 0; r < nread; r++) {
            uint8_t *p = (uint8_t *)(uintptr_t)reads[r].addr;
            char sha[65];
            sha256_hex(p, reads[r].size, sha);
            fprintf(fo, "\t%x:%x:%s:", reads[r].addr, reads[r].size, sha);
            uint32_t cap = reads[r].size > 512 ? 512 : reads[r].size;
            write_hex_bytes(fo, p, cap);
        }
        fprintf(fo, "\n");
        fflush(fo);

        free_patches(cp, npat);
        free(reads);
    }

    set_dialog_stub(1);
    fprintf(fo, "END completed_cases=%u non_fault_completed=%u\n", completed_cases, non_fault_completed);
    fclose(fi);
    fclose(fo);
    free_patches(common, ncommon);
    return completed_cases > 0 ? 0 : 12;
}
