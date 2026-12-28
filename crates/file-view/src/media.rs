//! A clip played, looked into and recorded: video and sound by the system's own player (AVFoundation), whose every frame is one the window draws as it is (`gpui::surface`), and a voice by the microphone. It knows no kind of document: a clip is a file and a time.
//!
//! A player is held by the thread that draws. What reads a file whole (`probe`, `still`) is for another.

use std::path::{Path, PathBuf};

/// What a file of video or sound is.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Probe {
    pub ms: u32,
    pub video: bool,
    /// How large its picture is, the way it stands when it is seen.
    pub size: (u32, u32),
}

/// Whether the microphone may be listened to.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Hears {
    Yes,
    /// Nobody has been asked.
    Unasked,
    No,
}

/// The names of files a clip is chosen among.
pub fn is_video(name: &str) -> bool {
    matches!(ext(name).as_str(), "mp4" | "m4v" | "mov" | "mpg" | "mpeg" | "avi" | "3gp" | "webm" | "mkv" | "wmv")
}

pub fn is_sound(name: &str) -> bool {
    matches!(ext(name).as_str(), "mp3" | "m4a" | "m4b" | "wav" | "aif" | "aiff" | "aifc" | "aac" | "caf" | "flac" | "wma" | "au")
}

fn ext(name: &str) -> String {
    name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default()
}

/// A time as a clip says it: `1:05`, or `1:05.25` where a hundredth counts.
pub fn said(ms: u64, fine: bool) -> String {
    let (m, s) = (ms / 60_000, ms % 60_000);
    if fine { format!("{m}:{:02}.{:02}", s / 1000, s % 1000 / 10) } else { format!("{m}:{:02}", s / 1000) }
}

/// A time as it is typed: `1:05.25`, `65.25`.
pub fn read(typed: &str) -> Option<u32> {
    let typed = typed.trim().replace(',', ".").replace('：', ":");
    let mut all = 0f64;
    for piece in typed.split(':') {
        all = all * 60. + piece.trim().parse::<f64>().ok().filter(|v| v.is_finite() && *v >= 0.)?;
    }
    (all < 86_400.).then_some((all * 1000.).round() as u32)
}

/// Bytes as a file the system can play, for as long as somebody has it.
pub struct Lent {
    pub path: PathBuf,
}

static LENT: std::sync::Mutex<Vec<(PathBuf, usize)>> = std::sync::Mutex::new(Vec::new());

/// A clip that is within a document put where the system can read it. The same bytes are one file, gone with the last who has it.
pub fn lend(bytes: &[u8], name: &str) -> Option<Lent> {
    use std::hash::{Hash as _, Hasher as _};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (bytes.len(), &bytes[..bytes.len().min(1 << 16)], &bytes[bytes.len().saturating_sub(1 << 16)..]).hash(&mut h);
    let dir = std::env::temp_dir().join(format!("{}-clips-{}", crate::app().to_lowercase(), std::process::id()));
    let ext = Some(ext(name)).filter(|e| (2..=5).contains(&e.len()) && e.chars().all(|c| c.is_ascii_alphanumeric())).unwrap_or("mp4".into());
    let path = dir.join(format!("{:016x}.{ext}", h.finish()));
    let mut all = LENT.lock().unwrap_or_else(|p| p.into_inner());
    if let Some((_, n)) = all.iter_mut().find(|(p, _)| *p == path) {
        *n += 1;
        return Some(Lent { path });
    }
    std::fs::create_dir_all(&dir).ok()?;
    std::fs::write(&path, bytes).ok()?;
    all.push((path.clone(), 1));
    Some(Lent { path })
}

impl Drop for Lent {
    fn drop(&mut self) {
        let mut all = LENT.lock().unwrap_or_else(|p| p.into_inner());
        let Some(at) = all.iter().position(|(p, _)| *p == self.path) else { return };
        all[at].1 -= 1;
        if all[at].1 == 0 {
            all.remove(at);
            let _ = std::fs::remove_file(&self.path);
            if all.is_empty() {
                let _ = self.path.parent().map(std::fs::remove_dir);
            }
        }
    }
}

pub use system::{ask, hears, probe, still, Clip, Recorder};

#[cfg(target_os = "macos")]
mod system {
    use super::{Hears, Path, Probe};
    use block2::RcBlock;
    use objc2::encode::{Encode, Encoding, RefEncode};
    use objc2::rc::Retained;
    use objc2::runtime::{AnyClass, AnyObject, Bool};
    use objc2::msg_send;
    use objc2_core_foundation::CFRetained;
    use objc2_core_video::CVPixelBuffer;
    use objc2_foundation::{NSData, NSString, NSURL};
    use std::cell::RefCell;

    #[link(name = "AVFoundation", kind = "framework")]
    extern "C" {}

    /// A time as the system's media count it.
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Time {
        value: i64,
        scale: i32,
        flags: u32,
        epoch: i64,
    }
    unsafe impl Encode for Time {
        const ENCODING: Encoding = Encoding::Struct("?", &[i64::ENCODING, i32::ENCODING, u32::ENCODING, i64::ENCODING]);
    }
    unsafe impl RefEncode for Time {
        const ENCODING_REF: Encoding = Encoding::Pointer(&Self::ENCODING);
    }

    impl Time {
        fn of(ms: u64) -> Self {
            Time { value: ms as i64, scale: 1000, flags: 1, epoch: 0 }
        }
        /// None for a time that is none, or has no end.
        fn ms(self) -> Option<u64> {
            (self.flags & 0b11101 == 1 && self.scale > 0).then(|| (self.value.max(0) as f64 * 1000. / self.scale as f64) as u64)
        }
    }

    fn class(name: &std::ffi::CStr) -> Option<&'static AnyClass> {
        AnyClass::get(name)
    }

    fn asset(path: &Path) -> Option<Retained<AnyObject>> {
        let url = NSURL::fileURLWithPath(&NSString::from_str(path.to_str()?));
        unsafe { msg_send![class(c"AVURLAsset")?, URLAssetWithURL: &*url, options: std::ptr::null::<AnyObject>()] }
    }

    fn has(asset: &AnyObject, kind: &str) -> bool {
        let kind = NSString::from_str(kind);
        let all: Option<Retained<AnyObject>> = unsafe { msg_send![asset, tracksWithMediaType: &*kind] };
        all.is_some_and(|l| {
            let n: usize = unsafe { msg_send![&*l, count] };
            n > 0
        })
    }

    pub fn probe(path: &Path) -> Option<Probe> {
        let asset = asset(path)?;
        let long: Time = unsafe { msg_send![&*asset, duration] };
        let (video, sound) = (has(&asset, "vide"), has(&asset, "soun"));
        if !video && !sound {
            return None;
        }
        let size = video.then(|| shot(&asset, 0)).flatten().map(|(_, size)| size).unwrap_or_default();
        Some(Probe { ms: long.ms().unwrap_or(0).min(u32::MAX as u64) as u32, video, size })
    }

    /// The frame at a time as a PNG, the right way up, and how large it is.
    pub fn still(path: &Path, ms: u64) -> Option<(Vec<u8>, (u32, u32))> {
        let asset = asset(path)?;
        shot(&asset, ms)
    }

    fn shot(asset: &AnyObject, ms: u64) -> Option<(Vec<u8>, (u32, u32))> {
        #[repr(C)]
        struct CGImage([u8; 0]);
        unsafe impl RefEncode for CGImage {
            const ENCODING_REF: Encoding = Encoding::Pointer(&Encoding::Struct("CGImage", &[]));
        }
        extern "C" {
            fn CGImageRelease(image: *mut CGImage);
        }
        unsafe {
            let from: Retained<AnyObject> = msg_send![class(c"AVAssetImageGenerator")?, assetImageGeneratorWithAsset: asset];
            let _: () = msg_send![&*from, setAppliesPreferredTrackTransform: true];
            // Near enough is a frame of a second about it: exactly there a long clip is read from its last whole frame.
            for near in [Time::of(0), Time::of(1000)] {
                let _: () = msg_send![&*from, setRequestedTimeToleranceBefore: near];
                let _: () = msg_send![&*from, setRequestedTimeToleranceAfter: near];
                let image: *mut CGImage = msg_send![&*from, copyCGImageAtTime: Time::of(ms), actualTime: std::ptr::null_mut::<Time>(), error: std::ptr::null_mut::<*mut AnyObject>()];
                if image.is_null() {
                    continue;
                }
                let map: objc2::rc::Allocated<AnyObject> = msg_send![class(c"NSBitmapImageRep")?, alloc];
                let map: Option<Retained<AnyObject>> = msg_send![map, initWithCGImage: image];
                CGImageRelease(image);
                let map = map?;
                let (w, h): (isize, isize) = (msg_send![&*map, pixelsWide], msg_send![&*map, pixelsHigh]);
                let none: Retained<AnyObject> = msg_send![class(c"NSDictionary")?, dictionary];
                let png: Option<Retained<NSData>> = msg_send![&*map, representationUsingType: 4usize, properties: &*none];
                return Some((png?.to_vec(), (w as u32, h as u32)));
            }
        }
        None
    }

    /// One clip, played.
    pub struct Clip {
        player: Retained<AnyObject>,
        item: Retained<AnyObject>,
        output: Option<Retained<AnyObject>>,
        frame: RefCell<Option<CFRetained<CVPixelBuffer>>>,
        _file: Option<super::Lent>,
    }

    impl Clip {
        /// `video` where its picture is wanted too.
        pub fn open(path: &Path, video: bool, file: Option<super::Lent>) -> Option<Clip> {
            unsafe {
                let asset = asset(path)?;
                let item: Retained<AnyObject> = msg_send![class(c"AVPlayerItem")?, playerItemWithAsset: &*asset];
                let output = if video {
                    let number = |n: u32| -> Option<Retained<AnyObject>> { msg_send![class(c"NSNumber")?, numberWithUnsignedInt: n] };
                    let of: Retained<AnyObject> = msg_send![class(c"NSMutableDictionary")?, dictionary];
                    let surface: Retained<AnyObject> = msg_send![class(c"NSDictionary")?, dictionary];
                    // Two planes at their full range, which is what the window's own drawing takes.
                    for (key, value) in [("PixelFormatType", number(u32::from_be_bytes(*b"420f"))?), ("MetalCompatibility", number(1)?), ("IOSurfaceProperties", surface)] {
                        let key = NSString::from_str(key);
                        let _: () = msg_send![&*of, setObject: &*value, forKey: &*key];
                    }
                    let out: objc2::rc::Allocated<AnyObject> = msg_send![class(c"AVPlayerItemVideoOutput")?, alloc];
                    let out: Option<Retained<AnyObject>> = msg_send![out, initWithPixelBufferAttributes: &*of];
                    let out = out?;
                    let _: () = msg_send![&*item, addOutput: &*out];
                    // A phone's clip is stored on its side with a word on which way is up: composed, it stands as it is seen.
                    let up: Option<Retained<AnyObject>> = msg_send![class(c"AVVideoComposition")?, videoCompositionWithPropertiesOfAsset: &*asset];
                    if let Some(up) = up {
                        let _: () = msg_send![&*item, setVideoComposition: &*up];
                    }
                    Some(out)
                } else {
                    None
                };
                let player: Retained<AnyObject> = msg_send![class(c"AVPlayer")?, playerWithPlayerItem: &*item];
                if crate::sys::silent() {
                    let _: () = msg_send![&*player, setMuted: true];
                }
                // It stops at its end and stays there.
                let _: () = msg_send![&*player, setActionAtItemEnd: 1isize];
                Some(Clip { player, item, output, frame: RefCell::new(None), _file: file })
            }
        }

        pub fn play(&self) {
            let _: () = unsafe { msg_send![&*self.player, play] };
        }

        pub fn pause(&self) {
            let _: () = unsafe { msg_send![&*self.player, pause] };
        }

        pub fn playing(&self) -> bool {
            let rate: f32 = unsafe { msg_send![&*self.player, rate] };
            rate != 0.
        }

        pub fn seek(&self, ms: u64) {
            let near = Time::of(0);
            let _: () = unsafe { msg_send![&*self.player, seekToTime: Time::of(ms), toleranceBefore: near, toleranceAfter: near] };
        }

        pub fn at(&self) -> u64 {
            let now: Time = unsafe { msg_send![&*self.player, currentTime] };
            now.ms().unwrap_or(0)
        }

        /// How long it is, once it is known.
        pub fn long(&self) -> Option<u64> {
            let long: Time = unsafe { msg_send![&*self.item, duration] };
            long.ms().filter(|ms| *ms > 0)
        }

        /// It could not be played.
        pub fn failed(&self) -> bool {
            let status: isize = unsafe { msg_send![&*self.item, status] };
            status == 2
        }

        pub fn loud(&self, volume: f32) {
            let _: () = unsafe { msg_send![&*self.player, setVolume: volume.clamp(0., 1.)] };
        }

        /// Its picture now, or the last there was.
        pub fn frame(&self) -> Option<gpui::SurfaceSource> {
            if let Some(out) = &self.output {
                unsafe {
                    let now: Time = msg_send![&*self.item, currentTime];
                    let new: Bool = msg_send![&**out, hasNewPixelBufferForItemTime: now];
                    if new.as_bool() {
                        let buffer: *mut CVPixelBufferRef = msg_send![&**out, copyPixelBufferForItemTime: now, itemTimeForDisplay: std::ptr::null_mut::<Time>()];
                        if let Some(p) = std::ptr::NonNull::new(buffer.cast::<CVPixelBuffer>()) {
                            *self.frame.borrow_mut() = Some(CFRetained::from_raw(p));
                        }
                    }
                }
            }
            self.frame.borrow().clone().map(Into::into)
        }
    }

    #[repr(C)]
    struct CVPixelBufferRef([u8; 0]);
    unsafe impl RefEncode for CVPixelBufferRef {
        const ENCODING_REF: Encoding = Encoding::Pointer(&Encoding::Struct("__CVBuffer", &[]));
    }

    impl Drop for Clip {
        fn drop(&mut self) {
            self.pause();
        }
    }

    pub fn hears() -> Hears {
        let kind = NSString::from_str("soun");
        let Some(of) = class(c"AVCaptureDevice") else { return Hears::No };
        let status: isize = unsafe { msg_send![of, authorizationStatusForMediaType: &*kind] };
        match status {
            3 => Hears::Yes,
            0 => Hears::Unasked,
            _ => Hears::No,
        }
    }

    /// The person asked, once, by the system; `then` is told on a thread of its own. An app that says nothing of the microphone in its `Info.plist` is ended by the system for asking, so one that does not is answered no here.
    pub fn ask(then: impl Fn(bool) + Send + 'static) {
        let says: bool = unsafe {
            let of: Retained<AnyObject> = msg_send![class(c"NSBundle").unwrap(), mainBundle];
            let key = NSString::from_str("NSMicrophoneUsageDescription");
            let words: Option<Retained<AnyObject>> = msg_send![&*of, objectForInfoDictionaryKey: &*key];
            words.is_some()
        };
        let Some(of) = class(c"AVCaptureDevice").filter(|_| says) else { return then(false) };
        let kind = NSString::from_str("soun");
        let told = RcBlock::new(move |yes: Bool| then(yes.as_bool()));
        let _: () = unsafe { msg_send![of, requestAccessForMediaType: &*kind, completionHandler: &*told] };
    }

    /// A voice being recorded to a file of sound.
    pub struct Recorder(Retained<AnyObject>);

    impl Recorder {
        pub fn begin(to: &Path) -> Option<Recorder> {
            if hears() != Hears::Yes {
                return None;
            }
            unsafe {
                let number = |n: f64| -> Option<Retained<AnyObject>> { msg_send![class(c"NSNumber")?, numberWithDouble: n] };
                let of: Retained<AnyObject> = msg_send![class(c"NSMutableDictionary")?, dictionary];
                for (key, value) in [("AVFormatIDKey", u32::from_be_bytes(*b"aac ") as f64), ("AVSampleRateKey", 44_100.), ("AVNumberOfChannelsKey", 1.), ("AVEncoderBitRateKey", 96_000.)] {
                    let (key, value) = (NSString::from_str(key), number(value)?);
                    let _: () = msg_send![&*of, setObject: &*value, forKey: &*key];
                }
                let url = NSURL::fileURLWithPath(&NSString::from_str(to.to_str()?));
                let new: objc2::rc::Allocated<AnyObject> = msg_send![class(c"AVAudioRecorder")?, alloc];
                let new: Option<Retained<AnyObject>> = msg_send![new, initWithURL: &*url, settings: &*of, error: std::ptr::null_mut::<*mut AnyObject>()];
                let new = new?;
                let _: () = msg_send![&*new, setMeteringEnabled: true];
                let on: bool = msg_send![&*new, record];
                on.then_some(Recorder(new))
            }
        }

        pub fn pause(&self, on: bool) {
            unsafe {
                if on {
                    let _: () = msg_send![&*self.0, pause];
                } else {
                    let _: bool = msg_send![&*self.0, record];
                }
            }
        }

        /// How loud it is now, 0 to 1.
        pub fn level(&self) -> f32 {
            unsafe {
                let _: () = msg_send![&*self.0, updateMeters];
                let db: f32 = msg_send![&*self.0, averagePowerForChannel: 0usize];
                10f32.powf(db.clamp(-60., 0.) / 40.)
            }
        }

        /// The file is whole.
        pub fn end(self) {
            let _: () = unsafe { msg_send![&*self.0, stop] };
        }
    }
}

#[cfg(not(target_os = "macos"))]
mod system {
    use super::{Hears, Path, Probe};

    pub fn probe(_: &Path) -> Option<Probe> {
        None
    }
    pub fn still(_: &Path, _: u64) -> Option<(Vec<u8>, (u32, u32))> {
        None
    }
    pub fn hears() -> Hears {
        Hears::No
    }
    pub fn ask(then: impl Fn(bool) + Send + 'static) {
        then(false)
    }

    pub struct Clip;
    impl Clip {
        pub fn open(_: &Path, _: bool, _: Option<super::Lent>) -> Option<Clip> {
            None
        }
        pub fn play(&self) {}
        pub fn pause(&self) {}
        pub fn playing(&self) -> bool {
            false
        }
        pub fn seek(&self, _: u64) {}
        pub fn at(&self) -> u64 {
            0
        }
        pub fn long(&self) -> Option<u64> {
            None
        }
        pub fn failed(&self) -> bool {
            true
        }
        pub fn loud(&self, _: f32) {}
        pub fn frame(&self) -> Option<gpui::SurfaceSource> {
            None
        }
    }

    pub struct Recorder;
    impl Recorder {
        pub fn begin(_: &Path) -> Option<Recorder> {
            None
        }
        pub fn pause(&self, _: bool) {}
        pub fn level(&self) -> f32 {
            0.
        }
        pub fn end(self) {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A second of a tone, as a file of sound has it.
    pub(crate) fn tone(ms: u32) -> Vec<u8> {
        let rate = 8000u32;
        let data: Vec<u8> = (0..rate * ms / 1000).flat_map(|i| (((i as f32 * 0.3).sin() * 3000.) as i16).to_le_bytes()).collect();
        let mut b = b"RIFF".to_vec();
        b.extend((36 + data.len() as u32).to_le_bytes());
        b.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
        b.extend(rate.to_le_bytes());
        b.extend((rate * 2).to_le_bytes());
        b.extend(b"\x02\0\x10\0data");
        b.extend((data.len() as u32).to_le_bytes());
        b.extend(data);
        b
    }

    #[test]
    fn a_time_is_read_as_it_is_said() {
        assert_eq!((said(65_250, true), said(65_250, false)), ("1:05.25".into(), "1:05".into()));
        for ms in [0, 990, 65_250, 3_599_990] {
            assert_eq!(read(&said(ms, true)), Some(ms as u32));
        }
        assert_eq!((read("4,5"), read("x"), read("-1")), (Some(4500), None, None));
    }

    #[test]
    fn what_is_lent_is_gone_with_the_last_who_has_it() {
        let tone = tone(200);
        let (a, b) = (lend(&tone, "a.wav").unwrap(), lend(&tone, "b.wav").unwrap());
        assert_eq!(a.path, b.path);
        let path = a.path.clone();
        drop(a);
        assert!(path.exists());
        drop(b);
        assert!(!path.exists());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_sound_is_looked_into() {
        let file = lend(&tone(500), "a.wav").unwrap();
        assert_eq!(probe(&file.path), Some(Probe { ms: 500, video: false, size: (0, 0) }));
        assert!(still(&file.path, 0).is_none());
        let clip = Clip::open(&file.path.clone(), false, Some(file)).unwrap();
        assert!(!clip.playing() && !clip.failed());
    }
}
