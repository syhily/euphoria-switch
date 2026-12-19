use std::ffi::CStr;
use std::sync::Mutex;
use std::sync::OnceLock;
use std::sync::mpsc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum StageKind {
    Vertex = 0,
    Fragment = 4,
    Compute = 5,
}

unsafe extern "C" {
    fn uam_create_compiler(stage: i32) -> *mut core::ffi::c_void;
    fn uam_free_compiler(compiler: *mut core::ffi::c_void);
    fn uam_compile_dksh(compiler: *mut core::ffi::c_void, glsl: *const core::ffi::c_char) -> bool;
    fn uam_get_code_size(compiler: *const core::ffi::c_void) -> usize;
    fn uam_write_code(compiler: *const core::ffi::c_void, memory: *mut core::ffi::c_void);
}

struct Compiler(*mut core::ffi::c_void);

impl Drop for Compiler {
    fn drop(&mut self) {
        unsafe { uam_free_compiler(self.0) };
    }
}

type Job = (StageKind, std::ffi::CString, mpsc::Sender<Result<Vec<u8>, String>>);

fn worker() -> &'static Mutex<mpsc::Sender<Job>> {
    static WORKER: OnceLock<Mutex<mpsc::Sender<Job>>> = OnceLock::new();
    WORKER.get_or_init(|| {
        let (tx, rx) = mpsc::channel::<Job>();
        std::thread::Builder::new()
            .name("uam".into())
            .stack_size(8 << 20)
            .spawn(move || {
                for (stage, glsl, reply) in rx {
                    let _ = reply.send(unsafe { compile_here(stage, &glsl) });
                }
            })
            .expect("uam thread");
        Mutex::new(tx)
    })
}

unsafe fn compile_here(stage: StageKind, glsl: &CStr) -> Result<Vec<u8>, String> {
    let compiler = Compiler(unsafe { uam_create_compiler(stage as i32) });
    if compiler.0.is_null() {
        return Err(String::from("uam_create_compiler failed"));
    }
    if !unsafe { uam_compile_dksh(compiler.0, glsl.as_ptr()) } {
        return Err(String::from("libuam rejected the GLSL; its diagnostics are on stderr"));
    }
    let mut dksh = vec![0u8; unsafe { uam_get_code_size(compiler.0) }];
    unsafe { uam_write_code(compiler.0, dksh.as_mut_ptr().cast()) };
    Ok(dksh)
}

pub fn compile(stage: StageKind, glsl: &str) -> Result<Vec<u8>, String> {
    let glsl = std::ffi::CString::new(glsl).map_err(|_| String::from("NUL in GLSL"))?;
    let (tx, rx) = mpsc::channel();
    worker()
        .lock()
        .unwrap()
        .send((stage, glsl, tx))
        .map_err(|_| String::from("uam thread gone"))?;
    rx.recv().map_err(|_| String::from("uam thread gone"))?
}
