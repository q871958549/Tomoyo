//! Zero-dependency dynamic loader & C ABI wrapper for `onnxruntime.dll` / `libonnxruntime.so` (ORT API v17).

use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::path::Path;
use std::ptr::{null, null_mut};
use std::sync::{Mutex, OnceLock};
#[cfg(windows)]
use windows::core::{PCSTR, PCWSTR};
#[cfg(windows)]
use windows::Win32::Foundation::FreeLibrary;
#[cfg(windows)]
use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LoadLibraryExW, LOAD_WITH_ALTERED_SEARCH_PATH,
};

#[cfg(windows)]
type OrtChar = u16;
#[cfg(not(windows))]
type OrtChar = c_char;

#[repr(C)]
struct OrtApiBase {
    get_api: unsafe extern "system" fn(version: u32) -> *const *const c_void,
    _get_version_string: unsafe extern "system" fn() -> *const c_char,
}

type FnGetApiBase = unsafe extern "system" fn() -> *const OrtApiBase;
type FnGetErrorMessage = unsafe extern "system" fn(*const c_void) -> *const c_char;
type FnReleaseThing = unsafe extern "system" fn(*mut c_void);
type FnCreateEnv = unsafe extern "system" fn(i32, *const c_char, *mut *mut c_void) -> *mut c_void;
type FnCreateSession =
    unsafe extern "system" fn(*const c_void, *const OrtChar, *const c_void, *mut *mut c_void) -> *mut c_void;
type FnRun = unsafe extern "system" fn(
    *mut c_void,
    *const c_void,
    *const *const c_char,
    *const *const c_void,
    usize,
    *const *const c_char,
    usize,
    *mut *mut c_void,
) -> *mut c_void;
type FnCreateOut = unsafe extern "system" fn(*mut *mut c_void) -> *mut c_void;
type FnOptInt = unsafe extern "system" fn(*mut c_void, c_int) -> *mut c_void;
type FnSessionGetName =
    unsafe extern "system" fn(*const c_void, usize, *mut c_void, *mut *mut c_char) -> *mut c_void;
type FnCreateTensorData = unsafe extern "system" fn(
    *const c_void,
    *mut c_void,
    usize,
    *const i64,
    usize,
    i32,
    *mut *mut c_void,
) -> *mut c_void;
type FnGetTensorMutableData =
    unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> *mut c_void;
type FnGetTensorTypeAndShape =
    unsafe extern "system" fn(*const c_void, *mut *mut c_void) -> *mut c_void;
type FnGetDimensionsCount =
    unsafe extern "system" fn(*const c_void, *mut usize) -> *mut c_void;
type FnGetDimensions =
    unsafe extern "system" fn(*const c_void, *mut i64, usize) -> *mut c_void;
type FnCreateCpuMemInfo = unsafe extern "system" fn(i32, i32, *mut *mut c_void) -> *mut c_void;
type FnAllocatorFree = unsafe extern "system" fn(*mut c_void, *mut c_void) -> *mut c_void;

struct OrtEnvHolder {
    _hmod: usize,
    vtable: *const *const c_void,
    env: *mut c_void,
    mem_info: *mut c_void,
    allocator: *mut c_void,
}

// Raw ORT pointers are only accessed behind `ORT_SINGLETON` mutexes on worker threads.
unsafe impl Send for OrtEnvHolder {}
unsafe impl Sync for OrtEnvHolder {}

pub struct OrtSessionHandle {
    session: *mut c_void,
    in_name: CString,
    out_name: CString,
}

unsafe impl Send for OrtSessionHandle {}
unsafe impl Sync for OrtSessionHandle {}

static ORT_ENV: OnceLock<Result<OrtEnvHolder, String>> = OnceLock::new();
static ORT_RUN_LOCK: Mutex<()> = Mutex::new(());

unsafe fn slot<T: Copy>(vt: *const *const c_void, idx: usize) -> T {
    let ptr = unsafe { *vt.add(idx) };
    unsafe { std::mem::transmute_copy(&ptr) }
}

unsafe fn check_status(vt: *const *const c_void, status: *mut c_void) -> Result<(), String> {
    if status.is_null() {
        return Ok(());
    }
    let get_msg: FnGetErrorMessage = unsafe { slot(vt, 2) };
    let rel: FnReleaseThing = unsafe { slot(vt, 93) };
    let cmsg = unsafe { get_msg(status) };
    let msg = if cmsg.is_null() {
        "Unknown ONNX Runtime error".to_string()
    } else {
        unsafe { CStr::from_ptr(cmsg) }.to_string_lossy().into_owned()
    };
    unsafe { rel(status) };
    Err(msg)
}

#[cfg(windows)]
fn to_wide_null(p: &Path) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    p.as_os_str().encode_wide().chain(std::iter::once(0)).collect()
}

#[cfg(windows)]
fn load_ort_api_base(dll_path: &Path) -> Result<(usize, *const OrtApiBase), String> {
    let wide = to_wide_null(dll_path);
    let hmod = unsafe { LoadLibraryExW(PCWSTR(wide.as_ptr()), None, LOAD_WITH_ALTERED_SEARCH_PATH) }
        .map_err(|e| format!("加载 onnxruntime.dll 失败: {e}"))?;
    let sym = unsafe { GetProcAddress(hmod, PCSTR(c"OrtGetApiBase".as_ptr().cast())) };
    let Some(raw_fn) = sym else {
        unsafe { let _ = FreeLibrary(hmod); }
        return Err("onnxruntime.dll 缺少导出函数 OrtGetApiBase".into());
    };
    let get_base: FnGetApiBase = unsafe { std::mem::transmute(raw_fn) };
    Ok((hmod.0 as usize, unsafe { get_base() }))
}

#[cfg(not(windows))]
fn load_ort_api_base(lib_path: &Path) -> Result<(usize, *const OrtApiBase), String> {
    unsafe extern "C" {
        fn dlopen(filename: *const c_char, flags: c_int) -> *mut c_void;
        fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
        fn dlclose(handle: *mut c_void) -> c_int;
        fn dlerror() -> *const c_char;
    }
    let cpath = CString::new(lib_path.to_string_lossy().as_ref())
        .map_err(|e| format!("libonnxruntime.so 路径无效: {e}"))?;
    let handle = unsafe { dlopen(cpath.as_ptr(), 1 /* RTLD_LAZY */) };
    if handle.is_null() {
        let err = unsafe { dlerror() };
        let msg = if err.is_null() { "dlopen failed".to_string() } else { unsafe { CStr::from_ptr(err) }.to_string_lossy().into_owned() };
        return Err(format!("加载 libonnxruntime.so 失败: {msg}"));
    }
    let sym = unsafe { dlsym(handle, c"OrtGetApiBase".as_ptr()) };
    if sym.is_null() {
        unsafe { dlclose(handle); }
        return Err("libonnxruntime.so 缺少导出函数 OrtGetApiBase".into());
    }
    let get_base: FnGetApiBase = unsafe { std::mem::transmute(sym) };
    Ok((handle as usize, unsafe { get_base() }))
}

fn init_ort_env(dll_path: &Path) -> Result<OrtEnvHolder, String> {
    if !dll_path.is_file() {
        return Err(format!("未找到 ONNX Runtime 库: {}", dll_path.display()));
    }
    let (hmod, base) = load_ort_api_base(dll_path)?;
    if base.is_null() {
        return Err("OrtGetApiBase 返回空指针".into());
    }
    let vt = unsafe { ((*base).get_api)(17) };
    if vt.is_null() {
        return Err("ONNX Runtime 不支持 ORT API v17".into());
    }

    let create_env: FnCreateEnv = unsafe { slot(vt, 3) };
    let mut env = null_mut();
    unsafe { check_status(vt, create_env(3, c"tomoyo_ocr".as_ptr(), &mut env)) }?;

    let create_mem: FnCreateCpuMemInfo = unsafe { slot(vt, 69) };
    let mut mem_info = null_mut();
    unsafe { check_status(vt, create_mem(1, 0, &mut mem_info)) }?;

    let get_alloc: FnCreateOut = unsafe { slot(vt, 78) };
    let mut allocator = null_mut();
    unsafe { check_status(vt, get_alloc(&mut allocator)) }?;

    Ok(OrtEnvHolder { _hmod: hmod, vtable: vt, env, mem_info, allocator })
}

fn env_holder(dll_path: &Path) -> Result<&'static OrtEnvHolder, String> {
    let res = ORT_ENV.get_or_init(|| init_ort_env(dll_path));
    match res {
        Ok(h) => Ok(h),
        Err(e) => Err(e.clone()),
    }
}

impl OrtSessionHandle {
    pub fn load(dll_path: &Path, model_path: &Path) -> Result<Self, String> {
        if !model_path.is_file() {
            return Err(format!("未找到模型文件: {}", model_path.display()));
        }
        let h = env_holder(dll_path)?;
        let vt = h.vtable;
        let create_opts: FnCreateOut = unsafe { slot(vt, 10) };
        let set_opt_level: FnOptInt = unsafe { slot(vt, 23) };
        let set_intra: FnOptInt = unsafe { slot(vt, 24) };
        let set_inter: FnOptInt = unsafe { slot(vt, 25) };
        let rel_opts: FnReleaseThing = unsafe { slot(vt, 100) };
        let intra_threads = std::thread::available_parallelism()
            .map(|n| (n.get() / 2).clamp(2, 6) as i32)
            .unwrap_or(4);

        let mut opts = null_mut();
        unsafe { check_status(vt, create_opts(&mut opts)) }?;
        let cfg_res = unsafe {
            check_status(vt, set_opt_level(opts, 99))
                .and_then(|_| check_status(vt, set_intra(opts, intra_threads)))
                .and_then(|_| check_status(vt, set_inter(opts, 1)))
        };
        if let Err(e) = cfg_res {
            unsafe { rel_opts(opts) };
            return Err(e);
        }

        let create_sess: FnCreateSession = unsafe { slot(vt, 7) };
        #[cfg(windows)]
        let mpath_buf = to_wide_null(model_path);
        #[cfg(not(windows))]
        let mpath_buf = CString::new(model_path.to_string_lossy().as_ref())
            .map_err(|e| format!("模型路径无效: {e}"))?;
        let mut session = null_mut();
        let sres = unsafe { check_status(vt, create_sess(h.env, mpath_buf.as_ptr(), opts, &mut session)) };
        unsafe { rel_opts(opts) };
        sres?;

        let in_name = unsafe { read_io_name(vt, session, h.allocator, 36) }?;
        let out_name = unsafe { read_io_name(vt, session, h.allocator, 37) }?;
        Ok(Self { session, in_name, out_name })
    }

    pub fn run_f32(&self, dll_path: &Path, input: &[f32], shape: &[i64]) -> Result<(Vec<i64>, Vec<f32>), String> {
        let _guard = ORT_RUN_LOCK.lock().map_err(|e| e.to_string())?;
        let h = env_holder(dll_path)?;
        let vt = h.vtable;
        let create_tensor: FnCreateTensorData = unsafe { slot(vt, 49) };
        let run_fn: FnRun = unsafe { slot(vt, 9) };
        let get_shape_info: FnGetTensorTypeAndShape = unsafe { slot(vt, 65) };
        let get_dim_cnt: FnGetDimensionsCount = unsafe { slot(vt, 61) };
        let get_dims: FnGetDimensions = unsafe { slot(vt, 62) };
        let get_data: FnGetTensorMutableData = unsafe { slot(vt, 51) };
        let rel_val: FnReleaseThing = unsafe { slot(vt, 96) };
        let rel_shape: FnReleaseThing = unsafe { slot(vt, 99) };

        let mut in_val = null_mut();
        unsafe {
            check_status(
                vt,
                create_tensor(
                    h.mem_info,
                    input.as_ptr() as *mut c_void,
                    std::mem::size_of_val(input),
                    shape.as_ptr(),
                    shape.len(),
                    1,
                    &mut in_val,
                ),
            )
        }?;

        let in_names = [self.in_name.as_ptr()];
        let out_names = [self.out_name.as_ptr()];
        let in_vals = [in_val as *const c_void];
        let mut out_val = null_mut();
        let run_res = unsafe {
            check_status(vt, run_fn(self.session, null(), in_names.as_ptr(), in_vals.as_ptr(), 1, out_names.as_ptr(), 1, &mut out_val))
        };
        unsafe { rel_val(in_val) };
        if let Err(e) = run_res {
            if !out_val.is_null() { unsafe { rel_val(out_val) }; }
            return Err(e);
        }

        let mut sinfo = null_mut();
        if let Err(e) = unsafe { check_status(vt, get_shape_info(out_val, &mut sinfo)) } {
            unsafe { rel_val(out_val) };
            return Err(e);
        }
        let mut ndims = 0usize;
        let dim_res = unsafe { check_status(vt, get_dim_cnt(sinfo, &mut ndims)) }.and_then(|_| {
            let mut dims = vec![0i64; ndims];
            unsafe { check_status(vt, get_dims(sinfo, dims.as_mut_ptr(), ndims)) }.map(|_| dims)
        });
        unsafe { rel_shape(sinfo) };
        let dims = match dim_res {
            Ok(d) => d,
            Err(e) => { unsafe { rel_val(out_val) }; return Err(e); }
        };

        let mut data_ptr = null_mut();
        if let Err(e) = unsafe { check_status(vt, get_data(out_val, &mut data_ptr)) } {
            unsafe { rel_val(out_val) };
            return Err(e);
        }
        let elem_count: usize = dims.iter().map(|&d| d.max(0) as usize).product();
        let out_vec = if elem_count == 0 || data_ptr.is_null() {
            Vec::new()
        } else {
            unsafe { std::slice::from_raw_parts(data_ptr as *const f32, elem_count) }.to_vec()
        };
        unsafe { rel_val(out_val) };
        Ok((dims, out_vec))
    }
}

impl Drop for OrtSessionHandle {
    fn drop(&mut self) {
        if !self.session.is_null()
            && let Some(Ok(h)) = ORT_ENV.get()
        {
            let rel_sess: FnReleaseThing = unsafe { slot(h.vtable, 95) };
            unsafe { rel_sess(self.session) };
        }
    }
}

unsafe fn read_io_name(vt: *const *const c_void, sess: *const c_void, alloc: *mut c_void, slot_idx: usize) -> Result<CString, String> {
    let get_name: FnSessionGetName = unsafe { slot(vt, slot_idx) };
    let free_fn: FnAllocatorFree = unsafe { slot(vt, 76) };
    let mut ptr = null_mut();
    unsafe { check_status(vt, get_name(sess, 0, alloc, &mut ptr)) }?;
    if ptr.is_null() {
        return Err("ONNX 模型张量名称为空".into());
    }
    let name = unsafe { CStr::from_ptr(ptr) }.to_owned();
    unsafe { check_status(vt, free_fn(alloc, ptr.cast())) }?;
    Ok(name)
}
