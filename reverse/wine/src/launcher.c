#include "worker.h"
#include <tlhelp32.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static uint32_t read_remote_u32(HANDLE hp, uint32_t addr) {
    uint32_t v = 0;
    SIZE_T n = 0;
    ReadProcessMemory(hp, (LPCVOID)(uintptr_t)addr, &v, 4, &n);
    return v;
}

static void apply_dr_to_thread(DWORD tid, const uint32_t bps[4]) {
    HANDLE ht = OpenThread(THREAD_ALL_ACCESS, FALSE, tid);
    if (!ht) return;
    CONTEXT c;
    memset(&c, 0, sizeof(c));
    c.ContextFlags = CONTEXT_DEBUG_REGISTERS;
    if (GetThreadContext(ht, &c)) {
        c.Dr0 = bps[0]; c.Dr1 = bps[1]; c.Dr2 = bps[2]; c.Dr3 = bps[3];
        c.Dr6 = 0;
        c.Dr7 = 0x00000055U;
        SetThreadContext(ht, &c);
    }
    CloseHandle(ht);
}

static int run_w1(const char *exe_win, const char *dll_win, const char *in_win, const char *out_win, const char *out_host, int is_game, int timeout_ms) {
    SetEnvironmentVariableA("YURIS_WORKER_INPUT", in_win);
    SetEnvironmentVariableA("YURIS_WORKER_OUTPUT", out_win);
    char gbuf[16]; sprintf(gbuf, "%d", is_game);
    SetEnvironmentVariableA("YURIS_WORKER_GAME", gbuf);
    SetEnvironmentVariableA("YURIS_WORKER_SUSPEND_MAIN", "0");
    SetEnvironmentVariableA("YURIS_WORKER_MODE", "1");

    STARTUPINFOA si;
    PROCESS_INFORMATION pi;
    memset(&si, 0, sizeof(si)); si.cb = sizeof(si);
    memset(&pi, 0, sizeof(pi));
    if (!CreateProcessA(exe_win, NULL, NULL, NULL, FALSE, CREATE_SUSPENDED, NULL, NULL, &si, &pi)) {
        fprintf(stderr, "CreateProcessA failed err=%lu\n", GetLastError());
        return 2;
    }
    SIZE_T dlen = strlen(dll_win) + 1;
    LPVOID rpath = VirtualAllocEx(pi.hProcess, NULL, dlen, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE);
    WriteProcessMemory(pi.hProcess, rpath, dll_win, dlen, NULL);
    LPTHREAD_START_ROUTINE ll = (LPTHREAD_START_ROUTINE)GetProcAddress(GetModuleHandleA("kernel32.dll"), "LoadLibraryA");
    HANDLE rt = CreateRemoteThread(pi.hProcess, NULL, 0, ll, rpath, 0, NULL);
    if (!rt) {
        fprintf(stderr, "CreateRemoteThread failed err=%lu\n", GetLastError());
        TerminateProcess(pi.hProcess, 1);
        return 3;
    }
    CloseHandle(rt);
    uint32_t waited = 0;
    int found_end = 0;
    int exited = 0;
    while (waited < (uint32_t)timeout_ms) {
        if (WaitForSingleObject(pi.hProcess, 50) == WAIT_OBJECT_0) { exited = 1; break; }
        waited += 50;
        HANDLE hf = CreateFileA(out_win, GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE, NULL, OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, NULL);
        if (hf != INVALID_HANDLE_VALUE) {
            DWORD fsz = GetFileSize(hf, NULL);
            if (fsz > 0 && fsz < 64 * 1024 * 1024) {
                char *buf = (char *)malloc(fsz + 1);
                DWORD rd = 0;
                if (ReadFile(hf, buf, fsz, &rd, NULL) && rd > 10) {
                    buf[rd] = 0;
                    if (strstr(buf, "\nEND completed_cases=")) {
                        char *endp = strstr(buf, "\nEND completed_cases=");
                        char numbuf[32];
                        strncpy(numbuf, endp + 1, sizeof(numbuf) - 1);
                        numbuf[sizeof(numbuf) - 1] = 0;
                        printf("W1_PROGRESS %s", numbuf);
                        fflush(stdout);
                        found_end = 1;
                    }
                }
                free(buf);
            }
            CloseHandle(hf);
        }
        if (found_end) break;
    }
    Sleep(100);
    DWORD ec = 0;
    GetExitCodeProcess(pi.hProcess, &ec);
    printf("W1_LAUNCHER pid=%lu waited_ms=%u found_end=%d process_exited=%d exit_code=%lu timeout_ms=%d\n", (unsigned long)pi.dwProcessId, waited, found_end, exited, (unsigned long)ec, timeout_ms);
    fflush(stdout);
    TerminateProcess(pi.hProcess, found_end ? 0 : 2);
    if (found_end) WaitForSingleObject(pi.hProcess, 2000);
    CloseHandle(pi.hThread);
    CloseHandle(pi.hProcess);
    (void)out_host;
    return found_end ? 0 : 4;
}

static int run_w2(const char *exe_win, const char *dll_win, const char *in_win, const char *out_win, const char *out_host, const char *bp_spec, int is_game, int timeout_ms) {
    HANDLE map = CreateFileMappingA(INVALID_HANDLE_VALUE, NULL, PAGE_READWRITE, 0, 4096, MAP_NAME);
    if (!map) { fprintf(stderr, "CreateFileMapping failed err=%lu\n", GetLastError()); return 2; }
    ControlBlock *cb = (ControlBlock *)MapViewOfFile(map, FILE_MAP_ALL_ACCESS, 0, 0, sizeof(ControlBlock));
    cb->state = CB_INIT;
    cb->mode = 2;
    cb->worker_tid = 0;

    uint32_t bps[4] = {0, 0, 0, 0};
    if (bp_spec && *bp_spec) {
        char tmp[512];
        strncpy(tmp, bp_spec, sizeof(tmp) - 1); tmp[sizeof(tmp) - 1] = 0;
        int i = 0;
        char *tok = strtok(tmp, ",");
        while (tok && i < 4) {
            bps[i++] = (uint32_t)strtoul(tok, NULL, 16);
            tok = strtok(NULL, ",");
        }
    }

    STARTUPINFOA si;
    PROCESS_INFORMATION pi;
    memset(&si, 0, sizeof(si)); si.cb = sizeof(si);
    memset(&pi, 0, sizeof(pi));
    char cmd[1024];
    snprintf(cmd, sizeof(cmd), "\"%s\"", exe_win);

    SetEnvironmentVariableA("YURIS_WORKER_INPUT", in_win);
    SetEnvironmentVariableA("YURIS_WORKER_OUTPUT", out_win);
    char gbuf[16]; sprintf(gbuf, "%d", is_game);
    SetEnvironmentVariableA("YURIS_WORKER_GAME", gbuf);
    SetEnvironmentVariableA("YURIS_WORKER_SUSPEND_MAIN", "0");
    SetEnvironmentVariableA("YURIS_WORKER_MODE", "2");

    if (!CreateProcessA(exe_win, cmd, NULL, NULL, FALSE, DEBUG_ONLY_THIS_PROCESS, NULL, NULL, &si, &pi)) {
        fprintf(stderr, "CreateProcessA debug failed err=%lu\n", GetLastError());
        CloseHandle(map);
        return 3;
    }
    DebugSetProcessKillOnExit(TRUE);

    HANDLE logf = CreateFileA(out_host, GENERIC_WRITE, FILE_SHARE_READ, NULL, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, NULL);
    char lbuf[1024];

    int done = 0, exited = 0, injected = 0;
    uint32_t bp_hits[4] = {0, 0, 0, 0};
    uint32_t step_events = 0, int3_events = 0, other_ex = 0;
    uint32_t elapsed_ms = 0;
    uint32_t start_tick = GetTickCount();
    int dumped_done = 0;

    DEBUG_EVENT de;
    while (!done) {
        DWORD now = GetTickCount();
        elapsed_ms = now - start_tick;
        if (elapsed_ms > (uint32_t)timeout_ms) {
            int n = sprintf(lbuf, "TIMEOUT elapsed_ms=%u\r\n", elapsed_ms);
            if (logf != INVALID_HANDLE_VALUE) { DWORD wr; WriteFile(logf, lbuf, n, &wr, NULL); }
            break;
        }
        if (!WaitForDebugEvent(&de, 10)) {
            if (cb->state == CB_READY_FOR_BPS && injected) {
                HANDLE snap = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0);
                if (snap != INVALID_HANDLE_VALUE) {
                    THREADENTRY32 te; memset(&te, 0, sizeof(te)); te.dwSize = sizeof(te);
                    if (Thread32First(snap, &te)) {
                        do {
                            if (te.th32OwnerProcessID == pi.dwProcessId) apply_dr_to_thread(te.th32ThreadID, bps);
                        } while (Thread32Next(snap, &te));
                    }
                    CloseHandle(snap);
                }
                cb->state = CB_GO;
            } else if (cb->state == CB_ALL_DONE && injected) {
                Sleep(100);
                int n = sprintf(lbuf, "SUMMARY bp0=%u bp1=%u bp2=%u bp3=%u step_events=%u int3=%u other_ex=%u worker_state=%u elapsed_ms=%u exited=%u\r\n",
                    bp_hits[0], bp_hits[1], bp_hits[2], bp_hits[3], step_events, int3_events, other_ex, (unsigned int)cb->state, elapsed_ms, exited);
                if (logf != INVALID_HANDLE_VALUE) {
                    DWORD wr; WriteFile(logf, lbuf, n, &wr, NULL);
                    n = sprintf(lbuf, "DONE_DETECTED\r\n");
                    WriteFile(logf, lbuf, n, &wr, NULL);
                    FlushFileBuffers(logf);
                    CloseHandle(logf); logf = INVALID_HANDLE_VALUE;
                }
                TerminateProcess(pi.hProcess, 0);
                done = 1;
            }
            continue;
        }
        DWORD cont = DBG_CONTINUE;
        if (de.dwDebugEventCode == CREATE_PROCESS_DEBUG_EVENT) {
            SIZE_T len = strlen(dll_win) + 1;
            LPVOID rp = VirtualAllocEx(pi.hProcess, NULL, len, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE);
            WriteProcessMemory(pi.hProcess, rp, dll_win, len, NULL);
            LPTHREAD_START_ROUTINE ll = (LPTHREAD_START_ROUTINE)GetProcAddress(GetModuleHandleA("kernel32.dll"), "LoadLibraryA");
            HANDLE rt = CreateRemoteThread(pi.hProcess, NULL, 0, ll, rp, 0, NULL);
            if (rt) { injected = 1; CloseHandle(rt); }
            int n = sprintf(lbuf, "CREATE_PROCESS_DEBUG_EVENT base=%p\r\n", de.u.CreateProcessInfo.lpBaseOfImage);
            if (logf != INVALID_HANDLE_VALUE) { DWORD wr; WriteFile(logf, lbuf, n, &wr, NULL); }
        } else if (de.dwDebugEventCode == CREATE_THREAD_DEBUG_EVENT) {
            apply_dr_to_thread(de.dwThreadId, bps);
        } else if (de.dwDebugEventCode == EXCEPTION_DEBUG_EVENT) {
            uint32_t code = (uint32_t)de.u.Exception.ExceptionRecord.ExceptionCode;
            if (code == 0x80000004U) {
                step_events++;
                HANDLE ht = OpenThread(THREAD_ALL_ACCESS, FALSE, de.dwThreadId);
                if (ht) {
                    CONTEXT c;
                    memset(&c, 0, sizeof(c));
                    c.ContextFlags = CONTEXT_ALL;
                    if (GetThreadContext(ht, &c)) {
                        uint32_t m = c.Dr6 & 0x0fU;
                        uint32_t idx = 0;
                        for (uint32_t k = 0; k < 4; k++) if (m & (1U << k)) { idx = k; break; }
                        if (m) {
                            bp_hits[idx]++;
                            if (bp_hits[idx] <= 4) {
                                int n = sprintf(lbuf, "HW_BP slot=%u addr=%x eip=%x tid=%lu esp=%x ret=%x arg0=%x arg1=%x arg2=%x eax=%x edx=%x hit=%u\r\n",
                                    idx, bps[idx], (unsigned int)c.Eip, (unsigned long)de.dwThreadId, (unsigned int)c.Esp,
                                    read_remote_u32(pi.hProcess, (uint32_t)c.Esp),
                                    read_remote_u32(pi.hProcess, (uint32_t)c.Esp + 4),
                                    read_remote_u32(pi.hProcess, (uint32_t)c.Esp + 8),
                                    read_remote_u32(pi.hProcess, (uint32_t)c.Esp + 12),
                                    (unsigned int)c.Eax, (unsigned int)c.Edx, bp_hits[idx]);
                                if (logf != INVALID_HANDLE_VALUE) { DWORD wr; WriteFile(logf, lbuf, n, &wr, NULL); }
                            }
                        }
                        c.EFlags |= 0x10000U;
                        c.Dr6 = 0;
                        SetThreadContext(ht, &c);
                    }
                    CloseHandle(ht);
                }
            } else if (code == 0x80000003U) {
                int3_events++;
                cont = DBG_CONTINUE;
            } else if (code == 0x406D1388U) {
                cont = DBG_CONTINUE;
            } else {
                other_ex++;
                HANDLE ht = OpenThread(THREAD_ALL_ACCESS, FALSE, de.dwThreadId);
                uint32_t eip = 0, faddr = 0;
                uint32_t exc_info0 = 0;
                if (ht) {
                    CONTEXT c; memset(&c, 0, sizeof(c)); c.ContextFlags = CONTEXT_ALL;
                    if (GetThreadContext(ht, &c)) eip = (uint32_t)c.Eip;
                    CloseHandle(ht);
                }
                exc_info0 = (uint32_t)de.u.Exception.ExceptionRecord.ExceptionInformation[1];
                faddr = exc_info0;
                if (other_ex <= 40) {
                    int n = sprintf(lbuf, "EXC_OTHER code=%x eip=%x fault_addr=%x first=%u count=%u\r\n", code, eip, faddr, (unsigned)de.u.Exception.dwFirstChance, other_ex);
                    if (logf != INVALID_HANDLE_VALUE) { DWORD wr; WriteFile(logf, lbuf, n, &wr, NULL); }
                    uint32_t esp_v = 0;
                    if (ht) CloseHandle(ht);
                    ht = OpenThread(THREAD_ALL_ACCESS, FALSE, de.dwThreadId);
                    if (ht) {
                        CONTEXT c2; memset(&c2, 0, sizeof(c2)); c2.ContextFlags = CONTEXT_INTEGER | CONTEXT_CONTROL;
                        if (GetThreadContext(ht, &c2)) esp_v = (uint32_t)c2.Esp;
                        CloseHandle(ht);
                    }
                    if (esp_v && logf != INVALID_HANDLE_VALUE) {
                        char stkline[900]; int k = 0;
                        k += sprintf(stkline + k, "STACK_TEXT:");
                        for (uint32_t off = 0; off < 0x200 && k < 800; off += 4) {
                            uint32_t sv = read_remote_u32(pi.hProcess, esp_v + off);
                            if ((sv >= 0x401000 && sv < 0x570000) || (sv >= 0x660000 && sv < 0x670000)) {
                                k += sprintf(stkline + k, " +%x:%x", off, sv);
                            }
                        }
                        k += sprintf(stkline + k, "\r\n");
                        DWORD wr; WriteFile(logf, stkline, k, &wr, NULL);
                    }
                }
                cont = DBG_EXCEPTION_NOT_HANDLED;
            }
        } else if (de.dwDebugEventCode == EXIT_PROCESS_DEBUG_EVENT) {
            exited = 1;
            int n = sprintf(lbuf, "EXIT_PROCESS code=%lu\r\n", (unsigned long)de.u.ExitProcess.dwExitCode);
            if (logf != INVALID_HANDLE_VALUE) { DWORD wr; WriteFile(logf, lbuf, n, &wr, NULL); }
            done = 1;
        }
        ContinueDebugEvent(de.dwProcessId, de.dwThreadId, cont);
        if (cb->state == CB_ALL_DONE && !exited) {
            DWORD w = WaitForSingleObject(pi.hProcess, 500);
            if (w == WAIT_OBJECT_0 || dumped_done) {
                TerminateProcess(pi.hProcess, 0);
                done = 1;
            }
        }
    }

    int n = sprintf(lbuf, "SUMMARY bp0=%u bp1=%u bp2=%u bp3=%u step_events=%u int3=%u other_ex=%u worker_state=%u elapsed_ms=%u exited=%u\r\n",
        bp_hits[0], bp_hits[1], bp_hits[2], bp_hits[3], step_events, int3_events, other_ex, (unsigned int)cb->state, elapsed_ms, exited);
    if (logf != INVALID_HANDLE_VALUE) {
        DWORD wr; WriteFile(logf, lbuf, n, &wr, NULL);
        FlushFileBuffers(logf);
        CloseHandle(logf);
        logf = INVALID_HANDLE_VALUE;
    }
    printf("W2_LAUNCHER bp_hits=%u,%u,%u,%u step_events=%u worker_state=%u elapsed_ms=%u\r\n",
        bp_hits[0], bp_hits[1], bp_hits[2], bp_hits[3], step_events, (unsigned int)cb->state, elapsed_ms);
    fflush(stdout);
    TerminateProcess(pi.hProcess, 0);
    CloseHandle(pi.hProcess);
    CloseHandle(pi.hThread);
    UnmapViewOfFile(cb);
    CloseHandle(map);
    return 0;
}


static void apply_dr_all_threads(DWORD pid, const uint32_t bps[4]) {
    HANDLE snap = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0);
    if (snap == INVALID_HANDLE_VALUE) return;
    THREADENTRY32 te; memset(&te, 0, sizeof(te)); te.dwSize = sizeof(te);
    if (Thread32First(snap, &te)) {
        do {
            if (te.th32OwnerProcessID == pid) apply_dr_to_thread(te.th32ThreadID, bps);
        } while (Thread32Next(snap, &te));
    }
    CloseHandle(snap);
}

typedef struct {
    char text[512];
    int count;
} ChildTextBuf;

static BOOL CALLBACK collect_child_cb(HWND h, LPARAM lp) {
    ChildTextBuf *cb = (ChildTextBuf *)lp;
    char cls[64] = {0}, txt[512] = {0};
    GetClassNameA(h, cls, sizeof(cls) - 1);
    if (!strcmp(cls, "Edit") || !strcmp(cls, "Static") || !strcmp(cls, "Button")) {
        GetWindowTextA(h, txt, sizeof(txt) - 1);
        int id = GetDlgCtrlID(h);
        size_t cur = strlen(cb->text);
        if (cur + 64 < sizeof(cb->text) - 1) {
            snprintf(cb->text + cur, sizeof(cb->text) - cur - 1, "%sid%d.%s.len%d",
                cb->count ? "+" : "", id, cls, (int)strlen(txt));
            cb->count++;
        }
    }
    return TRUE;
}

static BOOL CALLBACK collect_top_cb(HWND hwnd, LPARAM lp) {
    struct TopCtx { DWORD pid; char buf[2048]; int visible_count; } *ctx = (void *)lp;
    DWORD pid = 0;
    GetWindowThreadProcessId(hwnd, &pid);
    if (pid != ctx->pid || !IsWindowVisible(hwnd)) return TRUE;
    char cls[64] = {0};
    GetClassNameA(hwnd, cls, sizeof(cls) - 1);
    size_t cur = strlen(ctx->buf);
    if (cur < sizeof(ctx->buf) - 256) {
        snprintf(ctx->buf + cur, sizeof(ctx->buf) - cur - 1, "%s(cls=%s", ctx->visible_count ? "|" : "", cls);
        if (!strcmp(cls, "#32770")) {
            ChildTextBuf cbuf; memset(&cbuf, 0, sizeof(cbuf));
            EnumChildWindows(hwnd, collect_child_cb, (LPARAM)&cbuf);
            strncat(ctx->buf, " ", sizeof(ctx->buf) - strlen(ctx->buf) - 1);
            strncat(ctx->buf, cbuf.text, sizeof(ctx->buf) - strlen(ctx->buf) - 1);
        }
        strncat(ctx->buf, ")", sizeof(ctx->buf) - strlen(ctx->buf) - 1);
    }
    ctx->visible_count++;
    return TRUE;
}

static BOOL CALLBACK close_pid_cb(HWND hwnd, LPARAM lp) {
    struct CloseCtx { DWORD pid; int closed; } *cc = (void *)lp;
    DWORD p2 = 0;
    GetWindowThreadProcessId(hwnd, &p2);
    if (p2 == cc->pid && IsWindowVisible(hwnd)) {
        char cls[64] = {0};
        GetClassNameA(hwnd, cls, sizeof(cls) - 1);
        if (!strcmp(cls, "#32770")) {
            PostMessageA(hwnd, WM_COMMAND, 0x40a, 0);
            cc->closed++;
        }
    }
    return TRUE;
}

static int close_pid_dialogs(DWORD pid) {
    struct CloseCtx { DWORD pid; int closed; } cc = {pid, 0};
    EnumWindows(close_pid_cb, (LPARAM)&cc);
    return cc.closed;
}

static int run_observe(const char *exe_win, const char *cwd_win, const char *log_host, const char *bp_spec, const char *watch_spec, int timeout_ms, int auto_close_ms) {
    uint32_t bps[4] = {0, 0, 0, 0};
    if (bp_spec && *bp_spec) {
        char tmp[512];
        strncpy(tmp, bp_spec, sizeof(tmp) - 1); tmp[sizeof(tmp) - 1] = 0;
        int i = 0; char *tok = strtok(tmp, ",");
        while (tok && i < 4) { bps[i++] = (uint32_t)strtoul(tok, NULL, 16); tok = strtok(NULL, ","); }
    }
    uint32_t watch[8] = {0};
    int nwatch = 0;
    if (watch_spec && *watch_spec) {
        char tmp[512];
        strncpy(tmp, watch_spec, sizeof(tmp) - 1); tmp[sizeof(tmp) - 1] = 0;
        char *tok = strtok(tmp, ",");
        while (tok && nwatch < 8) { watch[nwatch++] = (uint32_t)strtoul(tok, NULL, 16); tok = strtok(NULL, ","); }
    }

    STARTUPINFOA si; PROCESS_INFORMATION pi;
    memset(&si, 0, sizeof(si)); si.cb = sizeof(si);
    memset(&pi, 0, sizeof(pi));
    char cmd[1024];
    snprintf(cmd, sizeof(cmd), "\"%s\"", exe_win);
    if (!CreateProcessA(exe_win, cmd, NULL, NULL, FALSE, DEBUG_ONLY_THIS_PROCESS, NULL, cwd_win, &si, &pi)) {
        fprintf(stderr, "observe CreateProcessA failed err=%lu\n", GetLastError());
        return 3;
    }
    DebugSetProcessKillOnExit(TRUE);
    HANDLE logf = CreateFileA(log_host, GENERIC_WRITE, FILE_SHARE_READ | FILE_SHARE_WRITE, NULL, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, NULL);

    uint32_t hits[4] = {0, 0, 0, 0};
    uint32_t close_calls = 0;
    uint32_t elapsed = 0;
    DWORD t0 = GetTickCount(), last_snap = 0, last_close = 0;
    int exited = 0, done = 0;
    DWORD exit_code = 0;
    DEBUG_EVENT de;
    char lbuf[2560];

    while (!done) {
        elapsed = GetTickCount() - t0;
        if (elapsed > (uint32_t)timeout_ms) break;
        BOOL got = WaitForDebugEvent(&de, 50);
        if (!got) {
            DWORD now = GetTickCount();
            if (auto_close_ms >= 0 && elapsed >= (uint32_t)auto_close_ms && now - last_close >= 150) {
                int nc = close_pid_dialogs(pi.dwProcessId);
                if (nc > 0) close_calls += (uint32_t)nc;
                last_close = now;
            }
            if (now - last_snap >= 2000 || last_snap == 0) {
                last_snap = now;
                struct TopCtx { DWORD pid; char buf[2048]; int visible_count; } ctx;
                memset(&ctx, 0, sizeof(ctx)); ctx.pid = pi.dwProcessId;
                EnumWindows(collect_top_cb, (LPARAM)&ctx);
                char wbuf[160]; int wk = 0;
                for (int i = 0; i < nwatch; i++) {
                    wk += snprintf(wbuf + wk, sizeof(wbuf) - wk, " w%d=%08x", i, read_remote_u32(pi.hProcess, watch[i]));
                }
                if (logf != INVALID_HANDLE_VALUE) {
                    int n = sprintf(lbuf, "OBS_SNAP elapsed_ms=%u alive=%d vis_win=%d close_calls=%u%s wins=[%s]\r\n",
                        elapsed, WaitForSingleObject(pi.hProcess, 0) != WAIT_OBJECT_0, ctx.visible_count, close_calls, wbuf, ctx.buf);
                    DWORD wr; WriteFile(logf, lbuf, n, &wr, NULL);
                }
            }
            continue;
        }
        DWORD cont = DBG_CONTINUE;
        if (de.dwDebugEventCode == CREATE_PROCESS_DEBUG_EVENT) {
            if (logf != INVALID_HANDLE_VALUE) {
                int n = sprintf(lbuf, "OBS_CREATE_PROCESS base=%p image=%p\r\n", de.u.CreateProcessInfo.lpBaseOfImage, de.u.CreateProcessInfo.lpImageName);
                DWORD wr; WriteFile(logf, lbuf, n, &wr, NULL);
            }
            apply_dr_all_threads(pi.dwProcessId, bps);
        } else if (de.dwDebugEventCode == CREATE_THREAD_DEBUG_EVENT) {
            apply_dr_to_thread(de.dwThreadId, bps);
        } else if (de.dwDebugEventCode == EXCEPTION_DEBUG_EVENT) {
            uint32_t code = (uint32_t)de.u.Exception.ExceptionRecord.ExceptionCode;
            if (code == 0x80000004U) {
                HANDLE ht = OpenThread(THREAD_ALL_ACCESS, FALSE, de.dwThreadId);
                if (ht) {
                    CONTEXT c; memset(&c, 0, sizeof(c)); c.ContextFlags = CONTEXT_ALL;
                    if (GetThreadContext(ht, &c)) {
                        uint32_t m = c.Dr6 & 0x0fU;
                        for (uint32_t k = 0; k < 4; k++) {
                            if (m & (1U << k)) {
                                hits[k]++;
                                if (hits[k] <= 24 && logf != INVALID_HANDLE_VALUE) {
                                    uint32_t ret = read_remote_u32(pi.hProcess, (uint32_t)c.Esp);
                                    uint32_t a0 = read_remote_u32(pi.hProcess, (uint32_t)c.Esp + 4);
                                    uint32_t a1 = read_remote_u32(pi.hProcess, (uint32_t)c.Esp + 8);
                                    int n = sprintf(lbuf, "OBS_BP slot=%u eip=%x tid=%lu ret=%x arg0=%x arg1=%x eax=%x edx=%x hit=%u elapsed_ms=%u\r\n",
                                        k, (unsigned)c.Eip, (unsigned long)de.dwThreadId, ret, a0, a1, (unsigned)c.Eax, (unsigned)c.Edx, hits[k], elapsed);
                                    DWORD wr; WriteFile(logf, lbuf, n, &wr, NULL);
                                }
                                break;
                            }
                        }
                        c.EFlags |= 0x10000U;
                        c.Dr6 = 0;
                        SetThreadContext(ht, &c);
                    }
                    CloseHandle(ht);
                }
            } else if (code == 0x80000003U || code == 0x406D1388U) {
                cont = DBG_CONTINUE;
            } else {
                if (logf != INVALID_HANDLE_VALUE) {
                    uint32_t faddr = (uint32_t)de.u.Exception.ExceptionRecord.ExceptionInformation[1];
                    int n = sprintf(lbuf, "OBS_EXC code=%x first=%u tid=%lu fault=%x\r\n", code, (unsigned)de.u.Exception.dwFirstChance, (unsigned long)de.dwThreadId, faddr);
                    DWORD wr; WriteFile(logf, lbuf, n, &wr, NULL);
                }
                cont = DBG_EXCEPTION_NOT_HANDLED;
            }
        } else if (de.dwDebugEventCode == EXIT_PROCESS_DEBUG_EVENT) {
            exited = 1;
            exit_code = de.u.ExitProcess.dwExitCode;
            done = 1;
        }
        ContinueDebugEvent(de.dwProcessId, de.dwThreadId, cont);
    }

    char wbuf[160]; int wk = 0;
    for (int i = 0; i < nwatch; i++) {
        wk += snprintf(wbuf + wk, sizeof(wbuf) - wk, " w%d=%08x", i, read_remote_u32(pi.hProcess, watch[i]));
    }
    if (logf != INVALID_HANDLE_VALUE) {
        int n = sprintf(lbuf, "OBS_SUMMARY bp0=%u bp1=%u bp2=%u bp3=%u close_calls=%u exited=%d exit_code=%lu elapsed_ms=%u%s\r\n",
            hits[0], hits[1], hits[2], hits[3], close_calls, exited, (unsigned long)exit_code, elapsed, wbuf);
        DWORD wr; WriteFile(logf, lbuf, n, &wr, NULL);
        FlushFileBuffers(logf);
        CloseHandle(logf);
    }
    TerminateProcess(pi.hProcess, 0);
    WaitForSingleObject(pi.hProcess, 2000);
    CloseHandle(pi.hThread);
    CloseHandle(pi.hProcess);
    return 0;
}

static void to_win_path(const char *in, char *out, size_t cap) {
    size_t n = strlen(in);
    if (n < cap - 3 && in[0] == '/') {
        snprintf(out, cap, "Z:%s", in);
        for (size_t i = 2; out[i]; i++) if (out[i] == '/') out[i] = '\\';
    } else {
        snprintf(out, cap, "%s", in);
    }
}

int main(int argc, char **argv) {
    const char *mode = NULL, *exe = NULL, *dll = NULL, *inp = NULL, *outp = NULL, *logf = NULL, *bp_spec = "", *cwd_arg = NULL, *watch_spec = "";
    int is_game = 0, timeout_ms = 90000, autoclose = 0, auto_close_ms = -1;
    for (int i = 1; i < argc; i++) {
        if (!strcmp(argv[i], "--mode") && i + 1 < argc) mode = argv[++i];
        else if (!strcmp(argv[i], "--exe") && i + 1 < argc) exe = argv[++i];
        else if (!strcmp(argv[i], "--dll") && i + 1 < argc) dll = argv[++i];
        else if (!strcmp(argv[i], "--input") && i + 1 < argc) inp = argv[++i];
        else if (!strcmp(argv[i], "--output") && i + 1 < argc) outp = argv[++i];
        else if (!strcmp(argv[i], "--log") && i + 1 < argc) logf = argv[++i];
        else if (!strcmp(argv[i], "--bp") && i + 1 < argc) bp_spec = argv[++i];
        else if (!strcmp(argv[i], "--cwd") && i + 1 < argc) cwd_arg = argv[++i];
        else if (!strcmp(argv[i], "--watch") && i + 1 < argc) watch_spec = argv[++i];
        else if (!strcmp(argv[i], "--game")) is_game = 1;
        else if (!strcmp(argv[i], "--autoclose")) autoclose = 1;
        else if (!strcmp(argv[i], "--auto-close-ms") && i + 1 < argc) auto_close_ms = atoi(argv[++i]);
        else if (!strcmp(argv[i], "--timeout-ms") && i + 1 < argc) timeout_ms = atoi(argv[++i]);
    }
    SetEnvironmentVariableA("YURIS_WORKER_AUTOCLOSE", autoclose ? "1" : "0");
    if (!mode || !exe) {
        fprintf(stderr, "usage: launcher --mode w1|w2|observe --exe PATH ...\n");
        return 1;
    }
    char we[MAX_PATH], wd[MAX_PATH], wi[MAX_PATH], wo[MAX_PATH], wl[MAX_PATH], wc[MAX_PATH];
    to_win_path(exe, we, MAX_PATH);
    if (mode && !strcmp(mode, "observe")) {
        if (!logf) { fprintf(stderr, "observe requires --log\n"); return 1; }
        to_win_path(logf, wl, MAX_PATH);
        if (cwd_arg) to_win_path(cwd_arg, wc, MAX_PATH); else strncpy(wc, "Z:\\", MAX_PATH - 1);
        return run_observe(we, wc, logf ? wl : wl, bp_spec, watch_spec, timeout_ms, auto_close_ms);
    }
    if (!dll || !inp || !outp) {
        fprintf(stderr, "w1/w2 require --dll --input --output\n");
        return 1;
    }
    to_win_path(dll, wd, MAX_PATH);
    to_win_path(inp, wi, MAX_PATH);
    to_win_path(outp, wo, MAX_PATH);
    if (logf) to_win_path(logf, wl, MAX_PATH); else strncpy(wl, "Z:\\tmp\\w2_bp.log", MAX_PATH - 1);
    if (!strcmp(mode, "w1")) return run_w1(we, wd, wi, wo, logf ? logf : wl, is_game, timeout_ms);
    return run_w2(we, wd, wi, wo, wl, bp_spec, is_game, timeout_ms);
}
