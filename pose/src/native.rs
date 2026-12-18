//! Synchronous subset of the MediaPipe Tasks C API, pinned by build.rs.
//! Headers: mediapipe/tasks/c/{core,vision/pose_landmarker,vision/core}.
use libloading::Library;
use std::{
    ffi::{CStr, c_char, c_void},
    path::Path,
    ptr::{null, null_mut},
    sync::OnceLock,
};

const MODEL: &[u8] = include_bytes!("../../public/mediapipe/pose_landmarker_lite.task");
const MAX_POSES: u32 = 6;

#[repr(C)]
struct BaseOptions {
    model: *const u8,
    model_len: u32,
    path: *const c_char,
    delegate: i32,
}

#[repr(C)]
struct Options {
    base: BaseOptions,
    mode: i32,
    count: i32,
    detection: f32,
    presence: f32,
    tracking: f32,
    masks: bool,
    callback: Option<unsafe extern "C" fn(i32, *const Output, Handle, i64)>,
}

#[repr(C)]
struct Landmark {
    x: f32,
    y: f32,
    z: f32,
    has_visibility: bool,
    visibility: f32,
    has_presence: bool,
    presence: f32,
    name: *const c_char,
}

#[repr(C)]
struct List<T> {
    data: *const T,
    count: u32,
}

#[repr(C)]
struct Output {
    masks: List<Handle>,
    image: List<List<Landmark>>,
    world: List<List<Landmark>>,
}

type Handle = *mut c_void;
type ErrorPtr = *mut *mut c_char;
struct Api {
    _library: Library,
    create: unsafe extern "C" fn(*const Options, *mut Handle, ErrorPtr) -> i32,
    image: unsafe extern "C" fn(i32, i32, i32, *const u8, i32, *mut Handle, ErrorPtr) -> i32,
    detect: unsafe extern "C" fn(Handle, Handle, *const c_void, *mut Output, ErrorPtr) -> i32,
    free_image: unsafe extern "C" fn(Handle),
    free_output: unsafe extern "C" fn(*mut Output),
    free_error: unsafe extern "C" fn(*mut c_char),
    close: unsafe extern "C" fn(Handle, ErrorPtr) -> i32,
}

impl Api {
    fn load() -> Result<Self, String> {
        let built =
            option_env!("JONGLAGE_MEDIAPIPE").ok_or("Native pose requires Windows x64 MSVC")?;
        let path = if Path::new(built).is_file() {
            Path::new(built).to_path_buf()
        } else {
            std::env::current_exe()
                .map_err(|e| e.to_string())?
                .with_file_name("libmediapipe.dll")
        };
        // SAFETY: the absolute path names the pinned runtime. The library
        // stays loaded for the lifetime of every function pointer.
        unsafe {
            let lib = Library::new(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            Ok(Self {
                create: *lib
                    .get(b"MpPoseLandmarkerCreate")
                    .map_err(|e| e.to_string())?,
                image: *lib
                    .get(b"MpImageCreateFromUint8Data")
                    .map_err(|e| e.to_string())?,
                detect: *lib
                    .get(b"MpPoseLandmarkerDetectImage")
                    .map_err(|e| e.to_string())?,
                free_image: *lib.get(b"MpImageFree").map_err(|e| e.to_string())?,
                free_output: *lib
                    .get(b"MpPoseLandmarkerCloseResult")
                    .map_err(|e| e.to_string())?,
                free_error: *lib.get(b"MpErrorFree").map_err(|e| e.to_string())?,
                close: *lib
                    .get(b"MpPoseLandmarkerClose")
                    .map_err(|e| e.to_string())?,
                _library: lib,
            })
        }
    }

    fn check(&self, status: i32, message: *mut c_char) -> Result<(), String> {
        if !message.is_null() {
            // SAFETY: the runtime returns an owned, NUL-terminated error.
            unsafe {
                let text = CStr::from_ptr(message).to_string_lossy().into_owned();
                (self.free_error)(message);
                return Err(text);
            }
        }
        if status != 0 {
            return Err(format!("MediaPipe status {status}"));
        }
        Ok(())
    }
}

pub struct Model {
    api: &'static Api,
    handle: Handle,
}

pub fn check_frame(rgba: &[u8], w: usize, h: usize) -> Result<(), String> {
    if rgba.is_empty()
        || rgba.len() > i32::MAX as usize
        || w.checked_mul(h).and_then(|n| n.checked_mul(4)) != Some(rgba.len())
    {
        return Err("Expected one tightly packed RGBA frame".into());
    }
    Ok(())
}

impl Model {
    pub fn new() -> Result<Self, String> {
        static API: OnceLock<Result<Api, String>> = OnceLock::new();
        let api = API.get_or_init(Api::load).as_ref().map_err(Clone::clone)?;
        let options = Options {
            base: BaseOptions {
                model: MODEL.as_ptr(),
                model_len: MODEL.len() as u32,
                path: null(),
                delegate: 0,
            },
            mode: 1, // IMAGE, CPU. Match public/pose-model.js.
            count: MAX_POSES as i32,
            detection: 0.15,
            presence: 0.45,
            tracking: 0.5,
            masks: false,
            callback: None,
        };
        let mut handle = null_mut();
        let mut error = null_mut();
        // SAFETY: the embedded model outlives the handle. No callback is installed.
        let status = unsafe { (api.create)(&options, &mut handle, &mut error) };
        api.check(status, error)?;
        if handle.is_null() {
            return Err("Missing MediaPipe pose handle".into());
        }
        Ok(Self { api, handle })
    }

    pub fn detect(
        &mut self,
        rgba: &[u8],
        w: usize,
        h: usize,
    ) -> Result<Vec<Vec<[f64; 4]>>, String> {
        check_frame(rgba, w, h)?;
        let mut image = null_mut();
        let mut error = null_mut();
        let mut output = std::mem::MaybeUninit::<Output>::zeroed();
        // SAFETY: the checked input remains valid until synchronous inference
        // finishes. Copy all landmarks before releasing the runtime's result.
        unsafe {
            let status = (self.api.image)(
                2,
                w as i32,
                h as i32,
                rgba.as_ptr(),
                rgba.len() as i32,
                &mut image,
                &mut error,
            );
            self.api.check(status, error)?;
            let status =
                (self.api.detect)(self.handle, image, null(), output.as_mut_ptr(), &mut error);
            (self.api.free_image)(image);
            self.api.check(status, error)?;
            let poses = copy_poses(output.assume_init_ref());
            (self.api.free_output)(output.as_mut_ptr());
            poses
        }
    }
}

// SAFETY: callers own a successful, live MediaPipe result. World and
// normalized landmarks have identical layouts in this version of the API.
unsafe fn copy_poses(output: &Output) -> Result<Vec<Vec<[f64; 4]>>, String> {
    let mut poses = Vec::new();
    if output.image.count != output.world.count
        || output.image.count > MAX_POSES
        || (output.image.count > 0 && (output.image.data.is_null() || output.world.data.is_null()))
    {
        return Err("Unexpected MediaPipe pose count".into());
    }
    for i in 0..output.image.count as usize {
        let image = unsafe { &*output.image.data.add(i) };
        let world = unsafe { &*output.world.data.add(i) };
        if image.count != 33 || world.count != 33 || image.data.is_null() || world.data.is_null() {
            return Err("Unexpected MediaPipe landmark count".into());
        }
        let mut points = Vec::with_capacity(33);
        for j in 0..33 {
            let p = unsafe { &*image.data.add(j) };
            let z = unsafe { (*world.data.add(j)).z };
            let visible =
                p.has_visibility && (0.0..=1.0).contains(&p.x) && (0.0..=1.0).contains(&p.y);
            let v = if visible {
                p.visibility.clamp(0., 1.)
            } else {
                0.
            };
            points.push([
                p.x.clamp(0., 1.) as f64,
                p.y.clamp(0., 1.) as f64,
                v as f64,
                z as f64,
            ]);
        }
        if points.iter().flatten().all(|v| v.is_finite()) && points.iter().all(|p| p[3].abs() <= 3.)
        {
            poses.push(points);
        }
    }
    Ok(poses)
}

impl Drop for Model {
    fn drop(&mut self) {
        let mut error = null_mut();
        // SAFETY: the handle is unique and no detection can overlap Drop.
        let status = unsafe { (self.api.close)(self.handle, &mut error) };
        let _ = self.api.check(status, error);
    }
}
