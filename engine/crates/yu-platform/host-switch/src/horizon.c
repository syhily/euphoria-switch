#include <switch.h>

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

int yu_romfs_init(void) {
    return romfsInit();
}

void yu_romfs_exit(void) {
    romfsExit();
}

void wotlknx_release_start_screen(void) {
}

int yu_save_mount(void) {
    Result rc = accountInitialize(AccountServiceType_Application);
    if (R_FAILED(rc)) return (int)rc;
    AccountUid uid;
    rc = accountGetPreselectedUser(&uid);
    if (R_FAILED(rc) || !accountUidIsValid(&uid)) {
        rc = accountTrySelectUserWithoutInteraction(&uid, false);
    }
    accountExit();
    if (R_FAILED(rc)) return (int)rc;
    const u64 title_id = 0x05E0F0A100000000ULL;
    rc = fsdevMountSaveData("save", title_id, uid);
    if (R_SUCCEEDED(rc)) return 0;

    FsSaveDataAttribute attr = {0};
    attr.application_id = title_id;
    attr.uid = uid;
    attr.save_data_type = FsSaveDataType_Account;
    FsSaveDataCreationInfo creation = {0};
    creation.save_data_size = 16 * 1024 * 1024;
    creation.journal_size = 16 * 1024 * 1024;
    creation.available_size = 16 * 1024 * 1024;
    creation.owner_id = title_id;
    creation.save_data_space_id = FsSaveDataSpaceId_User;
    rc = fsCreateSaveDataFileSystem(&attr, &creation, NULL);
    if (R_FAILED(rc)) return (int)rc;
    return (int)fsdevMountSaveData("save", title_id, uid);
}

int yu_save_commit(void) {
    return (int)fsdevCommitDevice("save");
}

void yu_save_unmount(void) {
    fsdevCommitDevice("save");
    fsdevUnmountDevice("save");
}
