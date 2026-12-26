//! What the system does for these parts, each with a body for every system:
//! the thing in the middle of a picture told from what is behind it, the
//! words of a thesaurus, and a model of a kind only the system reads.

/// What is in front in a picture: how much of each pixel, 255 all of it, in
/// the size of the picture given, and whose each is, by number, where there
/// are several things.
pub struct Front {
    pub mask: image::GrayImage,
    /// A smaller map of the same picture: 0 for what is behind, and 1 and up for each thing in front.
    pub things: image::GrayImage,
}

/// Whether this system tells what is in front by itself.
#[cfg(target_os = "macos")]
pub fn sees_front() -> bool {
    // Loaded by the first picture this is asked of and by nothing else: the app starts without it.
    static LOADED: std::sync::LazyLock<bool> = std::sync::LazyLock::new(|| !unsafe { libc::dlopen(c"/System/Library/Frameworks/Vision.framework/Vision".as_ptr(), libc::RTLD_NOW) }.is_null());
    *LOADED && objc2::runtime::AnyClass::get(c"VNGenerateForegroundInstanceMaskRequest").is_some()
}

#[cfg(not(target_os = "macos"))]
pub fn sees_front() -> bool {
    false
}

#[cfg(target_os = "macos")]
#[link(name = "CoreVideo", kind = "framework")]
unsafe extern "C" {
    fn CVPixelBufferLockBaseAddress(buffer: *const std::ffi::c_void, flags: u64) -> i32;
    fn CVPixelBufferUnlockBaseAddress(buffer: *const std::ffi::c_void, flags: u64) -> i32;
    fn CVPixelBufferGetBaseAddress(buffer: *const std::ffi::c_void) -> *const u8;
    fn CVPixelBufferGetBytesPerRow(buffer: *const std::ffi::c_void) -> usize;
    fn CVPixelBufferGetWidth(buffer: *const std::ffi::c_void) -> usize;
    fn CVPixelBufferGetHeight(buffer: *const std::ffi::c_void) -> usize;
    fn CVPixelBufferRelease(buffer: *const std::ffi::c_void);
}

/// A buffer of Vision's as a gray picture: a number a pixel, whole or from 0 to 1.
///
/// # Safety
/// `buffer` is a live `CVPixelBuffer` of one byte a pixel, or of one `f32` where `float`.
#[cfg(target_os = "macos")]
unsafe fn gray(buffer: *const std::ffi::c_void, float: bool) -> image::GrayImage {
    const READ: u64 = 1;
    unsafe {
        CVPixelBufferLockBaseAddress(buffer, READ);
        let (w, h, row, at) = (CVPixelBufferGetWidth(buffer), CVPixelBufferGetHeight(buffer), CVPixelBufferGetBytesPerRow(buffer), CVPixelBufferGetBaseAddress(buffer));
        let mut out = image::GrayImage::new(w as u32, h as u32);
        if !at.is_null() {
            for (y, line) in out.chunks_exact_mut(w.max(1)).enumerate() {
                let from = at.add(y * row);
                for (x, p) in line.iter_mut().enumerate() {
                    *p = if float { ((from.cast::<f32>().add(x)).read_unaligned().clamp(0., 1.) * 255.).round() as u8 } else { from.add(x).read() };
                }
            }
        }
        CVPixelBufferUnlockBaseAddress(buffer, READ);
        out
    }
}

/// What is in front in a picture (its bytes, a PNG or a JPEG), by the
/// system's own eye (Vision). It takes up to a second: never on the main
/// thread. None where nothing stands out, and an error where it cannot look.
#[cfg(target_os = "macos")]
pub fn front(picture: &[u8]) -> Result<Option<Front>, String> {
    use objc2::rc::{autoreleasepool, Retained};
    use objc2::runtime::{AnyClass, AnyObject};
    use objc2::msg_send;
    use objc2_foundation::{NSArray, NSData, NSDictionary, NSError};

    if !sees_front() {
        return Err("this macOS cannot tell what is in front".into());
    }
    let (Some(request), Some(handler)) = (AnyClass::get(c"VNGenerateForegroundInstanceMaskRequest"), AnyClass::get(c"VNImageRequestHandler")) else { return Err("this macOS cannot tell what is in front".into()) };
    autoreleasepool(|_| unsafe {
        let data = NSData::with_bytes(picture);
        let none = NSDictionary::<AnyObject, AnyObject>::new();
        let handler: *mut AnyObject = msg_send![handler, alloc];
        let handler: Option<Retained<AnyObject>> = Retained::from_raw(msg_send![handler, initWithData: &*data, options: &*none]);
        let request: *mut AnyObject = msg_send![request, alloc];
        let request: Option<Retained<AnyObject>> = Retained::from_raw(msg_send![request, init]);
        let (Some(handler), Some(request)) = (handler, request) else { return Err("the picture could not be read".into()) };
        let all = NSArray::from_slice(&[&*request]);
        let mut error: *mut NSError = std::ptr::null_mut();
        let done: bool = msg_send![&*handler, performRequests: &*all, error: &mut error];
        if !done {
            return Err(error.as_ref().map_or("the picture could not be looked at".into(), |e| e.localizedDescription().to_string()));
        }
        let results: Option<Retained<NSArray<AnyObject>>> = msg_send![&*request, results];
        let Some(found) = results.and_then(|r| r.firstObject()) else { return Ok(None) };
        let things: *const std::ffi::c_void = msg_send_buffer(&found, objc2::sel!(instanceMask));
        if things.is_null() {
            return Ok(None);
        }
        let things = gray(things, false);
        let all: Retained<AnyObject> = msg_send![&*found, allInstances];
        let mut error: *mut NSError = std::ptr::null_mut();
        let mask = scaled_mask(&found, &all, &handler, &mut error);
        if mask.is_null() {
            return Err(error.as_ref().map_or("the picture could not be looked at".into(), |e| e.localizedDescription().to_string()));
        }
        let made = gray(mask, true);
        CVPixelBufferRelease(mask);
        Ok(Some(Front { mask: made, things }))
    })
}

#[cfg(target_os = "macos")]
unsafe extern "C" {
    fn objc_msgSend();
}

/// A message whose answer is a `CVPixelBuffer`, which is no object of the runtime's to be checked as one.
///
/// # Safety
/// `of` answers `sel`, which takes nothing and gives a pointer.
#[cfg(target_os = "macos")]
unsafe fn msg_send_buffer(of: &objc2::runtime::AnyObject, sel: objc2::runtime::Sel) -> *const std::ffi::c_void {
    type Get = unsafe extern "C" fn(*const objc2::runtime::AnyObject, objc2::runtime::Sel) -> *const std::ffi::c_void;
    unsafe { std::mem::transmute::<unsafe extern "C" fn(), Get>(objc_msgSend)(of, sel) }
}

/// The mask of these things in the size of the picture. The caller lets it go.
///
/// # Safety
/// `found` is a `VNInstanceMaskObservation`, `things` an `NSIndexSet` and `handler` the handler it came from.
#[cfg(target_os = "macos")]
unsafe fn scaled_mask(found: &objc2::runtime::AnyObject, things: &objc2::runtime::AnyObject, handler: &objc2::runtime::AnyObject, error: &mut *mut objc2_foundation::NSError) -> *const std::ffi::c_void {
    use objc2::runtime::{AnyObject, Sel};
    type Make = unsafe extern "C" fn(*const AnyObject, Sel, *const AnyObject, *const AnyObject, *mut *mut objc2_foundation::NSError) -> *const std::ffi::c_void;
    let sel = objc2::sel!(generateScaledMaskForImageForInstances:fromRequestHandler:error:);
    unsafe { std::mem::transmute::<unsafe extern "C" fn(), Make>(objc_msgSend)(found, sel, things, handler, error) }
}

#[cfg(not(target_os = "macos"))]
pub fn front(_: &[u8]) -> Result<Option<Front>, String> {
    Err("this system cannot tell what is in front".into())
}

/// The entries of a word in the system's thesaurus for a language (`en-US`,
/// `en-GB`, `zh-Hans`), as the pages of its Dictionary have them. Empty for a
/// language it has none for.
#[cfg(target_os = "macos")]
pub fn thesaurus(word: &str, language: &str) -> Vec<String> {
    use objc2::rc::{autoreleasepool, Retained};
    use objc2::runtime::AnyObject;
    use objc2::msg_send;
    use objc2_foundation::{NSArray, NSString};
    use std::ffi::c_void;

    type All = unsafe extern "C" fn() -> *mut AnyObject;
    type Name = unsafe extern "C" fn(*const AnyObject) -> *const NSString;
    type Find = unsafe extern "C" fn(*const AnyObject, *const NSString, *const c_void, isize) -> *mut NSArray<AnyObject>;
    type Data = unsafe extern "C" fn(*const AnyObject, isize) -> *mut NSString;

    // Which dictionary a word is looked up in is not among the interfaces
    // Apple writes down (its own gives the first one's definition alone), so
    // these are asked for by name, and a system without them has no thesaurus.
    static CALLS: std::sync::LazyLock<Option<(All, Name, Find, Data)>> = std::sync::LazyLock::new(|| unsafe {
        let path = c"/System/Library/Frameworks/CoreServices.framework/Frameworks/DictionaryServices.framework/DictionaryServices";
        let lib = libc::dlopen(path.as_ptr(), libc::RTLD_NOW);
        if lib.is_null() {
            return None;
        }
        let of = |name: &std::ffi::CStr| Some(libc::dlsym(lib, name.as_ptr())).filter(|p| !p.is_null());
        Some((
            std::mem::transmute::<*mut c_void, All>(of(c"DCSCopyAvailableDictionaries")?),
            std::mem::transmute::<*mut c_void, Name>(of(c"DCSDictionaryGetName")?),
            std::mem::transmute::<*mut c_void, Find>(of(c"DCSCopyRecordsForSearchString")?),
            std::mem::transmute::<*mut c_void, Data>(of(c"DCSRecordCopyData")?),
        ))
    });
    let names: &[&str] = match language {
        l if l.starts_with("en-GB") || l.starts_with("en-AU") => &["Oxford Thesaurus of English", "Oxford American Writer’s Thesaurus"],
        l if l.starts_with("en") => &["Oxford American Writer’s Thesaurus", "Oxford Thesaurus of English"],
        l if l.starts_with("zh") => &["现代汉语同义词典"],
        _ => return Vec::new(),
    };
    let Some((all, name, find, data)) = *CALLS else { return Vec::new() };
    autoreleasepool(|_| unsafe {
        let Some(all) = Retained::from_raw(all()) else { return Vec::new() };
        let all: Retained<NSArray<AnyObject>> = msg_send![&*all, allObjects];
        let word = NSString::from_str(word);
        for want in names {
            for one in all.iter() {
                if name(&*one).as_ref().is_none_or(|n| n.to_string() != *want) {
                    continue;
                }
                // The whole word as it is written, or in another case.
                let Some(found) = Retained::from_raw(find(&*one, &*word, std::ptr::null(), 0)) else { continue };
                let pages: Vec<String> = found.iter().filter_map(|r| Some(Retained::from_raw(data(&*r, 0))?.to_string())).collect();
                if !pages.is_empty() {
                    return pages;
                }
            }
        }
        Vec::new()
    })
}

#[cfg(not(target_os = "macos"))]
pub fn thesaurus(_: &str, _: &str) -> Vec<String> {
    Vec::new()
}

/// A model of a kind only the system reads (a `.usdz`, a `.dae`), written as
/// an `.obj` and what it names in a folder. The place of the `.obj`.
#[cfg(target_os = "macos")]
pub fn model_as_obj(path: &std::path::Path, folder: &std::path::Path) -> Result<std::path::PathBuf, String> {
    use objc2::rc::{autoreleasepool, Retained};
    use objc2::runtime::{AnyClass, AnyObject, Bool};
    use objc2::msg_send;
    use objc2_foundation::{NSError, NSString, NSURL};

    let load = c"/System/Library/Frameworks/ModelIO.framework/ModelIO";
    // Loaded by the first model of these and by nothing else: the app starts without it.
    if unsafe { libc::dlopen(load.as_ptr(), libc::RTLD_NOW) }.is_null() {
        return Err("this system reads no such model".into());
    }
    let Some(class) = AnyClass::get(c"MDLAsset") else { return Err("this system reads no such model".into()) };
    let to = folder.join("model.obj");
    std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
    autoreleasepool(|_| unsafe {
        let url = |p: &std::path::Path| NSURL::fileURLWithPath(&NSString::from_str(&p.to_string_lossy()));
        let asset: *mut AnyObject = msg_send![class, alloc];
        let asset: Option<Retained<AnyObject>> = Retained::from_raw(msg_send![asset, initWithURL: &*url(path)]);
        let Some(asset) = asset else { return Err("the model could not be read".into()) };
        let count: usize = msg_send![&*asset, count];
        if count == 0 {
            return Err("there is no model in the file".into());
        }
        let _: () = msg_send![&*asset, loadTextures];
        let mut error: *mut NSError = std::ptr::null_mut();
        let done: Bool = msg_send![&*asset, exportAssetToURL: &*url(&to), error: &mut error];
        if !done.as_bool() || !to.is_file() {
            return Err(error.as_ref().map_or("the model could not be read".into(), |e| e.localizedDescription().to_string()));
        }
        Ok(to.clone())
    })
}

#[cfg(not(target_os = "macos"))]
pub fn model_as_obj(_: &std::path::Path, _: &std::path::Path) -> Result<std::path::PathBuf, String> {
    Err("this system reads no such model".into())
}
