use core::ffi::c_char;

const DEVICE: &core::ffi::CStr = c"save";
const TITLE_ID: u64 = 0x05e0f0a100000000;
const SAVE_DATA_SIZE: i64 = 0x3e0_0000;
const SAVE_DATA_JOURNAL_SIZE: i64 = 0x18_0000;
const SAVE_DATA_BLOCK_SIZE: u64 = 0x4000;
const SAVE_DATA_META_SIZE: u32 = 0x40060;
const SAVE_DATA_META_TYPE_THUMBNAIL: u8 = 1;
const ACCOUNT_SERVICE_APPLICATION: u32 = 0;
const SAVE_DATA_TYPE_ACCOUNT: u8 = 1;
const SAVE_DATA_SPACE_ID_USER: u8 = 1;

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub(crate) struct AccountUid {
    pub uid: [u64; 2],
}

#[repr(C)]
#[derive(Default)]
pub(crate) struct FsSaveDataAttribute {
    pub application_id: u64,
    pub uid: AccountUid,
    pub system_save_data_id: u64,
    pub save_data_type: u8,
    pub save_data_rank: u8,
    pub save_data_index: u16,
    pub pad_x24: u32,
    pub unk_x28: u64,
    pub unk_x30: u64,
    pub unk_x38: u64,
}

// Horizon FsSaveDataCreationInfo layout: offset 0x10 is block_size (0x4000), not free space.
#[repr(C)]
#[derive(Default)]
pub(crate) struct FsSaveDataCreationInfo {
    pub save_data_size: i64,
    pub journal_size: i64,
    pub block_size: u64,
    pub owner_id: u64,
    pub flags: u32,
    pub save_data_space_id: u8,
    pub unk: u8,
    pub padding: [u8; 0x1a],
}

#[repr(C)]
#[derive(Default)]
pub(crate) struct FsSaveDataMetaInfo {
    pub size: u32,
    pub meta_type: u8,
    pub reserved: [u8; 0x0b],
}

#[link(name = "nx")]
unsafe extern "C" {
    fn accountInitialize(service_type: u32) -> u32;
    fn accountExit();
    fn accountGetPreselectedUser(uid: *mut AccountUid) -> u32;
    fn accountTrySelectUserWithoutInteraction(uid: *mut AccountUid, network_account_required: bool) -> u32;
    fn fsCreateSaveDataFileSystem(
        attribute: *const FsSaveDataAttribute,
        creation: *const FsSaveDataCreationInfo,
        meta: *const FsSaveDataMetaInfo,
    ) -> u32;
    fn fsdevCommitDevice(name: *const c_char) -> u32;
    fn fsdevMountSaveData(name: *const c_char, application_id: u64, uid: AccountUid) -> u32;
    fn fsdevUnmountDevice(name: *const c_char) -> i32;
}

static SAVE_MOUNTED: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

pub struct SystemSave;

impl SystemSave {
    pub fn mount() -> Result<Self, u32> {
        // SAFETY: accountInitialize is a process-global libnx account service init paired with accountExit below.
        let result = unsafe { accountInitialize(ACCOUNT_SERVICE_APPLICATION) };
        if result != 0 {
            return Err(result);
        }
        let mut uid = AccountUid { uid: [0; 2] };
        // SAFETY: uid is initialized stack storage and account service is initialized.
        let mut result = unsafe { accountGetPreselectedUser(&mut uid) };
        if result != 0 || uid.uid == [0; 2] {
            result = unsafe {
                // SAFETY: uid is initialized stack storage and account service is initialized.
                accountTrySelectUserWithoutInteraction(&mut uid, false)
            };
        }
        unsafe {
            // SAFETY: balances the successful accountInitialize call above.
            accountExit()
        };
        if result != 0 {
            return Err(result);
        }
        Self::open(uid)
    }

    fn open(uid: AccountUid) -> Result<Self, u32> {
        // SAFETY: DEVICE is a static NUL-terminated mount point and uid was validated by account selection.
        let result = unsafe { fsdevMountSaveData(DEVICE.as_ptr(), TITLE_ID, uid) };
        if result == 0 {
            SAVE_MOUNTED.store(true, core::sync::atomic::Ordering::Release);
            return Ok(Self);
        }
        let attribute = FsSaveDataAttribute {
            application_id: TITLE_ID,
            uid,
            save_data_type: SAVE_DATA_TYPE_ACCOUNT,
            ..Default::default()
        };
        let creation = FsSaveDataCreationInfo {
            save_data_size: SAVE_DATA_SIZE,
            journal_size: SAVE_DATA_JOURNAL_SIZE,
            block_size: SAVE_DATA_BLOCK_SIZE,
            owner_id: TITLE_ID,
            save_data_space_id: SAVE_DATA_SPACE_ID_USER,
            ..Default::default()
        };
        let meta = FsSaveDataMetaInfo {
            size: SAVE_DATA_META_SIZE,
            meta_type: SAVE_DATA_META_TYPE_THUMBNAIL,
            ..Default::default()
        };
        let create_result = unsafe {
            // SAFETY: libnx fsCreateSaveDataFileSystem dereferences meta unconditionally; all three
            // pointers must stay non-null for the duration of the call.
            fsCreateSaveDataFileSystem(&attribute, &creation, &meta)
        };
        if create_result != 0 {
            return Err(create_result);
        }
        match unsafe {
            // SAFETY: DEVICE is our static NUL-terminated mount point and creation succeeded for uid above.
            fsdevMountSaveData(DEVICE.as_ptr(), TITLE_ID, uid)
        } {
            0 => {
                SAVE_MOUNTED.store(true, core::sync::atomic::Ordering::Release);
                Ok(Self)
            }
            result => Err(result),
        }
    }

    pub fn commit(&self) -> Result<(), i32> {
        commit_save_device()
    }
}

impl Drop for SystemSave {
    fn drop(&mut self) {
        unsafe {
            // SAFETY: DEVICE is our mounted save-data mount point and Drop unmounts it once.
            fsdevCommitDevice(DEVICE.as_ptr());
            fsdevUnmountDevice(DEVICE.as_ptr());
            SAVE_MOUNTED.store(false, core::sync::atomic::Ordering::Release);
        }
    }
}

pub(crate) fn commit_save_device() -> Result<(), i32> {
    if !SAVE_MOUNTED.load(core::sync::atomic::Ordering::Acquire) {
        return Ok(());
    }
    // SAFETY: DEVICE is a static NUL-terminated mount point owned by this process.
    let result = unsafe { fsdevCommitDevice(DEVICE.as_ptr()) };
    if result == 0 { Ok(()) } else { Err(result as i32) }
}
