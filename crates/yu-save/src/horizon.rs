use yu_nx::bindings::AccountServiceType;
use yu_nx::bindings::AccountUid;
use yu_nx::bindings::FsSaveDataAttribute;
use yu_nx::bindings::FsSaveDataCreationInfo;
use yu_nx::bindings::FsSaveDataMetaInfo;
use yu_nx::bindings::FsSaveDataMetaType;
use yu_nx::bindings::FsSaveDataSpaceId;
use yu_nx::bindings::FsSaveDataType;
use yu_nx::bindings::accountExit;
use yu_nx::bindings::accountGetPreselectedUser;
use yu_nx::bindings::accountInitialize;
use yu_nx::bindings::accountTrySelectUserWithoutInteraction;
use yu_nx::bindings::fsCreateSaveDataFileSystem;
use yu_nx::bindings::fsdevCommitDevice;
use yu_nx::bindings::fsdevMountSaveData;
use yu_nx::bindings::fsdevUnmountDevice;

const DEVICE: &core::ffi::CStr = c"save";
const TITLE_ID: u64 = 0x05e0f0a100000000;
const SAVE_DATA_SIZE: i64 = 0x3e0_0000;
const SAVE_DATA_JOURNAL_SIZE: i64 = 0x18_0000;
const SAVE_DATA_BLOCK_SIZE: u64 = 0x4000;
const SAVE_DATA_META_SIZE: u32 = 0x40060;

static SAVE_MOUNTED: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

pub struct SystemSave;

impl SystemSave {
    pub fn mount() -> Result<Self, u32> {
        // SAFETY: accountInitialize is a process-global libnx account service init paired with accountExit below.
        let result = unsafe { accountInitialize(AccountServiceType::AccountServiceType_Application) };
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
            save_data_type: FsSaveDataType::FsSaveDataType_Account as u8,
            ..Default::default()
        };
        let creation = FsSaveDataCreationInfo {
            save_data_size: SAVE_DATA_SIZE,
            journal_size: SAVE_DATA_JOURNAL_SIZE,
            available_size: SAVE_DATA_BLOCK_SIZE,
            owner_id: TITLE_ID,
            save_data_space_id: FsSaveDataSpaceId::FsSaveDataSpaceId_User as u8,
            ..Default::default()
        };
        let meta = FsSaveDataMetaInfo {
            size: SAVE_DATA_META_SIZE,
            type_: FsSaveDataMetaType::FsSaveDataMetaType_Thumbnail as u8,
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
