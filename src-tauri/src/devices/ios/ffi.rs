//! The **only** module that talks to native libimobiledevice code.
//!
//! Everything in here is `unsafe` on purpose and wrapped in a small, safe API
//! used by `devices::ios`. The wrappers:
//! * load the library at runtime (no link-time dependency),
//! * resolve every symbol once and fail with a readable message,
//! * validate pointers returned by C before reading them,
//! * free every allocation with the matching library function,
//! * keep the loaded `Library` alive for the whole process,
//! * never expose write/delete/create operations from AFC.

use crate::errors::{AppError, AppResult};
use crate::models::{IosRuntimeStatus, StorageInfo};
use std::ffi::{CStr, CString};
use std::os::raw::{c_char, c_int, c_void};
use std::path::{Path, PathBuf};
use std::sync::Arc;

// Error codes from the public libimobiledevice headers.
pub const AFC_E_END_OF_DATA: c_int = 14;
pub const AFC_E_PERM_DENIED: c_int = 10;
pub const AFC_E_SERVICE_NOT_CONNECTED: c_int = 11;
pub const AFC_E_OBJECT_NOT_FOUND: c_int = 8;
pub const AFC_E_OBJECT_IS_DIR: c_int = 9;
pub const AFC_E_MUX_ERROR: c_int = 30;

pub const IDEVICE_E_NO_DEVICE: c_int = -3;
pub const IDEVICE_E_CONNREFUSED: c_int = -5;
pub const IDEVICE_E_TIMEOUT: c_int = -7;

type FnGetDeviceList = unsafe extern "C" fn(*mut *mut *mut c_char, *mut c_int) -> c_int;
type FnDeviceListFree = unsafe extern "C" fn(*mut *mut c_char) -> c_int;
type FnIdeviceNew = unsafe extern "C" fn(*mut *mut c_void, *const c_char) -> c_int;
type FnIdeviceFree = unsafe extern "C" fn(*mut c_void) -> c_int;
type FnAfcClientStart = unsafe extern "C" fn(*mut c_void, *mut *mut c_void, *const c_char) -> c_int;
type FnAfcClientFree = unsafe extern "C" fn(*mut c_void) -> c_int;
type FnAfcReadDirectory =
    unsafe extern "C" fn(*mut c_void, *const c_char, *mut *mut *mut c_char) -> c_int;
type FnAfcGetFileInfo =
    unsafe extern "C" fn(*mut c_void, *const c_char, *mut *mut *mut c_char) -> c_int;
type FnAfcGetDeviceInfo = unsafe extern "C" fn(*mut c_void, *mut *mut *mut c_char) -> c_int;
type FnAfcDictionaryFree = unsafe extern "C" fn(*mut *mut c_char) -> c_int;
type FnAfcFileOpen = unsafe extern "C" fn(*mut c_void, *const c_char, c_int, *mut u64) -> c_int;
type FnAfcFileRead = unsafe extern "C" fn(*mut c_void, u64, *mut c_char, u32, *mut u32) -> c_int;
type FnAfcFileClose = unsafe extern "C" fn(*mut c_void, u64) -> c_int;

type FnLockdownNew = unsafe extern "C" fn(*mut c_void, *mut *mut c_void, *const c_char) -> c_int;
type FnLockdownGetValue =
    unsafe extern "C" fn(*mut c_void, *const c_char, *const c_char, *mut *mut c_void) -> c_int;
type FnLockdownFree = unsafe extern "C" fn(*mut c_void) -> c_int;
type FnPlistGetStringPtr = unsafe extern "C" fn(*mut c_void, *mut u64) -> *const c_char;
type FnPlistFree = unsafe extern "C" fn(*mut c_void);

struct CoreFns {
    get_device_list: FnGetDeviceList,
    device_list_free: FnDeviceListFree,
    idevice_new: FnIdeviceNew,
    idevice_free: FnIdeviceFree,
    afc_client_start: FnAfcClientStart,
    afc_client_free: FnAfcClientFree,
    afc_read_directory: FnAfcReadDirectory,
    afc_get_file_info: FnAfcGetFileInfo,
    afc_get_device_info: FnAfcGetDeviceInfo,
    afc_dictionary_free: FnAfcDictionaryFree,
    afc_file_open: FnAfcFileOpen,
    afc_file_read: FnAfcFileRead,
    afc_file_close: FnAfcFileClose,
}

struct PlistFns {
    get_string_ptr: FnPlistGetStringPtr,
    free: FnPlistFree,
    lockdown_new: FnLockdownNew,
    lockdown_get_value: FnLockdownGetValue,
    lockdown_free: FnLockdownFree,
}

// `Library::get` needs a sized, Copy symbol type. Function pointers qualify.
unsafe fn symbol<T: Copy>(lib: &libloading::Library, name: &[u8]) -> Result<T, String> {
    lib.get::<T>(name)
        .map(|s| *s)
        .map_err(|e| format!("{}: {e}", String::from_utf8_lossy(name)))
}

const CORE_NAMES: &[&str] = &[
    "libimobiledevice-1.0.dll",
    "libimobiledevice-1.0-6.dll",
    "libimobiledevice.dll",
    "imobiledevice.dll",
];

const PLIST_NAMES: &[&str] = &[
    "libplist-2.0.dll",
    "libplist-2.0-4.dll",
    "libplist.dll",
    "plist.dll",
];

/// Directories searched before the normal Windows DLL search. The install
/// directory can be overridden with `PHOTOBRIDGE_LIBIMOBILEDEVICE`.
fn search_dirs() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            dirs.push(parent.to_path_buf());
            dirs.push(parent.join("libimobiledevice"));
            dirs.push(parent.join("libs"));
        }
    }
    for var in ["ProgramFiles", "ProgramFiles(x86)", "ProgramData"] {
        if let Ok(base) = std::env::var(var) {
            let base = PathBuf::from(base);
            dirs.push(base.join("libimobiledevice"));
            dirs.push(base.join("libimobiledevice").join("bin"));
            dirs.push(base.join("LibiMobileDevice"));
            dirs.push(base.join("LibiMobileDevice").join("bin"));
        }
    }
    dirs.push(PathBuf::from(r"C:\msys64\mingw64\bin"));
    dirs.push(PathBuf::from(r"C:\msys64\ucrt64\bin"));
    dirs.push(PathBuf::from(r"C:\msys64\clang64\bin"));
    dirs
}

fn env_override() -> Option<PathBuf> {
    std::env::var_os("PHOTOBRIDGE_LIBIMOBILEDEVICE").map(PathBuf::from)
}

fn load_library(path: &Path) -> Result<libloading::Library, String> {
    #[cfg(windows)]
    unsafe {
        use windows::core::{HSTRING, PCWSTR};
        use windows::Win32::System::LibraryLoader::SetDllDirectoryW;
        // Adding the owning directory while loading resolves sibling
        // dependencies (libusbmuxd, libplist, libwinpthread) without changing
        // the process-wide PATH. The directory is restored immediately.
        let directory = path.parent().map(|dir| HSTRING::from(dir.as_os_str()));
        if let Some(dir) = &directory {
            let _ = SetDllDirectoryW(dir);
        }
        let result = libloading::Library::new(path);
        if directory.is_some() {
            let _ = SetDllDirectoryW(PCWSTR::null());
        }
        result.map_err(|e| e.to_string())
    }
    #[cfg(not(windows))]
    unsafe {
        libloading::Library::new(path).map_err(|e| e.to_string())
    }
}

fn try_names(names: &[&str]) -> Option<(libloading::Library, String)> {
    let explicit = env_override();
    if let Some(explicit) = &explicit {
        if explicit.is_file() {
            if let Ok(lib) = load_library(explicit) {
                return Some((lib, explicit.display().to_string()));
            }
        } else if explicit.is_dir() {
            for name in names {
                let candidate = explicit.join(name);
                if candidate.is_file() {
                    if let Ok(lib) = load_library(&candidate) {
                        return Some((lib, candidate.display().to_string()));
                    }
                }
            }
        }
    }
    for name in names {
        for dir in search_dirs() {
            let candidate = dir.join(name);
            if !candidate.is_file() {
                continue;
            }
            if let Ok(lib) = load_library(&candidate) {
                return Some((lib, candidate.display().to_string()));
            }
        }
        // Fall back to the normal search order (PATH / System32).
        if let Ok(lib) = load_library(Path::new(name)) {
            return Some((lib, (*name).to_string()));
        }
    }
    None
}

pub struct IosLibrary {
    // Keep libraries alive for as long as any function pointer is used.
    _core: libloading::Library,
    _plist: Option<libloading::Library>,
    core: CoreFns,
    plist: Option<PlistFns>,
    core_path: String,
    plist_path: Option<String>,
}

/// Everything is validated at load time; a partially resolved library is never
/// returned, so a missing symbol cannot become a null function pointer.
impl IosLibrary {
    pub fn load() -> Result<Arc<Self>, String> {
        let (core, core_path) = try_names(CORE_NAMES)
            .ok_or_else(|| "libimobiledevice was not found on this computer".to_string())?;
        let fns = unsafe { load_core(&core)? };
        let (plist_lib, plist_path) = match try_names(PLIST_NAMES) {
            Some((lib, path)) => (Some(lib), Some(path)),
            None => (None, None),
        };
        let plist = match &plist_lib {
            Some(lib) => unsafe { load_plist(lib, &core) },
            None => None,
        };
        Ok(Arc::new(Self {
            _core: core,
            _plist: plist_lib,
            core: fns,
            plist,
            core_path,
            plist_path,
        }))
    }

    pub fn core_path(&self) -> &str {
        &self.core_path
    }

    pub fn plist_path(&self) -> Option<&str> {
        self.plist_path.as_deref()
    }

    pub fn status(&self, device_count: usize, message: impl Into<String>) -> IosRuntimeStatus {
        let mut installed_devices = Vec::new();
        if let Ok(list) = self.list_udids() {
            installed_devices = list;
        }
        IosRuntimeStatus {
            available: true,
            core_library: Some(self.core_path.clone()),
            afc_library: Some(self.core_path.clone()),
            device_count: if device_count == 0 {
                installed_devices.len()
            } else {
                device_count
            },
            installed_devices,
            message: message.into(),
            install_hint: install_hint(),
        }
    }

    pub fn list_udids(&self) -> AppResult<Vec<String>> {
        let mut devices: *mut *mut c_char = std::ptr::null_mut();
        let mut count: c_int = 0;
        let rc = unsafe { (self.core.get_device_list)(&mut devices, &mut count) };
        if rc != 0 {
            return Err(idevice_error(rc, "Enumerating iPhones"));
        }
        let mut out = Vec::new();
        if !devices.is_null() {
            let total = count.max(0) as isize;
            for index in 0..total {
                let ptr = unsafe { *devices.offset(index) };
                if ptr.is_null() {
                    continue;
                }
                if let Ok(text) = unsafe { CStr::from_ptr(ptr) }.to_str() {
                    if !text.is_empty() {
                        out.push(text.to_string());
                    }
                }
            }
            unsafe {
                let _ = (self.core.device_list_free)(devices);
            }
        }
        out.sort();
        out.dedup();
        Ok(out)
    }

    /// Opens the device and starts the standard AFC service (no AFC2, no
    /// jailbreak, no root access). Returns a handle that owns both native
    /// pointers and frees them exactly once on drop.
    pub fn open(self: &Arc<Self>, udid: &str) -> AppResult<NativeSession> {
        NativeSession::open(self.clone(), udid)
    }
}

unsafe fn load_core(lib: &libloading::Library) -> Result<CoreFns, String> {
    Ok(CoreFns {
        get_device_list: symbol(lib, b"idevice_get_device_list\0")?,
        device_list_free: symbol(lib, b"idevice_device_list_free\0")?,
        idevice_new: symbol(lib, b"idevice_new\0")?,
        idevice_free: symbol(lib, b"idevice_free\0")?,
        afc_client_start: symbol(lib, b"afc_client_start_service\0")?,
        afc_client_free: symbol(lib, b"afc_client_free\0")?,
        afc_read_directory: symbol(lib, b"afc_read_directory\0")?,
        afc_get_file_info: symbol(lib, b"afc_get_file_info\0")?,
        afc_get_device_info: symbol(lib, b"afc_get_device_info\0")?,
        afc_dictionary_free: symbol(lib, b"afc_dictionary_free\0")?,
        afc_file_open: symbol(lib, b"afc_file_open\0")?,
        afc_file_read: symbol(lib, b"afc_file_read\0")?,
        afc_file_close: symbol(lib, b"afc_file_close\0")?,
    })
}

unsafe fn load_plist(lib: &libloading::Library, core: &libloading::Library) -> Option<PlistFns> {
    let get_string_ptr = symbol::<FnPlistGetStringPtr>(lib, b"plist_get_string_ptr\0").ok()?;
    let free = symbol::<FnPlistFree>(lib, b"plist_free\0").ok()?;
    let lockdown_new =
        symbol::<FnLockdownNew>(core, b"lockdownd_client_new_with_handshake\0").ok()?;
    let lockdown_get_value = symbol::<FnLockdownGetValue>(core, b"lockdownd_get_value\0").ok()?;
    let lockdown_free = symbol::<FnLockdownFree>(core, b"lockdownd_client_free\0").ok()?;
    Some(PlistFns {
        get_string_ptr,
        free,
        lockdown_new,
        lockdown_get_value,
        lockdown_free,
    })
}

pub fn install_hint() -> String {
    "libimobiledevice is free/open source. On Windows, install the MSYS2 package \
     mingw-w64-x86_64-libimobiledevice (pacman -S mingw-w64-x86_64-libimobiledevice) and add \
     C:\\msys64\\mingw64\\bin to PATH, or place the DLLs next to PhotoBridge.exe. The free Apple \
     Devices app (or iTunes) must be installed so Apple Mobile Device Service is running. \
     See docs/COMPATIBILITY.md."
        .to_string()
}

pub fn missing_status(error: &str) -> IosRuntimeStatus {
    IosRuntimeStatus {
        available: false,
        core_library: None,
        afc_library: None,
        device_count: 0,
        installed_devices: Vec::new(),
        message: error.to_string(),
        install_hint: install_hint(),
    }
}

pub fn idevice_error(code: c_int, action: &str) -> AppError {
    let detail = format!("libimobiledevice code {code}");
    match code {
        IDEVICE_E_NO_DEVICE => AppError::new(
            "device_offline",
            "The iPhone is no longer available over USB. Reconnect it and unlock the screen.",
        )
        .with_detail(detail),
        IDEVICE_E_CONNREFUSED => AppError::new(
            "backend_unavailable",
            "Windows refused the connection to the iPhone. Make sure Apple Mobile Device Service \
             (Apple Devices/iTunes) is running.",
        )
        .with_detail(detail),
        IDEVICE_E_TIMEOUT => AppError::new(
            "device_error",
            "The iPhone did not answer in time. Unlock it and retry.",
        )
        .with_detail(detail),
        _ => AppError::new(
            "device_error",
            format!("{action} failed (libimobiledevice error {code})"),
        )
        .with_detail(detail),
    }
}

pub fn afc_error(code: c_int, action: &str) -> AppError {
    let detail = format!("AFC code {code}");
    match code {
        AFC_E_PERM_DENIED => AppError::new(
            "unauthorized",
            "The iPhone denied access. Unlock the screen and tap Trust on the iPhone.",
        )
        .with_detail(detail),
        AFC_E_SERVICE_NOT_CONNECTED => AppError::new(
            "unauthorized",
            "The iPhone file service is not available. Reconnect the cable, unlock the phone, \
             tap Trust and retry.",
        )
        .with_detail(detail),
        AFC_E_MUX_ERROR => AppError::new(
            "device_offline",
            "The USB connection to the iPhone was interrupted. Reconnect the cable.",
        )
        .with_detail(detail),
        AFC_E_OBJECT_NOT_FOUND => {
            AppError::new("device_error", "The item no longer exists on the iPhone.")
                .with_detail(detail)
        }
        AFC_E_OBJECT_IS_DIR => {
            AppError::new("invalid_input", "The item is a folder, not a file.").with_detail(detail)
        }
        AFC_E_END_OF_DATA => {
            AppError::new("device_error", "The iPhone closed the file unexpectedly.")
                .with_detail(detail)
        }
        _ => AppError::new(
            "device_error",
            format!("{action} failed (AFC error {code})"),
        )
        .with_detail(detail),
    }
}

fn cstring(value: &str) -> AppResult<CString> {
    CString::new(value).map_err(|_| AppError::invalid("The device path contains a NUL character"))
}

/// Copies a C string (possibly non-UTF-8 from a device) into an owned String.
unsafe fn c_string(ptr: *const c_char) -> Option<String> {
    if ptr.is_null() {
        return None;
    }
    Some(
        unsafe { CStr::from_ptr(ptr) }
            .to_string_lossy()
            .into_owned(),
    )
}

/// Reads a NULL-terminated key/value dictionary returned by AFC. The raw
/// dictionary must still be freed by the caller with `afc_dictionary_free`.
unsafe fn dictionary_pairs(dict: *mut *mut c_char) -> Vec<(String, String)> {
    let mut out = Vec::new();
    if dict.is_null() {
        return out;
    }
    let mut index = 0isize;
    loop {
        let key_ptr = unsafe { *dict.offset(index) };
        if key_ptr.is_null() {
            break;
        }
        let value_ptr = unsafe { *dict.offset(index + 1) };
        if value_ptr.is_null() {
            break;
        }
        let key = unsafe { c_string(key_ptr) }.unwrap_or_default();
        let value = unsafe { c_string(value_ptr) }.unwrap_or_default();
        out.push((key, value));
        index += 2;
    }
    out
}

#[derive(Debug, Default, Clone)]
pub struct NativeIdentity {
    pub name: Option<String>,
    pub product_type: Option<String>,
    pub hardware_model: Option<String>,
    pub serial: Option<String>,
    pub version: Option<String>,
}

#[derive(Debug, Default, Clone, Copy)]
pub struct NativeFileInfo {
    pub is_folder: bool,
    pub size: Option<u64>,
    pub modified_at: Option<i64>,
    pub created_at: Option<i64>,
}

/// Owns `idevice_t` + `afc_client_t`. Dropping it releases both exactly once.
pub struct NativeSession {
    lib: Arc<IosLibrary>,
    device: *mut c_void,
    afc: *mut c_void,
}

// The session is created, used and dropped on a single dedicated worker thread.
unsafe impl Send for NativeSession {}

impl NativeSession {
    fn open(lib: Arc<IosLibrary>, udid: &str) -> AppResult<Self> {
        let c_udid = cstring(udid)?;
        let mut device: *mut c_void = std::ptr::null_mut();
        let rc = unsafe { (lib.core.idevice_new)(&mut device, c_udid.as_ptr()) };
        if rc != 0 || device.is_null() {
            return Err(idevice_error(rc, "Opening the iPhone"));
        }
        let mut session = Self {
            lib,
            device,
            afc: std::ptr::null_mut(),
        };
        let mut afc: *mut c_void = std::ptr::null_mut();
        let label = cstring("PhotoBridge")?;
        let rc = unsafe { (session.lib.core.afc_client_start)(device, &mut afc, label.as_ptr()) };
        if rc != 0 || afc.is_null() {
            return Err(afc_error(rc, "Starting the iPhone file service"));
        }
        session.afc = afc;
        Ok(session)
    }

    pub fn identity(&self) -> NativeIdentity {
        read_identity(&self.lib, self.device)
    }

    pub fn storage(&self) -> StorageInfo {
        let mut raw: *mut *mut c_char = std::ptr::null_mut();
        let rc = unsafe { (self.lib.core.afc_get_device_info)(self.afc, &mut raw) };
        if rc != 0 {
            return StorageInfo {
                id: "/".into(),
                description: "iPhone storage".into(),
                capacity_bytes: None,
                free_bytes: None,
                storage_type: Some(2),
            };
        }
        let pairs = unsafe { dictionary_pairs(raw) };
        unsafe {
            let _ = (self.lib.core.afc_dictionary_free)(raw);
        }
        let mut total = None;
        let mut free = None;
        for (key, value) in pairs {
            match key.as_str() {
                "FSTotalBytes" => total = value.parse::<u64>().ok(),
                "FSFreeBytes" => free = value.parse::<u64>().ok(),
                _ => {}
            }
        }
        StorageInfo {
            id: "/".into(),
            description: "iPhone storage".into(),
            capacity_bytes: total,
            free_bytes: free,
            storage_type: Some(2),
        }
    }

    /// Raw directory names, exactly as exposed by the standard AFC service.
    pub fn directory(&self, path: &str) -> AppResult<Vec<String>> {
        let c_path = cstring(path)?;
        let mut raw: *mut *mut c_char = std::ptr::null_mut();
        let rc = unsafe { (self.lib.core.afc_read_directory)(self.afc, c_path.as_ptr(), &mut raw) };
        if rc != 0 {
            return Err(afc_error(rc, "Listing the iPhone folder"));
        }
        let mut names = Vec::new();
        if !raw.is_null() {
            let mut index = 0isize;
            loop {
                let ptr = unsafe { *raw.offset(index) };
                if ptr.is_null() {
                    break;
                }
                if let Some(name) = unsafe { c_string(ptr) } {
                    if !name.is_empty() && name != "." && name != ".." {
                        names.push(name);
                    }
                }
                index += 1;
            }
            unsafe {
                let _ = (self.lib.core.afc_dictionary_free)(raw);
            }
        }
        Ok(names)
    }

    pub fn file_info(&self, path: &str) -> AppResult<NativeFileInfo> {
        let c_path = cstring(path)?;
        let mut raw: *mut *mut c_char = std::ptr::null_mut();
        let rc = unsafe { (self.lib.core.afc_get_file_info)(self.afc, c_path.as_ptr(), &mut raw) };
        if rc != 0 {
            return Err(afc_error(rc, "Reading file information from the iPhone"));
        }
        let pairs = unsafe { dictionary_pairs(raw) };
        unsafe {
            let _ = (self.lib.core.afc_dictionary_free)(raw);
        }
        let mut info = NativeFileInfo::default();
        for (key, value) in pairs {
            match key.as_str() {
                "st_size" => info.size = value.parse::<u64>().ok(),
                "st_ifmt" => info.is_folder = value == "S_IFDIR",
                "st_mtime" => info.modified_at = parse_afc_time(&value),
                "st_birthtime" => info.created_at = parse_afc_time(&value),
                _ => {}
            }
        }
        Ok(info)
    }

    /// Opens a file read-only. `AFC_FOPEN_RDONLY == 1`.
    pub fn open_read(&self, path: &str) -> AppResult<u64> {
        let c_path = cstring(path)?;
        let mut handle = 0u64;
        let rc =
            unsafe { (self.lib.core.afc_file_open)(self.afc, c_path.as_ptr(), 1, &mut handle) };
        if rc != 0 {
            return Err(afc_error(rc, "Opening the photo on the iPhone"));
        }
        Ok(handle)
    }

    /// Returns `(bytes_read, reached_eof)`.
    pub fn read_block(&self, handle: u64, buf: &mut [u8]) -> AppResult<(u32, bool)> {
        let mut read = 0u32;
        let rc = unsafe {
            (self.lib.core.afc_file_read)(
                self.afc,
                handle,
                buf.as_mut_ptr() as *mut c_char,
                buf.len().min(u32::MAX as usize) as u32,
                &mut read,
            )
        };
        if rc == AFC_E_END_OF_DATA {
            return Ok((0, true));
        }
        if rc != 0 {
            return Err(afc_error(rc, "Reading the photo from the iPhone"));
        }
        Ok((read, read == 0))
    }

    pub fn close_file(&self, handle: u64) {
        unsafe {
            let _ = (self.lib.core.afc_file_close)(self.afc, handle);
        }
    }
}

impl Drop for NativeSession {
    fn drop(&mut self) {
        unsafe {
            if !self.afc.is_null() {
                let _ = (self.lib.core.afc_client_free)(self.afc);
                self.afc = std::ptr::null_mut();
            }
            if !self.device.is_null() {
                let _ = (self.lib.core.idevice_free)(self.device);
                self.device = std::ptr::null_mut();
            }
        }
    }
}

fn read_identity(lib: &IosLibrary, device: *mut c_void) -> NativeIdentity {
    let Some(fns) = lib.plist.as_ref() else {
        return NativeIdentity::default();
    };
    let Ok(label) = cstring("PhotoBridge") else {
        return NativeIdentity::default();
    };
    let mut client: *mut c_void = std::ptr::null_mut();
    let rc = unsafe { (fns.lockdown_new)(device, &mut client, label.as_ptr()) };
    if rc != 0 || client.is_null() {
        return NativeIdentity::default();
    }
    let mut identity = NativeIdentity::default();
    let keys = [
        "DeviceName",
        "ProductType",
        "HardwareModel",
        "SerialNumber",
        "ProductVersion",
    ];
    for key in keys {
        let Ok(key) = cstring(key) else { continue };
        let mut node: *mut c_void = std::ptr::null_mut();
        let rc =
            unsafe { (fns.lockdown_get_value)(client, std::ptr::null(), key.as_ptr(), &mut node) };
        if rc != 0 || node.is_null() {
            continue;
        }
        let mut length = 0u64;
        let ptr = unsafe { (fns.get_string_ptr)(node, &mut length) };
        if let Some(text) = unsafe { c_string(ptr) } {
            match key.to_str().unwrap_or_default() {
                "DeviceName" => identity.name = Some(text),
                "ProductType" => identity.product_type = Some(text),
                "HardwareModel" if identity.hardware_model.is_none() => {
                    identity.hardware_model = Some(text)
                }
                "SerialNumber" => identity.serial = Some(text),
                "ProductVersion" => identity.version = Some(text),
                _ => {}
            }
        }
        // The pointer belongs to the node; free the node only.
        unsafe { (fns.free)(node) };
    }
    unsafe {
        let _ = (fns.lockdown_free)(client);
    }
    identity
}

fn parse_afc_time(value: &str) -> Option<i64> {
    let raw = value.parse::<i64>().ok()?;
    // AFC reports nanoseconds since the Unix epoch.
    if raw > 100_000_000_000 {
        Some(raw / 1_000_000_000)
    } else {
        Some(raw)
    }
}

pub fn short_name(udid: &str) -> String {
    let tail: String = udid
        .chars()
        .rev()
        .take(6)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    format!("iPhone ({tail})")
}
