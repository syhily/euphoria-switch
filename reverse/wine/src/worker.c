#include "worker.h"
#include <stdlib.h>
#include <string.h>

typedef struct {
    char in_path[MAX_PATH];
    char out_path[MAX_PATH];
    int is_game;
    int suspend_main;
    HANDLE ctrl_map;
} WorkerArgs;

static WorkerArgs g_wa;

int run_case_file(const char *in_path, const char *out_path, int is_game, int suspend_main);

static DWORD WINAPI worker_main(LPVOID param) {
    (void)param;
    ControlBlock *cb = NULL;
    if (g_wa.ctrl_map) {
        cb = (ControlBlock *)MapViewOfFile(g_wa.ctrl_map, FILE_MAP_ALL_ACCESS, 0, 0, sizeof(ControlBlock));
    }
    if (cb) {
        cb->worker_tid = GetCurrentThreadId();
        cb->state = CB_READY_FOR_BPS;
    }
    if (cb && cb->mode == 2) {
        while (cb->state != CB_GO && cb->state != CB_ALL_DONE) {
            Sleep(2);
        }
    }
    int rc = run_case_file(g_wa.in_path, g_wa.out_path, g_wa.is_game, g_wa.suspend_main);
    if (cb) {
        cb->state = CB_ALL_DONE;
    }
    fflush(NULL);
    for (;;) {
        Sleep(1000);
    }
    return (DWORD)rc;
}

BOOL WINAPI DllMain(HINSTANCE hinst, DWORD reason, LPVOID res) {
    (void)hinst; (void)res;
    if (reason == DLL_PROCESS_ATTACH) {
        DisableThreadLibraryCalls(hinst);
        DWORD n1 = GetEnvironmentVariableA("YURIS_WORKER_INPUT", g_wa.in_path, MAX_PATH - 1);
        DWORD n2 = GetEnvironmentVariableA("YURIS_WORKER_OUTPUT", g_wa.out_path, MAX_PATH - 1);
        if (!n1 || !n2) return TRUE;
        g_wa.is_game = getenv("YURIS_WORKER_GAME") ? atoi(getenv("YURIS_WORKER_GAME")) : 0;
        g_wa.suspend_main = getenv("YURIS_WORKER_SUSPEND_MAIN") ? atoi(getenv("YURIS_WORKER_SUSPEND_MAIN")) : 1;
        HANDLE map = OpenFileMappingA(FILE_MAP_ALL_ACCESS, FALSE, MAP_NAME);
        g_wa.ctrl_map = map;
        if (map && getenv("YURIS_WORKER_MODE")) {
            ControlBlock *cb = (ControlBlock *)MapViewOfFile(map, FILE_MAP_ALL_ACCESS, 0, 0, sizeof(ControlBlock));
            if (cb && cb->mode == 2) {
                g_wa.ctrl_map = map;
                HANDLE h = CreateThread(NULL, 0, worker_main, NULL, 0, NULL);
                if (h) CloseHandle(h);
                return TRUE;
            }
            if (cb) UnmapViewOfFile(cb);
        }
        HANDLE h = CreateThread(NULL, 0, worker_main, NULL, 0, NULL);
        if (h) CloseHandle(h);
    }
    return TRUE;
}
