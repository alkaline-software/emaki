//! iOS Platform implementation.
//!
//! This implements the Platform trait for iOS using UIKit.
//! Key differences from macOS:
//! - Uses UIApplication instead of NSApplication
//! - No menu bar (iOS apps don't have traditional menus)
//! - No windowed mode (iOS apps are always fullscreen on their display)
//! - Touch-based input instead of mouse
//! - System keyboard handling differs significantly

use super::{CallbackSlot, application::IosApplicationState};
use super::{IosDisplay, IosWindow};
use anyhow::anyhow;
use block2::RcBlock;
use futures::{
    StreamExt,
    channel::{mpsc, oneshot},
};
use gpui::{
    Action, AnyWindowHandle, AppLifecyclePhase, BackgroundExecutor, ClipboardEntry,
    ClipboardItem, ClipboardKinds, ClipboardString, CursorStyle,
    DummyKeyboardMapper, ForegroundExecutor, Image, ImageFormat, Keymap, Menu, MenuItem, PathPromptOptions, Platform,
    PlatformDisplay, PlatformKeyboardLayout, PlatformKeyboardMapper, PlatformTextSystem,
    PlatformWindow, PowerMode, Result, Task, ThermalState, WindowAppearance, WindowParams,
};
use gpui_platform_apple::{
    AppleDispatcher, keychain, main_thread_marker,
    process_info::{self, ProcessInfoObserver},
};
use objc2::{
    MainThreadOnly,
    rc::Retained,
    runtime::{AnyObject, ProtocolObject},
};
use objc2_foundation::{
    NSArray, NSBundle, NSData, NSDictionary, NSNotification, NSNotificationCenter, NSObjectProtocol, NSString, NSURL,
};
use objc2_ui_kit::{
    UIApplication, UIImage, UIPasteboard, UIScreenModeDidChangeNotification, UITraitEnvironment,
    UIUserInterfaceStyle, UIViewController,
};
#[allow(deprecated)]
// Match UIScreen enumeration, including displays without a connected scene.
use objc2_ui_kit::{UIScreenDidConnectNotification, UIScreenDidDisconnectNotification};
use std::{
    cell::RefCell,
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
};

/// (Studio addition.) What an app says of its own words, by the names the Mac's
/// backend has for it, and the hash of the words it was said of.
const TEXT_HASH: &str = "zed-text-hash";
const METADATA: &str = "zed-metadata";

fn metadata_of(pasteboard: &UIPasteboard, text: &str) -> Option<String> {
    let kinds = NSArray::from_retained_slice(&[NSString::from_str(METADATA)]);
    if !pasteboard.containsPasteboardTypes(&kinds) {
        return None;
    }
    let read = |kind: &str| pasteboard.dataForPasteboardType(&NSString::from_str(kind)).map(|data| data.to_vec());
    let hash = u64::from_be_bytes(read(TEXT_HASH)?.try_into().ok()?);
    if hash != ClipboardString::text_hash(text) {
        return None;
    }
    String::from_utf8(read(METADATA)?).ok()
}

/// (Studio addition.) The system's name for a kind of picture.
fn kind_of(format: ImageFormat) -> Option<&'static str> {
    Some(match format {
        ImageFormat::Png => "public.png",
        ImageFormat::Jpeg => "public.jpeg",
        ImageFormat::Gif => "com.compuserve.gif",
        ImageFormat::Webp => "org.webmproject.webp",
        ImageFormat::Svg => "public.svg-image",
        ImageFormat::Bmp => "com.microsoft.bmp",
        ImageFormat::Tiff => "public.tiff",
        _ => return None,
    })
}

/// (Studio addition.) A photo's own kinds, which a photo copied by itself has
/// alone, and which are no image by `hasImages`. Asked with nothing read.
fn photo_on(pasteboard: &UIPasteboard) -> Option<&'static str> {
    ["public.heic", "public.heif", "public.tiff"].into_iter().find(|kind| {
        let kinds = NSArray::from_retained_slice(&[NSString::from_str(kind)]);
        pasteboard.containsPasteboardTypes(&kinds)
    })
}

/// Whether there are words or a picture to paste, with nothing read.
pub(super) fn has_something_to_paste() -> bool {
    let pasteboard = UIPasteboard::generalPasteboard();
    unsafe { pasteboard.hasStrings() || has_picture(&pasteboard) }
}

fn has_picture(pasteboard: &UIPasteboard) -> bool {
    photo_on(pasteboard).is_some() || unsafe { pasteboard.hasImages() }
}

/// (Studio addition.) The picture on the pasteboard, in the bytes it was copied
/// in where gpui has a name for their kind, and else, a photo's HEIC among them,
/// as a JPEG of it. Kept until something else is copied: a menu asks what there
/// is to paste each time it opens, and a photo is some megabytes.
fn copied_picture(pasteboard: &UIPasteboard) -> Option<ClipboardItem> {
    thread_local! {
        static LAST: RefCell<Option<(isize, Option<ClipboardItem>)>> = const { RefCell::new(None) };
    }
    if !has_picture(pasteboard) {
        return None;
    }
    let count = unsafe { pasteboard.changeCount() };
    if let Some((_, item)) = LAST.with_borrow(|last| last.clone().filter(|(at, _)| *at == count)) {
        return item;
    }
    let kept = [ImageFormat::Png, ImageFormat::Jpeg, ImageFormat::Gif, ImageFormat::Webp];
    let as_copied = kept.into_iter().find_map(|format| {
        let data = pasteboard.dataForPasteboardType(&NSString::from_str(kind_of(format)?))?;
        Some((format, data.to_vec()))
    });
    let picture = as_copied.or_else(|| {
        let read = photo_on(pasteboard).and_then(|kind| {
            UIImage::imageWithData(&*pasteboard.dataForPasteboardType(&NSString::from_str(kind))?)
        });
        let image = read.or_else(|| unsafe { pasteboard.image() })?;
        let data = image.jpeg_representation(0.92)?;
        Some((ImageFormat::Jpeg, data.to_vec()))
    });
    let item = picture
        .filter(|(_, bytes)| !bytes.is_empty())
        .map(|(format, bytes)| ClipboardItem::new_image(&Image::from_bytes(format, bytes)));
    LAST.set(Some((count, item.clone())));
    item
}

pub struct IosPlatform(Rc<IosPlatformState>);

pub(crate) struct IosPlatformState {
    pub(super) application: IosApplicationState,
    background_executor: BackgroundExecutor,
    foreground_executor: ForegroundExecutor,
    text_system: Arc<dyn PlatformTextSystem>,
    thermal_observer: RefCell<Option<ProcessInfoObserver>>,
    power_mode_observer: RefCell<Option<ProcessInfoObserver>>,
    display_observers: RefCell<Vec<Retained<ProtocolObject<dyn NSObjectProtocol>>>>,
    display_task: RefCell<Option<Task<()>>>,
    displays_changed_callback: CallbackSlot<Box<dyn FnMut()>>,
}

impl Default for IosPlatform {
    fn default() -> Self {
        Self::new()
    }
}

impl IosPlatform {
    pub fn new() -> Self {
        let dispatcher = Arc::new(AppleDispatcher::new());

        let text_system: Arc<dyn PlatformTextSystem> =
            Arc::new(gpui_platform_apple::AppleTextSystem::new());

        let state = Rc::new(IosPlatformState {
            application: IosApplicationState::default(),
            background_executor: BackgroundExecutor::new(dispatcher.clone()),
            foreground_executor: ForegroundExecutor::new(dispatcher),
            text_system,
            thermal_observer: RefCell::new(None),
            power_mode_observer: RefCell::new(None),
            display_observers: RefCell::new(Vec::new()),
            display_task: RefCell::new(None),
            displays_changed_callback: CallbackSlot::default(),
        });
        let (sender, mut receiver) = mpsc::unbounded();
        let block = RcBlock::new(move |_: std::ptr::NonNull<NSNotification>| {
            if sender.unbounded_send(()).is_err() {
                log::debug!("display observer stopped before notification delivery");
            }
        });
        // UIKit may deliver these synchronously. Defer entering GPUI until the
        // current native callback has unwound, as with thermal notifications.
        #[allow(deprecated)] // Screen enumeration is independent of our single connected scene.
        unsafe {
            for name in [
                UIScreenDidConnectNotification,
                UIScreenDidDisconnectNotification,
                UIScreenModeDidChangeNotification,
            ] {
                let observer = NSNotificationCenter::defaultCenter()
                    .addObserverForName_object_queue_usingBlock(Some(name), None, None, &block);
                state.display_observers.borrow_mut().push(observer);
            }
        }
        let weak_state = Rc::downgrade(&state);
        let task = state.foreground_executor.spawn(async move {
            while receiver.next().await.is_some() {
                if let Some(state) = weak_state.upgrade() {
                    state.displays_changed_callback.with(|callback| callback());
                }
            }
        });
        state.display_task.replace(Some(task));
        Self(state)
    }

    fn root_view_controller(&self) -> Option<Retained<UIViewController>> {
        let window = if let Some(scene) = self.0.application.window_scene() {
            let windows = scene.windows();
            windows
                .iter()
                .find(|window| window.isKeyWindow())
                .or_else(|| windows.firstObject())
        } else {
            // Legacy hosts can create a GPUI window without supplying a scene.
            #[allow(deprecated)]
            UIApplication::sharedApplication(
                main_thread_marker().expect("UIKit requires the main thread"),
            )
            .keyWindow()
        }?;
        window.rootViewController()
    }

    fn presented_view_controller(&self) -> Option<Retained<UIViewController>> {
        let mut view_controller = self.root_view_controller()?;
        while let Some(presented) = view_controller.presentedViewController() {
            view_controller = presented;
        }
        Some(view_controller)
    }

    fn dismiss_presented_browser(&self) {
        let mut view_controller = match self.root_view_controller() {
            Some(view_controller) => view_controller,
            None => return,
        };

        loop {
            let Some(presented) = view_controller.presentedViewController() else {
                return;
            };

            if presented.downcast_ref::<SFSafariViewController>().is_some() {
                presented.dismissViewControllerAnimated_completion(true, None);
                return;
            }

            view_controller = presented;
        }
    }

    fn open_url_with_system(url: &NSURL) {
        unsafe {
            let app = UIApplication::sharedApplication(
                main_thread_marker().expect("UIKit requires the main thread"),
            );
            app.openURL_options_completionHandler(url, &NSDictionary::new(), None);
        }
    }
}

/// A simple iOS keyboard layout.
struct IosKeyboardLayout;

impl PlatformKeyboardLayout for IosKeyboardLayout {
    fn id(&self) -> &str {
        "ios-default"
    }

    fn name(&self) -> &str {
        "iOS Default"
    }
}

impl Platform for IosPlatform {
    fn platform_info(&self) -> gpui::PlatformInfo {
        gpui::PlatformInfo {
            os: gpui::OperatingSystem::Ios,
            target: gpui::PlatformTarget::Native,
        }
    }

    fn on_displays_changed(&self, callback: Box<dyn FnMut()>) {
        self.0.displays_changed_callback.set(callback);
    }

    fn background_executor(&self) -> BackgroundExecutor {
        self.0.background_executor.clone()
    }

    fn foreground_executor(&self) -> ForegroundExecutor {
        self.0.foreground_executor.clone()
    }

    fn text_system(&self) -> Arc<dyn PlatformTextSystem> {
        self.0.text_system.clone()
    }

    // (Studio addition.) A touch is a pan once it has gone ten points, as
    // UIKit's own scroll views have it. Upstream gives no tuning, so GPUI's
    // default of eight held, under which a thumb's tap that rolled a little
    // was read as a pan and pressed nothing.
    fn gestures(&self) -> Option<Rc<dyn gpui::PlatformGestures>> {
        struct Touch;
        impl gpui::PlatformGestures for Touch {
            fn tuning(&self) -> gpui::GestureTuning {
                gpui::GestureTuning { touch_slop: gpui::px(10.), ..gpui::GestureTuning::default() }
            }
        }
        Some(Rc::new(Touch))
    }

    fn run(&self, on_finish_launching: Box<dyn 'static + FnOnce()>) {
        super::application::run(&self.0, on_finish_launching);
    }

    fn quit(&self) {
        // iOS apps cannot programmatically quit - they can only be terminated by the user
        // or the system. We can suspend to background though.
        log::warn!("iOS apps cannot programmatically quit");
    }

    fn restart(&self, _binary_path: Option<PathBuf>, _arguments: Vec<std::ffi::OsString>) {
        // iOS apps cannot restart themselves
        log::warn!("iOS apps cannot restart themselves");
    }

    fn activate(&self, _ignoring_other_apps: bool) {
        self.dismiss_presented_browser();
    }

    fn hide(&self) {
        // iOS apps cannot hide themselves
    }

    fn hide_other_apps(&self) {
        // Not applicable on iOS
    }

    fn unhide_other_apps(&self) {
        // Not applicable on iOS
    }

    fn displays(&self) -> Vec<Rc<dyn PlatformDisplay>> {
        IosDisplay::all()
            .map(|display| Rc::new(display) as Rc<dyn PlatformDisplay>)
            .collect()
    }

    fn primary_display(&self) -> Option<Rc<dyn PlatformDisplay>> {
        Some(Rc::new(IosDisplay::main()))
    }

    fn active_window(&self) -> Option<AnyWindowHandle> {
        // iOS typically has one active window
        // This would need to track the current key window
        None
    }

    fn open_window(
        &self,
        handle: AnyWindowHandle,
        options: WindowParams,
    ) -> anyhow::Result<Box<dyn PlatformWindow>> {
        let window = Box::new(IosWindow::new(handle, options, &self.0)?);
        window.register();
        Ok(window)
    }

    fn window_appearance(&self) -> WindowAppearance {
        unsafe {
            let Some(controller) = self.root_view_controller() else {
                return WindowAppearance::Light;
            };
            match controller.traitCollection().userInterfaceStyle() {
                UIUserInterfaceStyle::Dark => WindowAppearance::Dark,
                _ => WindowAppearance::Light,
            }
        }
    }

    fn open_url(&self, url: &str) {
        unsafe {
            let Some(native_url) = NSURL::URLWithString(&NSString::from_str(url)) else {
                log::error!("GPUI iOS: Could not parse URL: {url}");
                return;
            };

            if url.starts_with("https://") || url.starts_with("http://") {
                if let Some(view_controller) = self.presented_view_controller() {
                    let browser = SFSafariViewController::init_with_url(
                        SFSafariViewController::alloc(view_controller.mtm()),
                        &native_url,
                    );
                    view_controller.presentViewController_animated_completion(&browser, true, None);
                    return;
                }
            }

            Self::open_url_with_system(&native_url);
        }
    }

    fn on_open_urls(&self, callback: Box<dyn FnMut(Vec<String>)>) {
        self.0.application.open_urls.set(callback);
    }

    fn register_url_scheme(&self, _url: &str) -> Task<Result<()>> {
        // URL schemes on iOS are registered in Info.plist, not programmatically
        Task::ready(Ok(()))
    }

    fn prompt_for_paths(
        &self,
        _options: PathPromptOptions,
    ) -> oneshot::Receiver<Result<Option<Vec<PathBuf>>>> {
        let (tx, rx) = oneshot::channel();
        if tx
            .send(Err(anyhow!("File picker not yet implemented for iOS")))
            .is_err()
        {
            log::debug!("GPUI iOS: File picker receiver was dropped");
        }
        rx
    }

    fn prompt_for_new_path(
        &self,
        _directory: &Path,
        _suggested_name: Option<&str>,
    ) -> oneshot::Receiver<Result<Option<PathBuf>>> {
        let (tx, rx) = oneshot::channel();
        if tx
            .send(Err(anyhow!("Save dialog not yet implemented for iOS")))
            .is_err()
        {
            log::debug!("GPUI iOS: Save dialog receiver was dropped");
        }
        rx
    }

    fn can_select_mixed_files_and_dirs(&self) -> bool {
        false
    }

    fn reveal_path(&self, _path: &Path) {
        // iOS doesn't have a file manager like Finder
    }

    fn open_with_system(&self, _path: &Path) {
        // Would use UIDocumentInteractionController or UIActivityViewController
    }

    fn on_quit(&self, mut callback: Box<dyn FnMut() -> bool>) {
        self.0.application.quit.set(Box::new(move || {
            // UIKit's termination notification cannot be vetoed.
            callback();
        }));
    }

    fn on_reopen(&self, _callback: Box<dyn FnMut()>) {
        // iOS handles app reopening through scene lifecycle
    }

    fn on_system_wake(&self, _callback: Box<dyn FnMut()>) {}

    fn on_system_sleep(&self, _callback: Box<dyn FnMut()>) {}

    fn prevent_idle_sleep(&self, _reason: &str) -> Task<Result<gpui::ActivityGuard>> {
        Task::ready(Err(anyhow!(
            "Idle sleep prevention is not implemented for iOS"
        )))
    }

    fn on_app_lifecycle(&self, callback: Box<dyn FnMut(AppLifecyclePhase)>) {
        self.0.application.app_lifecycle.set(callback);
    }

    fn on_memory_warning(&self, callback: Box<dyn FnMut()>) {
        self.0.application.memory_warning.set(callback);
    }

    fn set_menus(&self, _menus: Vec<Menu>, _keymap: &Keymap) {
        // iOS doesn't have a menu bar
        // Could potentially integrate with UIMenuBuilder for context menus
    }

    fn set_dock_menu(&self, _menu: Vec<MenuItem>, _keymap: &Keymap) {
        // iOS doesn't have a dock menu
    }

    fn on_app_menu_action(&self, _callback: Box<dyn FnMut(&dyn Action)>) {
        // Not applicable on iOS
    }

    fn on_will_open_app_menu(&self, _callback: Box<dyn FnMut()>) {
        // Not applicable on iOS
    }

    fn on_validate_app_menu_command(&self, _callback: Box<dyn FnMut(&dyn Action) -> bool>) {
        // Not applicable on iOS
    }

    fn app_path(&self) -> Result<PathBuf> {
        Ok(PathBuf::from(
            NSBundle::mainBundle().bundlePath().to_string(),
        ))
    }

    fn path_for_auxiliary_executable(&self, name: &str) -> Result<PathBuf> {
        let app_path = self.app_path()?;
        Ok(app_path.join(name))
    }

    fn set_cursor_style(&self, _style: CursorStyle) {
        // iOS doesn't have visible cursors (except for Apple Pencil hover on iPad)
    }

    fn hide_cursor_until_mouse_moves(&self) {}

    fn is_cursor_visible(&self) -> bool {
        false
    }

    fn should_auto_hide_scrollbars(&self) -> bool {
        true // iOS always auto-hides scrollbars
    }

    fn write_to_clipboard(&self, item: ClipboardItem) {
        let pasteboard = UIPasteboard::generalPasteboard();
        let picture = item.entries().iter().find_map(|entry| match entry {
            ClipboardEntry::Image(image) => Some((kind_of(image.format)?, image)),
            _ => None,
        });
        let metadata = item.entries().iter().find_map(|entry| match entry {
            ClipboardEntry::String(words) => words.metadata.as_ref(),
            _ => None,
        });
        let text = item.text();
        if picture.is_none() && metadata.is_none() {
            if let Some(text) = text {
                unsafe { pasteboard.setString(Some(&NSString::from_str(&text))) };
            }
            return;
        }
        // (Studio addition.) A picture, and the words that stand for it here
        // beside it as another form of the one thing: an app takes the form it
        // can show. And what the app says of its own words, as on a Mac. Upstream
        // writes the words alone.
        let mut kinds = Vec::new();
        let mut forms: Vec<Retained<AnyObject>> = Vec::new();
        if let Some((kind, image)) = picture {
            kinds.push(NSString::from_str(kind));
            forms.push(NSData::with_bytes(&image.bytes).into());
        }
        if let Some(text) = text.filter(|text| !text.is_empty()) {
            if let Some(metadata) = metadata {
                let hash = ClipboardString::text_hash(&text).to_be_bytes();
                kinds.extend([TEXT_HASH, METADATA].map(NSString::from_str));
                forms.push(NSData::with_bytes(&hash).into());
                forms.push(NSData::with_bytes(metadata.as_bytes()).into());
            }
            kinds.push(NSString::from_str("public.utf8-plain-text"));
            forms.push(NSString::from_str(&text).into());
        }
        let kinds: Vec<&NSString> = kinds.iter().map(|kind| &**kind).collect();
        let forms = NSDictionary::from_retained_objects(&kinds, &forms);
        unsafe { pasteboard.setItems(&NSArray::from_retained_slice(&[forms])) };
    }

    fn read_from_clipboard(&self) -> Option<ClipboardItem> {
        let pasteboard = UIPasteboard::generalPasteboard();
        if let Some(text) = unsafe { pasteboard.string() } {
            let text = text.to_string();
            return Some(match metadata_of(&pasteboard, &text) {
                Some(metadata) => ClipboardItem::new_string_with_metadata(text, metadata),
                None => ClipboardItem::new_string(text),
            });
        }
        copied_picture(&pasteboard)
    }

    // (Studio addition.) Asked of the pasteboard with nothing on it read, so the
    // system asks nobody for leave as a menu opens.
    fn clipboard_kinds(&self) -> ClipboardKinds {
        let pasteboard = UIPasteboard::generalPasteboard();
        ClipboardKinds {
            text: unsafe { pasteboard.hasStrings() },
            other: has_picture(&pasteboard),
        }
    }

    fn write_credentials(&self, url: &str, username: &str, password: &[u8]) -> Task<Result<()>> {
        let url = url.to_string();
        let username = username.to_string();
        let password = password.to_vec();
        self.background_executor()
            .spawn(async move { Ok(keychain::write_credentials(&url, &username, &password)?) })
    }

    fn read_credentials(&self, url: &str) -> Task<Result<Option<(String, Vec<u8>)>>> {
        let url = url.to_string();
        self.background_executor()
            .spawn(async move { Ok(keychain::read_credentials(&url)?) })
    }

    fn delete_credentials(&self, url: &str) -> Task<Result<()>> {
        let url = url.to_string();
        self.background_executor()
            .spawn(async move { Ok(keychain::delete_credentials(&url)?) })
    }

    fn on_keyboard_layout_change(&self, _callback: Box<dyn FnMut()>) {
        // iOS handles keyboard layout changes differently
    }

    fn thermal_state(&self) -> ThermalState {
        process_info::thermal_state()
    }

    fn on_thermal_state_change(&self, callback: Box<dyn FnMut()>) {
        let observer = process_info::observe_thermal_state(&self.0.foreground_executor, callback);
        self.0.thermal_observer.replace(Some(observer));
    }

    fn power_mode(&self) -> PowerMode {
        process_info::power_mode()
    }

    fn on_power_mode_change(&self, callback: Box<dyn FnMut()>) {
        let observer = process_info::observe_power_mode(&self.0.foreground_executor, callback);
        self.0.power_mode_observer.replace(Some(observer));
    }

    fn keyboard_layout(&self) -> Box<dyn PlatformKeyboardLayout> {
        Box::new(IosKeyboardLayout)
    }

    fn keyboard_mapper(&self) -> Rc<dyn PlatformKeyboardMapper> {
        Rc::new(DummyKeyboardMapper)
    }
}

impl Drop for IosPlatformState {
    fn drop(&mut self) {
        for observer in self.display_observers.get_mut().drain(..) {
            unsafe { NSNotificationCenter::defaultCenter().removeObserver(observer.as_ref()) };
        }
    }
}

// objc2-safari-services 0.3.2 only includes the macOS SafariServices API.
// Keep the missing iOS initializer typed here until the generated crate includes it.
#[link(name = "SafariServices", kind = "framework")]
unsafe extern "C" {}

objc2::extern_class!(
    #[unsafe(super(
        UIViewController,
        objc2_ui_kit::UIResponder,
        objc2_foundation::NSObject
    ))]
    #[thread_kind = MainThreadOnly]
    struct SFSafariViewController;
);

impl SFSafariViewController {
    objc2::extern_methods!(
        #[unsafe(method(initWithURL:))]
        #[unsafe(method_family = init)]
        unsafe fn init_with_url(this: objc2::rc::Allocated<Self>, url: &NSURL) -> Retained<Self>;
    );
}
