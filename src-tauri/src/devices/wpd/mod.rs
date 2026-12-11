//! Windows Portable Devices (WPD / MTP) backend.
//!
//! WPD is COM based and neither its interfaces nor many MTP devices are safe
//! to use from several threads at once. Every device therefore gets its own
//! STA worker thread; async callers talk to it over a channel. This also keeps
//! all blocking USB I/O off the async runtime.

mod consts;

use self::consts::*;
use super::{CancelToken, DownloadOutcome, MediaBackend, ProgressFn};
use crate::errors::{AppError, AppResult};
use crate::models::*;
use crate::util;
use async_trait::async_trait;
use parking_lot::{Mutex, RwLock};
use std::collections::HashMap;
use std::ffi::c_void;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::sync::Arc;
use tokio::sync::{mpsc, oneshot};
use windows::core::{GUID, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Devices::PortableDevices::{
    IPortableDevice, IPortableDeviceContent, IPortableDeviceKeyCollection, IPortableDeviceManager,
    IPortableDevicePropVariantCollection, IPortableDeviceProperties, IPortableDeviceResources,
    IPortableDeviceValues,
};
use windows::Win32::Foundation::{FILETIME, PROPERTYKEY};
use windows::Win32::System::Com::StructuredStorage::{
    InitPropVariantFromFileTime, InitPropVariantFromStringVector, PropVariantClear,
    PropVariantToFileTime, PROPVARIANT,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, IStream, CLSCTX_INPROC_SERVER,
    COINIT_APARTMENTTHREADED, STGC_DEFAULT, STGM_READ,
};
use windows::Win32::System::Variant::PSTF_UTC;

const CLSID_PORTABLE_DEVICE_MANAGER: GUID = GUID::from_u128(0x0af10cec_2ecd_4b92_9581_34f6ae0637f3);
const CLSID_PORTABLE_DEVICE: GUID = GUID::from_u128(0x728a21c5_3d9e_48d7_9810_864848f0f404);
const CLSID_PORTABLE_DEVICE_VALUES: GUID = GUID::from_u128(0x0c15d503_d017_47ce_9016_7b3f978721cc);
const CLSID_PORTABLE_DEVICE_KEY_COLLECTION: GUID =
    GUID::from_u128(0xde2d022d_2480_43be_97f0_d1fa2cf98f4f);
const CLSID_PORTABLE_DEVICE_PROP_VARIANT_COLLECTION: GUID =
    GUID::from_u128(0x08a99e2f_6d6d_4b80_af5a_baf2bcbe4cb9);

const DEVICE_OBJECT_ID: &str = "DEVICE";

// ---------------------------------------------------------------------------
// COM lifetime helper
// ---------------------------------------------------------------------------

struct ComApartment;

impl ComApartment {
    fn sta() -> AppResult<Self> {
        let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        if hr.is_err() && hr != windows::Win32::Foundation::RPC_E_CHANGED_MODE {
            return Err(wpd_error(windows::core::Error::from(hr), "initialize COM"));
        }
        Ok(Self)
    }
}

impl Drop for ComApartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() };
    }
}

fn wpd_error(err: windows::core::Error, action: &str) -> AppError {
    let code = err.code().0 as u32;
    let message = match code {
        0x8007_0005 => "Access denied by the phone. Unlock the screen, keep it unlocked and allow file transfer, then retry.".to_string(),
        0x8007_0490..=0x8007_0492 => "The device is no longer connected.".to_string(),
        0x8007_001F => "The device stopped responding. Reconnect the USB cable and retry.".to_string(),
        0x8007_0015 => "The device is not ready. Unlock it and retry.".to_string(),
        0x8007_0011 => "Windows reports there is no media in the device.".to_string(),
        0x8007_0016 => "Windows cannot access the device driver. Reconnect the phone.".to_string(),
        0x8007_0042 => "The operation was canceled by the device.".to_string(),
        0x8000_4005 => "The device rejected the operation. Some Android vendors restrict this MTP operation.".to_string(),
        _ => format!("{action} failed (HRESULT 0x{code:08X})"),
    };
    let mut e = AppError::device(message);
    e.detail = Some(format!("{err}"));
    e
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

unsafe fn take_pwstr(value: PWSTR) -> Option<String> {
    if value.is_null() {
        return None;
    }
    let text = value.to_string().ok();
    CoTaskMemFree(Some(value.0 as *const c_void));
    text
}

fn wstr(value: &str) -> HSTRING {
    HSTRING::from(value)
}

fn create_values() -> AppResult<IPortableDeviceValues> {
    unsafe {
        CoCreateInstance(&CLSID_PORTABLE_DEVICE_VALUES, None, CLSCTX_INPROC_SERVER)
            .map_err(|e| wpd_error(e, "create WPD values"))
    }
}

fn create_key_collection() -> AppResult<IPortableDeviceKeyCollection> {
    unsafe {
        CoCreateInstance(
            &CLSID_PORTABLE_DEVICE_KEY_COLLECTION,
            None,
            CLSCTX_INPROC_SERVER,
        )
        .map_err(|e| wpd_error(e, "create WPD key collection"))
    }
}

fn create_prop_variant_collection() -> AppResult<IPortableDevicePropVariantCollection> {
    unsafe {
        CoCreateInstance(
            &CLSID_PORTABLE_DEVICE_PROP_VARIANT_COLLECTION,
            None,
            CLSCTX_INPROC_SERVER,
        )
        .map_err(|e| wpd_error(e, "create WPD variant collection"))
    }
}

fn prop_string(values: &IPortableDeviceValues, key: &PROPERTYKEY) -> Option<String> {
    unsafe {
        let raw = values.GetStringValue(key).ok()?;
        take_pwstr(raw)
    }
}

fn prop_u64(values: &IPortableDeviceValues, key: &PROPERTYKEY) -> Option<u64> {
    unsafe { values.GetUnsignedLargeIntegerValue(key).ok() }
}

fn prop_u32(values: &IPortableDeviceValues, key: &PROPERTYKEY) -> Option<u32> {
    unsafe { values.GetUnsignedIntegerValue(key).ok() }
}

fn prop_guid(values: &IPortableDeviceValues, key: &PROPERTYKEY) -> Option<GUID> {
    unsafe { values.GetGuidValue(key).ok() }
}

fn prop_date(values: &IPortableDeviceValues, key: &PROPERTYKEY) -> Option<i64> {
    unsafe {
        let mut pv: PROPVARIANT = values.GetValue(key).ok()?;
        let result = PropVariantToFileTime(&pv, PSTF_UTC)
            .ok()
            .and_then(filetime_to_unix);
        let _ = PropVariantClear(&mut pv);
        result
    }
}

fn filetime_to_unix(ft: FILETIME) -> Option<i64> {
    let ticks = ((ft.dwHighDateTime as u64) << 32) | ft.dwLowDateTime as u64;
    const EPOCH_DIFF: u64 = 116_444_736_000_000_000;
    ticks
        .checked_sub(EPOCH_DIFF)
        .map(|t| (t / 10_000_000) as i64)
}

fn unix_to_filetime(unix: i64) -> FILETIME {
    const EPOCH_DIFF: u64 = 116_444_736_000_000_000;
    let ticks = (unix.max(0) as u64)
        .saturating_mul(10_000_000)
        .saturating_add(EPOCH_DIFF);
    FILETIME {
        dwLowDateTime: (ticks & 0xFFFF_FFFF) as u32,
        dwHighDateTime: (ticks >> 32) as u32,
    }
}

fn is_folder_content(content_type: Option<GUID>, format: Option<GUID>) -> bool {
    content_type == Some(WPD_CONTENT_TYPE_FOLDER)
        || content_type == Some(WPD_CONTENT_TYPE_FUNCTIONAL_OBJECT)
        || format == Some(WPD_OBJECT_FORMAT_PROPERTIES_ONLY)
}

fn classify_by_content(content_type: Option<GUID>, name: &str) -> MediaType {
    let by_name = util::media_type_from_name(name);
    if by_name != MediaType::Other {
        return by_name;
    }
    match content_type {
        Some(t) if t == WPD_CONTENT_TYPE_IMAGE => MediaType::Photo,
        Some(t) if t == WPD_CONTENT_TYPE_VIDEO => MediaType::Video,
        Some(t) if t == WPD_CONTENT_TYPE_AUDIO => MediaType::Audio,
        _ => MediaType::Other,
    }
}

fn classify_device(manufacturer: &str, model: &str, name: &str) -> DeviceKind {
    let all = format!("{manufacturer} {model} {name}").to_lowercase();
    const ANDROID_HINTS: &[&str] = &[
        "samsung",
        "google",
        "pixel",
        "xiaomi",
        "redmi",
        "poco",
        "oneplus",
        "oppo",
        "vivo",
        "motorola",
        "moto",
        "huawei",
        "honor",
        "realme",
        "sony",
        "asus",
        "nothing",
        "zte",
        "nokia",
        "tcl",
        "android",
        "galaxy",
        "fairphone",
    ];
    const CAMERA_HINTS: &[&str] = &[
        "canon",
        "nikon",
        "sony alpha",
        "fujifilm",
        "panasonic",
        "olympus",
        "om digital",
        "leica",
        "pentax",
        "ricoh",
        "gopro",
        "dji",
    ];
    if ANDROID_HINTS.iter().any(|h| all.contains(h)) {
        DeviceKind::Android
    } else if CAMERA_HINTS.iter().any(|h| all.contains(h)) {
        DeviceKind::Other
    } else if all.contains("apple") || all.contains("iphone") {
        DeviceKind::Ios
    } else {
        // Most remaining WPD devices are Android phones exposing MTP.
        DeviceKind::Android
    }
}

// ---------------------------------------------------------------------------
// Device enumeration (short-lived STA thread)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct WpdReference {
    pub device_id: String,
    pub pnp_id: String,
    pub name: String,
    pub manufacturer: Option<String>,
    pub model: Option<String>,
}

pub fn enumerate_devices() -> AppResult<Vec<WpdReference>> {
    std::thread::Builder::new()
        .name("wpd-enumerate".into())
        .spawn(|| {
            let _com = ComApartment::sta()?;
            enumerate_inner()
        })
        .map_err(|e| AppError::internal(format!("Cannot start WPD enumeration thread: {e}")))?
        .join()
        .map_err(|_| AppError::internal("WPD enumeration thread panicked"))?
}

fn enumerate_inner() -> AppResult<Vec<WpdReference>> {
    let manager: IPortableDeviceManager =
        unsafe { CoCreateInstance(&CLSID_PORTABLE_DEVICE_MANAGER, None, CLSCTX_INPROC_SERVER) }
            .map_err(|e| wpd_error(e, "start Windows Portable Devices"))?;

    unsafe {
        let _ = manager.RefreshDeviceList();
    }

    let mut count = 0u32;
    unsafe {
        manager
            .GetDevices(std::ptr::null_mut(), &mut count)
            .map_err(|e| wpd_error(e, "enumerate portable devices"))?;
    }
    if count == 0 {
        return Ok(Vec::new());
    }

    let mut raw_ids = vec![PWSTR::null(); count as usize];
    let mut actual = count;
    unsafe {
        manager
            .GetDevices(raw_ids.as_mut_ptr(), &mut actual)
            .map_err(|e| wpd_error(e, "read portable device list"))?;
    }
    raw_ids.truncate(actual as usize);

    let mut devices = Vec::new();
    for raw in raw_ids {
        let Some(pnp_id) = (unsafe { take_pwstr(raw) }) else {
            continue;
        };
        if pnp_id.is_empty() {
            continue;
        }
        let name = read_manager_string(&manager, &pnp_id, ManagerField::FriendlyName)
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "Portable device".to_string());
        let manufacturer = read_manager_string(&manager, &pnp_id, ManagerField::Manufacturer);
        let model = read_manager_string(&manager, &pnp_id, ManagerField::Description);
        let device_id = util::stable_id("wpd", &pnp_id);
        devices.push(WpdReference {
            device_id,
            pnp_id,
            name,
            manufacturer,
            model,
        });
    }
    Ok(devices)
}

enum ManagerField {
    FriendlyName,
    Manufacturer,
    Description,
}

fn read_manager_string(
    manager: &IPortableDeviceManager,
    pnp_id: &str,
    field: ManagerField,
) -> Option<String> {
    let id = wstr(pnp_id);
    let mut len = 0u32;
    unsafe {
        let _ = match field {
            ManagerField::FriendlyName => {
                manager.GetDeviceFriendlyName(&id, PWSTR::null(), &mut len)
            }
            ManagerField::Manufacturer => {
                manager.GetDeviceManufacturer(&id, PWSTR::null(), &mut len)
            }
            ManagerField::Description => manager.GetDeviceDescription(&id, PWSTR::null(), &mut len),
        };
    }
    if len == 0 {
        return None;
    }
    let mut buf = vec![0u16; len as usize + 1];
    len = buf.len() as u32;
    let result = unsafe {
        match field {
            ManagerField::FriendlyName => {
                manager.GetDeviceFriendlyName(&id, PWSTR(buf.as_mut_ptr()), &mut len)
            }
            ManagerField::Manufacturer => {
                manager.GetDeviceManufacturer(&id, PWSTR(buf.as_mut_ptr()), &mut len)
            }
            ManagerField::Description => {
                manager.GetDeviceDescription(&id, PWSTR(buf.as_mut_ptr()), &mut len)
            }
        }
    };
    result.ok()?;
    let end = buf.iter().position(|&c| c == 0).unwrap_or(len as usize);
    Some(String::from_utf16_lossy(&buf[..end]))
}

// ---------------------------------------------------------------------------
// Open session
// ---------------------------------------------------------------------------

struct Session {
    /// Held only to keep the COM device object alive for the child interfaces.
    #[allow(dead_code)]
    device: IPortableDevice,
    content: IPortableDeviceContent,
    properties: IPortableDeviceProperties,
    resources: IPortableDeviceResources,
    serial: Option<String>,
    model: Option<String>,
    manufacturer: Option<String>,
    friendly_name: String,
    firmware: Option<String>,
    storages: Vec<StorageInfo>,
}

impl Session {
    fn open(pnp_id: &str) -> AppResult<Self> {
        unsafe {
            let device: IPortableDevice =
                CoCreateInstance(&CLSID_PORTABLE_DEVICE, None, CLSCTX_INPROC_SERVER)
                    .map_err(|e| wpd_error(e, "open the portable device"))?;

            let client = create_values()?;
            client
                .SetStringValue(&WPD_CLIENT_NAME, &wstr("PhotoBridge"))
                .map_err(|e| wpd_error(e, "configure WPD client"))?;
            client
                .SetUnsignedIntegerValue(&WPD_CLIENT_MAJOR_VERSION, 0)
                .ok();
            client
                .SetUnsignedIntegerValue(&WPD_CLIENT_MINOR_VERSION, 1)
                .ok();
            client.SetUnsignedIntegerValue(&WPD_CLIENT_REVISION, 0).ok();

            device
                .Open(&wstr(pnp_id), &client)
                .map_err(|e| wpd_error(e, "open the device for MTP access"))?;

            let content = device
                .Content()
                .map_err(|e| wpd_error(e, "read device content"))?;
            let properties = content
                .Properties()
                .map_err(|e| wpd_error(e, "read device properties"))?;
            let resources = content
                .Transfer()
                .map_err(|e| wpd_error(e, "open device resources"))?;

            let mut session = Self {
                device,
                content,
                properties,
                resources,
                serial: None,
                model: None,
                manufacturer: None,
                friendly_name: "Portable device".into(),
                firmware: None,
                storages: Vec::new(),
            };
            session.read_identity();
            session.storages = session.query_storages();
            Ok(session)
        }
    }

    fn read_identity(&mut self) {
        let keys = match create_key_collection() {
            Ok(k) => k,
            Err(_) => return,
        };
        let wanted = [
            &WPD_DEVICE_FRIENDLY_NAME,
            &WPD_DEVICE_MANUFACTURER,
            &WPD_DEVICE_MODEL,
            &WPD_DEVICE_SERIAL_NUMBER,
            &WPD_DEVICE_FIRMWARE_VERSION,
        ];
        for key in wanted {
            unsafe {
                let _ = keys.Add(key);
            }
        }
        let values = unsafe { self.properties.GetValues(&wstr(DEVICE_OBJECT_ID), &keys) };
        if let Ok(values) = values {
            if let Some(v) = prop_string(&values, &WPD_DEVICE_FRIENDLY_NAME) {
                self.friendly_name = v;
            }
            self.manufacturer = prop_string(&values, &WPD_DEVICE_MANUFACTURER);
            self.model = prop_string(&values, &WPD_DEVICE_MODEL);
            self.serial = prop_string(&values, &WPD_DEVICE_SERIAL_NUMBER);
            self.firmware = prop_string(&values, &WPD_DEVICE_FIRMWARE_VERSION);
        }
    }

    fn query_storages(&self) -> Vec<StorageInfo> {
        let mut out = Vec::new();
        let entries = match self.list_children(DEVICE_OBJECT_ID) {
            Ok(e) => e,
            Err(_) => return out,
        };
        for entry in entries.into_iter().filter(|e| e.is_folder) {
            let mut storage = StorageInfo {
                id: entry.object_id.clone(),
                description: entry.name.clone(),
                capacity_bytes: None,
                free_bytes: None,
                storage_type: None,
            };
            if let Ok(values) = self.get_values(
                &entry.object_id,
                &[
                    &WPD_STORAGE_DESCRIPTION,
                    &WPD_STORAGE_CAPACITY,
                    &WPD_STORAGE_FREE_SPACE_IN_BYTES,
                    &WPD_STORAGE_TYPE,
                ],
            ) {
                if let Some(desc) = prop_string(&values, &WPD_STORAGE_DESCRIPTION) {
                    if !desc.is_empty() {
                        storage.description = desc;
                    }
                }
                storage.capacity_bytes = prop_u64(&values, &WPD_STORAGE_CAPACITY);
                storage.free_bytes = prop_u64(&values, &WPD_STORAGE_FREE_SPACE_IN_BYTES);
                storage.storage_type = prop_u32(&values, &WPD_STORAGE_TYPE);
            }
            out.push(storage);
        }
        out
    }

    fn get_values(
        &self,
        object_id: &str,
        keys: &[&PROPERTYKEY],
    ) -> AppResult<IPortableDeviceValues> {
        let collection = create_key_collection()?;
        for key in keys {
            unsafe {
                let _ = collection.Add(*key);
            }
        }
        unsafe {
            self.properties
                .GetValues(&wstr(object_id), &collection)
                .map_err(|e| wpd_error(e, "read object properties"))
        }
    }

    fn list_children(&self, parent: &str) -> AppResult<Vec<DeviceEntry>> {
        let filter = create_values()?;
        let enumerator = unsafe {
            self.content
                .EnumObjects(0, &wstr(parent), &filter)
                .map_err(|e| wpd_error(e, "list device folder"))?
        };

        let keys = create_key_collection()?;
        for key in [
            &WPD_OBJECT_NAME,
            &WPD_OBJECT_ORIGINAL_FILE_NAME,
            &WPD_OBJECT_SIZE,
            &WPD_OBJECT_CONTENT_TYPE,
            &WPD_OBJECT_FORMAT,
            &WPD_OBJECT_DATE_CREATED,
            &WPD_OBJECT_DATE_MODIFIED,
        ] {
            unsafe {
                let _ = keys.Add(key);
            }
        }

        let mut out = Vec::new();
        loop {
            let mut ids = vec![PWSTR::null(); 64];
            let mut fetched = 0u32;
            let hr = unsafe { enumerator.Next(&mut ids, &mut fetched) };
            if hr.is_err() {
                return Err(wpd_error(
                    windows::core::Error::from(hr),
                    "read device folder entries",
                ));
            }
            if fetched == 0 {
                break;
            }
            for raw in ids.into_iter().take(fetched as usize) {
                let Some(object_id) = (unsafe { take_pwstr(raw) }) else {
                    continue;
                };
                if object_id.is_empty() {
                    continue;
                }
                let values = unsafe { self.properties.GetValues(&wstr(&object_id), &keys) };
                let Ok(values) = values else { continue };

                let name = prop_string(&values, &WPD_OBJECT_NAME)
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| "Unnamed".into());
                let original = prop_string(&values, &WPD_OBJECT_ORIGINAL_FILE_NAME);
                let display_name = match &original {
                    Some(o) if !o.is_empty() => o.clone(),
                    _ => name.clone(),
                };
                let content_type = prop_guid(&values, &WPD_OBJECT_CONTENT_TYPE);
                let format = prop_guid(&values, &WPD_OBJECT_FORMAT);
                let is_folder = is_folder_content(content_type, format);
                let size = if is_folder {
                    None
                } else {
                    prop_u64(&values, &WPD_OBJECT_SIZE)
                };
                let ext = util::ext_lower(&display_name);
                let mime = ext.as_deref().and_then(|_| {
                    mime_guess::from_path(&display_name)
                        .first_raw()
                        .map(str::to_string)
                });
                let media_type = if is_folder {
                    MediaType::Other
                } else {
                    classify_by_content(content_type, &display_name)
                };
                let companion_key = if is_folder {
                    None
                } else {
                    Some(format!(
                        "{parent}/{}",
                        util::stem(&display_name).to_lowercase()
                    ))
                };
                out.push(DeviceEntry {
                    object_id,
                    parent_id: parent.to_string(),
                    name: display_name,
                    is_folder,
                    size,
                    media_type,
                    mime,
                    modified_at: prop_date(&values, &WPD_OBJECT_DATE_MODIFIED)
                        .or_else(|| prop_date(&values, &WPD_OBJECT_DATE_CREATED)),
                    created_at: prop_date(&values, &WPD_OBJECT_DATE_CREATED),
                    companion_key,
                });
            }
        }
        out.sort_by(|a, b| {
            b.is_folder
                .cmp(&a.is_folder)
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
        Ok(out)
    }

    fn stream_for(
        &self,
        object_id: &str,
        key: &PROPERTYKEY,
        mode: u32,
    ) -> AppResult<Option<IStream>> {
        let mut optimal = 0u32;
        let mut stream: Option<IStream> = None;
        unsafe {
            self.resources
                .GetStream(&wstr(object_id), key, mode, &mut optimal, &mut stream)
                .map_err(|e| wpd_error(e, "open device data stream"))?;
        }
        Ok(stream)
    }

    fn download(
        &self,
        object_id: &str,
        dest: &Path,
        progress: &ProgressFn,
        cancel: &CancelToken,
    ) -> AppResult<DownloadOutcome> {
        let stream = self
            .stream_for(object_id, &WPD_RESOURCE_DEFAULT, STGM_READ.0)
            .map_err(|e| {
                if e.code == "device_error" {
                    AppError::device(format!(
                        "The phone did not provide file data for object {object_id}. {}",
                        e.message
                    ))
                } else {
                    e
                }
            })?
            .ok_or_else(|| AppError::device("The device returned no data stream for this file"))?;
        util::ensure_parent(dest)?;
        let file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(dest)
            .map_err(|e| AppError::io(format!("Cannot create staging file: {e}")))?;
        let mut writer = std::io::BufWriter::with_capacity(1 << 20, file);
        let mut hasher = blake3::Hasher::new();
        let mut total = 0u64;
        let mut buf = vec![0u8; 1 << 20];
        loop {
            cancel.check()?;
            let mut read = 0u32;
            let hr = unsafe {
                stream.Read(
                    buf.as_mut_ptr() as *mut c_void,
                    buf.len() as u32,
                    Some(&mut read),
                )
            };
            if hr.is_err() {
                let _ = std::fs::remove_file(dest);
                return Err(wpd_error(
                    windows::core::Error::from(hr),
                    "read file from the phone",
                ));
            }
            if read == 0 {
                break;
            }
            writer.write_all(&buf[..read as usize])?;
            hasher.update(&buf[..read as usize]);
            total += read as u64;
            progress(total);
        }
        writer.flush()?;
        writer.get_ref().sync_all()?;
        Ok(DownloadOutcome {
            bytes: total,
            blake3: hasher.finalize().to_hex().to_string(),
        })
    }

    fn hash_stream(&self, object_id: &str, cancel: &CancelToken) -> AppResult<(u64, String)> {
        let stream = self
            .stream_for(object_id, &WPD_RESOURCE_DEFAULT, STGM_READ.0)?
            .ok_or_else(|| AppError::device("The device returned no data stream for this file"))?;
        let mut hasher = blake3::Hasher::new();
        let mut total = 0u64;
        let mut buf = vec![0u8; 1 << 20];
        loop {
            cancel.check()?;
            let mut read = 0u32;
            let hr = unsafe {
                stream.Read(
                    buf.as_mut_ptr() as *mut c_void,
                    buf.len() as u32,
                    Some(&mut read),
                )
            };
            if hr.is_err() {
                return Err(wpd_error(
                    windows::core::Error::from(hr),
                    "verify file on the phone",
                ));
            }
            if read == 0 {
                break;
            }
            hasher.update(&buf[..read as usize]);
            total += read as u64;
        }
        Ok((total, hasher.finalize().to_hex().to_string()))
    }

    fn read_small(
        &self,
        object_id: &str,
        key: &PROPERTYKEY,
        limit: u64,
    ) -> AppResult<Option<Vec<u8>>> {
        let Some(stream) = self.stream_for(object_id, key, STGM_READ.0)? else {
            return Ok(None);
        };
        let mut out = Vec::new();
        let mut buf = vec![0u8; 256 * 1024];
        loop {
            let mut read = 0u32;
            let hr = unsafe {
                stream.Read(
                    buf.as_mut_ptr() as *mut c_void,
                    buf.len() as u32,
                    Some(&mut read),
                )
            };
            if hr.is_err() || read == 0 {
                break;
            }
            out.extend_from_slice(&buf[..read as usize]);
            if out.len() as u64 >= limit {
                break;
            }
        }
        if out.is_empty() {
            Ok(None)
        } else {
            Ok(Some(out))
        }
    }

    fn create_folder(&self, parent: &str, name: &str) -> AppResult<String> {
        let values = create_values()?;
        unsafe {
            values
                .SetStringValue(&WPD_OBJECT_PARENT_ID, &wstr(parent))
                .map_err(|e| wpd_error(e, "set parent folder"))?;
            values
                .SetStringValue(&WPD_OBJECT_NAME, &wstr(name))
                .map_err(|e| wpd_error(e, "set folder name"))?;
            values
                .SetGuidValue(&WPD_OBJECT_CONTENT_TYPE, &WPD_CONTENT_TYPE_FOLDER)
                .map_err(|e| wpd_error(e, "set folder type"))?;
            values
                .SetGuidValue(&WPD_OBJECT_FORMAT, &WPD_OBJECT_FORMAT_PROPERTIES_ONLY)
                .map_err(|e| wpd_error(e, "set folder format"))?;
            let mut new_id = PWSTR::null();
            self.content
                .CreateObjectWithPropertiesOnly(&values, &mut new_id)
                .map_err(|e| wpd_error(e, "create folder on the phone"))?;
            Ok(take_pwstr(new_id).unwrap_or_default())
        }
    }

    fn upload(
        &self,
        local: &Path,
        parent: &str,
        name: &str,
        progress: &ProgressFn,
        cancel: &CancelToken,
    ) -> AppResult<String> {
        let size = std::fs::metadata(local).map(|m| m.len()).unwrap_or(0);
        let content_type = content_type_for(name);
        let format = format_for(name);
        let values = create_values()?;
        unsafe {
            values
                .SetStringValue(&WPD_OBJECT_PARENT_ID, &wstr(parent))
                .map_err(|e| wpd_error(e, "set destination folder"))?;
            values
                .SetStringValue(&WPD_OBJECT_NAME, &wstr(name))
                .map_err(|e| wpd_error(e, "set file name"))?;
            values
                .SetStringValue(&WPD_OBJECT_ORIGINAL_FILE_NAME, &wstr(name))
                .map_err(|e| wpd_error(e, "set original file name"))?;
            values
                .SetUnsignedLargeIntegerValue(&WPD_OBJECT_SIZE, size)
                .map_err(|e| wpd_error(e, "set file size"))?;
            values
                .SetGuidValue(&WPD_OBJECT_CONTENT_TYPE, &content_type)
                .map_err(|e| wpd_error(e, "set file content type"))?;
            values.SetGuidValue(&WPD_OBJECT_FORMAT, &format).ok();
        }
        let mut stream: Option<IStream> = None;
        let mut optimal = 0u32;
        let mut cookie = PWSTR::null();
        unsafe {
            self.content
                .CreateObjectWithPropertiesAndData(&values, &mut stream, &mut optimal, &mut cookie)
                .map_err(|e| wpd_error(e, "create the file on the phone"))?;
        }
        let stream =
            stream.ok_or_else(|| AppError::device("The device did not provide a write stream"))?;
        let mut file = std::fs::File::open(local)?;
        let mut buf = vec![0u8; (optimal.max(256 * 1024) as usize).min(4 * 1024 * 1024)];
        let mut total = 0u64;
        let write_result: AppResult<()> = (|| {
            loop {
                cancel.check()?;
                let read = file.read(&mut buf)?;
                if read == 0 {
                    break;
                }
                let mut written = 0u32;
                let hr = unsafe {
                    stream.Write(
                        buf.as_ptr() as *const c_void,
                        read as u32,
                        Some(&mut written),
                    )
                };
                if hr.is_err() {
                    return Err(wpd_error(
                        windows::core::Error::from(hr),
                        "write file to the phone",
                    ));
                }
                total += written as u64;
                progress(total);
            }
            unsafe {
                stream
                    .Commit(STGC_DEFAULT)
                    .map_err(|e| wpd_error(e, "finalize the file on the phone"))?;
            }
            Ok(())
        })();
        unsafe {
            if !cookie.is_null() {
                CoTaskMemFree(Some(cookie.0 as *const c_void));
            }
        }
        write_result?;

        // WPD does not return the new object id. Resolve it from the folder.
        let mut object_id = String::new();
        for _ in 0..4 {
            if let Ok(entries) = self.list_children(parent) {
                if let Some(found) = entries.iter().find(|e| e.name.eq_ignore_ascii_case(name)) {
                    object_id = found.object_id.clone();
                    break;
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(250));
        }

        if total != size {
            return Err(AppError::integrity(format!(
                "The phone accepted {total} of {size} bytes for {name}"
            )));
        }
        Ok(object_id)
    }

    fn delete(&self, object_ids: &[String]) -> AppResult<()> {
        if object_ids.is_empty() {
            return Ok(());
        }
        let wide: Vec<HSTRING> = object_ids.iter().map(HSTRING::from).collect();
        let pointers: Vec<PCWSTR> = wide.iter().map(|s| PCWSTR(s.as_ptr())).collect();
        let mut pv = unsafe { InitPropVariantFromStringVector(Some(&pointers)) }
            .map_err(|e| wpd_error(e, "prepare deletion request"))?;
        let collection = create_prop_variant_collection()?;
        unsafe {
            let add = collection.Add(&pv);
            let _ = PropVariantClear(&mut pv);
            add.map_err(|e| wpd_error(e, "prepare deletion request"))?;
            let mut results: Option<IPortableDevicePropVariantCollection> = None;
            self.content
                .Delete(0, &collection, &mut results)
                .map_err(|e| wpd_error(e, "delete files from the phone"))?;
            if let Some(results) = results {
                let mut count = 0u32;
                if results.GetCount(std::ptr::from_mut(&mut count)).is_ok() && count > 0 {
                    return Err(AppError::device(format!(
                        "{count} item(s) could not be deleted by the device"
                    )));
                }
            }
        }
        Ok(())
    }

    fn set_dates(&self, object_id: &str, taken_at: Option<i64>) {
        let Some(unix) = taken_at else { return };
        if object_id.is_empty() {
            return;
        }
        let values = match create_values() {
            Ok(v) => v,
            Err(_) => return,
        };
        let ft = unix_to_filetime(unix);
        unsafe {
            let Ok(mut pv) = InitPropVariantFromFileTime(&ft) else {
                return;
            };
            let _ = values.SetValue(&WPD_OBJECT_DATE_MODIFIED, &pv);
            let _ = values.SetValue(&WPD_OBJECT_DATE_CREATED, &pv);
            let _ = PropVariantClear(&mut pv);
            let _ = self.properties.SetValues(&wstr(object_id), &values);
        }
    }

    fn info(&self, device_id: &str, _pnp_id: &str) -> DeviceInfo {
        let manufacturer = self.manufacturer.clone();
        let model = self.model.clone();
        let kind = classify_device(
            manufacturer.as_deref().unwrap_or_default(),
            model.as_deref().unwrap_or_default(),
            &self.friendly_name,
        );
        DeviceInfo {
            id: device_id.to_string(),
            kind,
            backend: "wpd".into(),
            name: self.friendly_name.clone(),
            manufacturer,
            model: model.or_else(|| self.firmware.clone()),
            serial: self.serial.clone(),
            status: DeviceStatus::Ready,
            status_message: None,
            connection: "usb".into(),
            // WPD does not publish a dependable per-device write capability.
            // MTP devices are treated as writable and any refusal is surfaced
            // as a typed error during planning or transfer.
            capabilities: Capabilities {
                read: true,
                write: true,
                delete: true,
                create_folders: true,
                device_thumbnails: true,
                write_photo_library: kind == DeviceKind::Android,
            },
            storage: self.storages.clone(),
            last_seen: util::now_unix(),
        }
    }
}

fn content_type_for(name: &str) -> GUID {
    match util::media_type_from_name(name) {
        MediaType::Photo | MediaType::Raw => WPD_CONTENT_TYPE_IMAGE,
        MediaType::Video => WPD_CONTENT_TYPE_VIDEO,
        MediaType::Audio => WPD_CONTENT_TYPE_AUDIO,
        _ => WPD_CONTENT_TYPE_GENERIC_FILE,
    }
}

fn format_for(name: &str) -> GUID {
    match util::ext_lower(name).as_deref() {
        Some("jpg" | "jpeg" | "jpe" | "jfif") => WPD_OBJECT_FORMAT_EXIF,
        Some("png") => WPD_OBJECT_FORMAT_PNG,
        Some("tif" | "tiff") => WPD_OBJECT_FORMAT_TIFF,
        Some("bmp") => WPD_OBJECT_FORMAT_BMP,
        Some("gif") => WPD_OBJECT_FORMAT_GIF,
        Some("mp4" | "mov" | "m4v") => WPD_OBJECT_FORMAT_MP4,
        Some("3gp" | "3g2") => WPD_OBJECT_FORMAT_3GP,
        Some("avi") => WPD_OBJECT_FORMAT_AVI,
        Some("wmv" | "asf") => WPD_OBJECT_FORMAT_WMV,
        Some("mp3") => WPD_OBJECT_FORMAT_MP3,
        Some("m4a" | "aac") => WPD_OBJECT_FORMAT_M4A,
        _ => WPD_OBJECT_FORMAT_UNSPECIFIED,
    }
}

// ---------------------------------------------------------------------------
// Worker / client
// ---------------------------------------------------------------------------

enum WpdRequest {
    Info {
        resp: oneshot::Sender<AppResult<DeviceInfo>>,
    },
    Storages {
        resp: oneshot::Sender<AppResult<Vec<StorageInfo>>>,
    },
    List {
        parent: String,
        resp: oneshot::Sender<AppResult<Vec<DeviceEntry>>>,
    },
    Download {
        object_id: String,
        dest: std::path::PathBuf,
        progress: ProgressFn,
        cancel: CancelToken,
        resp: oneshot::Sender<AppResult<DownloadOutcome>>,
    },
    Upload {
        local: std::path::PathBuf,
        parent: String,
        name: String,
        taken_at: Option<i64>,
        progress: ProgressFn,
        cancel: CancelToken,
        resp: oneshot::Sender<AppResult<String>>,
    },
    CreateFolder {
        parent: String,
        name: String,
        resp: oneshot::Sender<AppResult<String>>,
    },
    Delete {
        ids: Vec<String>,
        resp: oneshot::Sender<AppResult<()>>,
    },
    Hash {
        object_id: String,
        cancel: CancelToken,
        resp: oneshot::Sender<AppResult<(u64, String)>>,
    },
    Thumbnail {
        object_id: String,
        resp: oneshot::Sender<AppResult<Option<Vec<u8>>>>,
    },
}

pub struct WpdHub {
    workers: Mutex<HashMap<String, WorkerHandle>>,
}

struct WorkerHandle {
    pnp_id: String,
    tx: mpsc::Sender<WpdRequest>,
}

impl Default for WpdHub {
    fn default() -> Self {
        Self {
            workers: Mutex::new(HashMap::new()),
        }
    }
}

impl WpdHub {
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    fn worker(&self, device_id: &str, pnp_id: &str) -> AppResult<mpsc::Sender<WpdRequest>> {
        let mut workers = self.workers.lock();
        if let Some(handle) = workers.get(device_id) {
            if handle.pnp_id == pnp_id && !handle.tx.is_closed() {
                return Ok(handle.tx.clone());
            }
        }
        let (tx, rx) = mpsc::channel(32);
        let pnp = pnp_id.to_string();
        std::thread::Builder::new()
            .name(format!(
                "wpd-{}",
                &device_id[device_id.len().saturating_sub(6)..]
            ))
            .spawn(move || worker_loop(pnp, rx))
            .map_err(|e| AppError::internal(format!("Cannot start MTP worker: {e}")))?;
        workers.insert(
            device_id.to_string(),
            WorkerHandle {
                pnp_id: pnp_id.to_string(),
                tx: tx.clone(),
            },
        );
        Ok(tx)
    }

    pub fn forget(&self, device_id: &str) {
        self.workers.lock().remove(device_id);
    }

    pub fn retain(&self, device_ids: &[String]) {
        let ids: std::collections::HashSet<&str> = device_ids.iter().map(|s| s.as_str()).collect();
        self.workers
            .lock()
            .retain(|id, _| ids.contains(id.as_str()));
    }
}

fn worker_loop(pnp_id: String, mut rx: mpsc::Receiver<WpdRequest>) {
    let _com = match ComApartment::sta() {
        Ok(c) => c,
        Err(_) => return,
    };
    let mut session: Option<Session> = None;
    while let Some(request) = rx.blocking_recv() {
        match request {
            WpdRequest::Info { resp } => {
                let _ = resp.send(with_session(&mut session, &pnp_id, |s| {
                    Ok(s.info("", &pnp_id))
                }));
            }
            WpdRequest::Storages { resp } => {
                let _ = resp.send(with_session(&mut session, &pnp_id, |s| {
                    Ok(s.query_storages())
                }));
            }
            WpdRequest::List { parent, resp } => {
                let _ = resp.send(with_session(&mut session, &pnp_id, |s| {
                    s.list_children(&parent)
                }));
            }
            WpdRequest::Download {
                object_id,
                dest,
                progress,
                cancel,
                resp,
            } => {
                let _ = resp.send(with_session(&mut session, &pnp_id, |s| {
                    s.download(&object_id, &dest, &progress, &cancel)
                }));
            }
            WpdRequest::Upload {
                local,
                parent,
                name,
                taken_at,
                progress,
                cancel,
                resp,
            } => {
                let _ = resp.send(with_session(&mut session, &pnp_id, |s| {
                    let id = s.upload(&local, &parent, &name, &progress, &cancel)?;
                    s.set_dates(&id, taken_at);
                    Ok(id)
                }));
            }
            WpdRequest::CreateFolder { parent, name, resp } => {
                let _ = resp.send(with_session(&mut session, &pnp_id, |s| {
                    s.create_folder(&parent, &name)
                }));
            }
            WpdRequest::Delete { ids, resp } => {
                let _ = resp.send(with_session(&mut session, &pnp_id, |s| s.delete(&ids)));
            }
            WpdRequest::Hash {
                object_id,
                cancel,
                resp,
            } => {
                let _ = resp.send(with_session(&mut session, &pnp_id, |s| {
                    s.hash_stream(&object_id, &cancel)
                }));
            }
            WpdRequest::Thumbnail { object_id, resp } => {
                let _ = resp.send(with_session(&mut session, &pnp_id, |s| {
                    s.read_small(&object_id, &WPD_RESOURCE_THUMBNAIL, 16 * 1024 * 1024)
                }));
            }
        }
    }
    // Dropping `session` closes the WPD device handle before CoUninitialize.
    drop(session);
}

fn with_session<T>(
    slot: &mut Option<Session>,
    pnp_id: &str,
    operation: impl FnOnce(&mut Session) -> AppResult<T>,
) -> AppResult<T> {
    if slot.is_none() {
        *slot = Some(Session::open(pnp_id)?);
    }
    match operation(slot.as_mut().expect("session just created")) {
        Ok(value) => Ok(value),
        Err(err) => {
            if matches!(err.code, "device_error" | "device_offline" | "unauthorized") {
                // Force a fresh Open on the next request: phones frequently
                // invalidate their MTP session after a cable hiccup.
                *slot = None;
            }
            Err(err)
        }
    }
}

pub struct WpdBackend {
    id: String,
    pnp_id: String,
    hub: Arc<WpdHub>,
    info: RwLock<DeviceInfo>,
}

impl WpdBackend {
    pub fn new(hub: Arc<WpdHub>, reference: &WpdReference) -> Arc<Self> {
        let kind = classify_device(
            reference.manufacturer.as_deref().unwrap_or_default(),
            reference.model.as_deref().unwrap_or_default(),
            &reference.name,
        );
        let info = DeviceInfo {
            id: reference.device_id.clone(),
            kind,
            backend: "wpd".into(),
            name: reference.name.clone(),
            manufacturer: reference.manufacturer.clone(),
            model: reference.model.clone(),
            serial: None,
            status: DeviceStatus::Ready,
            status_message: None,
            connection: "usb".into(),
            capabilities: Capabilities {
                read: true,
                write: true,
                delete: true,
                create_folders: true,
                device_thumbnails: true,
                write_photo_library: kind == DeviceKind::Android,
            },
            storage: Vec::new(),
            last_seen: util::now_unix(),
        };
        Arc::new(Self {
            id: reference.device_id.clone(),
            pnp_id: reference.pnp_id.clone(),
            hub,
            info: RwLock::new(info),
        })
    }

    async fn send(&self, request: WpdRequest) -> AppResult<()> {
        let tx = self.hub.worker(&self.id, &self.pnp_id)?;
        // Channel closures are rare (device unplugged / worker panic).
        match tx.send(request).await {
            Ok(()) => Ok(()),
            Err(err) => {
                self.hub.forget(&self.id);
                let tx = self.hub.worker(&self.id, &self.pnp_id)?;
                tx.send(err.0)
                    .await
                    .map_err(|_| AppError::device_offline(&self.info.read().name))
            }
        }
    }

    async fn call<T>(
        &self,
        build: impl FnOnce(oneshot::Sender<AppResult<T>>) -> WpdRequest,
    ) -> AppResult<T> {
        let (tx, rx) = oneshot::channel();
        self.send(build(tx)).await?;
        rx.await
            .map_err(|_| AppError::device_offline(&self.info.read().name))?
    }
}

#[async_trait]
impl MediaBackend for WpdBackend {
    fn info(&self) -> DeviceInfo {
        self.info.read().clone()
    }

    async fn refresh_info(&self) -> AppResult<DeviceInfo> {
        let mut info = self.call(|resp| WpdRequest::Info { resp }).await?;
        info.id = self.id.clone();
        info.storage = self
            .call(|resp| WpdRequest::Storages { resp })
            .await
            .unwrap_or_default();
        info.last_seen = util::now_unix();
        info.status = DeviceStatus::Ready;
        *self.info.write() = info.clone();
        Ok(info)
    }

    async fn storages(&self) -> AppResult<Vec<StorageInfo>> {
        self.call(|resp| WpdRequest::Storages { resp }).await
    }

    async fn list(&self, parent: &str) -> AppResult<Vec<DeviceEntry>> {
        let parent = parent.to_string();
        self.call(|resp| WpdRequest::List { parent, resp }).await
    }

    async fn download(
        &self,
        object_id: &str,
        dest: &Path,
        progress: ProgressFn,
        cancel: CancelToken,
    ) -> AppResult<DownloadOutcome> {
        let object_id = object_id.to_string();
        let dest = dest.to_path_buf();
        self.call(|resp| WpdRequest::Download {
            object_id,
            dest,
            progress,
            cancel,
            resp,
        })
        .await
    }

    async fn upload(
        &self,
        local: &Path,
        parent: &str,
        name: &str,
        progress: ProgressFn,
        cancel: CancelToken,
    ) -> AppResult<String> {
        let local = local.to_path_buf();
        let parent = parent.to_string();
        let name = name.to_string();
        self.call(|resp| WpdRequest::Upload {
            local,
            parent,
            name,
            taken_at: None,
            progress,
            cancel,
            resp,
        })
        .await
    }

    async fn create_folder(&self, parent: &str, name: &str) -> AppResult<String> {
        let parent = parent.to_string();
        let name = name.to_string();
        self.call(|resp| WpdRequest::CreateFolder { parent, name, resp })
            .await
    }

    async fn delete(&self, object_ids: &[String]) -> AppResult<()> {
        let ids = object_ids.to_vec();
        self.call(|resp| WpdRequest::Delete { ids, resp }).await
    }

    async fn hash_object(&self, object_id: &str, cancel: CancelToken) -> AppResult<(u64, String)> {
        let object_id = object_id.to_string();
        self.call(|resp| WpdRequest::Hash {
            object_id,
            cancel,
            resp,
        })
        .await
    }

    async fn device_thumbnail(&self, object_id: &str) -> AppResult<Option<Vec<u8>>> {
        let object_id = object_id.to_string();
        self.call(|resp| WpdRequest::Thumbnail { object_id, resp })
            .await
    }

    fn writes_photo_library(&self) -> bool {
        true
    }

    async fn find_child(&self, parent: &str, name: &str) -> AppResult<Option<DeviceEntry>> {
        let entries = self.list(parent).await?;
        Ok(entries
            .into_iter()
            .find(|e| e.name.eq_ignore_ascii_case(name)))
    }
}

/// WPD resource IStream does not implement Rust's `Read` trait; this adapter is
/// only used by tests/tools that need a blocking reader.
pub struct StreamReader {
    stream: IStream,
}

impl StreamReader {
    pub fn new(stream: IStream) -> Self {
        Self { stream }
    }
}

impl Read for StreamReader {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let mut read = 0u32;
        let hr = unsafe {
            self.stream.Read(
                buf.as_mut_ptr() as *mut c_void,
                buf.len() as u32,
                Some(&mut read),
            )
        };
        if hr.is_err() {
            return Err(std::io::Error::from_raw_os_error(hr.0));
        }
        Ok(read as usize)
    }
}

impl Seek for StreamReader {
    fn seek(&mut self, _pos: SeekFrom) -> std::io::Result<u64> {
        Err(std::io::Error::new(
            std::io::ErrorKind::Unsupported,
            "MTP streams are sequential",
        ))
    }
}

#[allow(dead_code)]
fn _unused(_: PWSTR) {}
