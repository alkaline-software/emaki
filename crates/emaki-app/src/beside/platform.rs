//! The platform a panel beside another app runs on: the Mac's own, but for
//! its one window, which is drawn for the host and never on the screen
//! (`pane.rs`), and the pointer's shape, which is the host's to set.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use futures::channel::oneshot;
use gpui::*;

use super::{pane, say, Say};

pub struct Beside {
    inner: Rc<dyn Platform>,
    cursor: std::cell::Cell<Option<CursorStyle>>,
}

impl Beside {
    pub fn new(inner: Rc<dyn Platform>) -> Rc<Self> {
        Rc::new(Self { inner, cursor: Default::default() })
    }
}

/// The Mac's own answer to each of these, as it is.
macro_rules! the_macs {
    ($(fn $name:ident(&self $(, $arg:ident: $ty:ty)*) $(-> $ret:ty)?;)*) => {
        $(fn $name(&self $(, $arg: $ty)*) $(-> $ret)? { self.inner.$name($($arg),*) })*
    };
}

impl Platform for Beside {
    the_macs! {
        fn platform_info(&self) -> PlatformInfo;
        fn background_executor(&self) -> BackgroundExecutor;
        fn foreground_executor(&self) -> ForegroundExecutor;
        fn text_system(&self) -> Arc<dyn PlatformTextSystem>;
        fn run(&self, on_finish_launching: Box<dyn 'static + FnOnce()>);
        fn quit(&self);
        fn restart(&self, binary_path: Option<PathBuf>, arguments: Vec<OsString>);
        fn hide(&self);
        fn hide_other_apps(&self);
        fn unhide_other_apps(&self);
        fn displays(&self) -> Vec<Rc<dyn PlatformDisplay>>;
        fn primary_display(&self) -> Option<Rc<dyn PlatformDisplay>>;
        fn on_displays_changed(&self, callback: Box<dyn FnMut()>);
        fn window_appearance(&self) -> WindowAppearance;
        fn set_window_appearance(&self, appearance: Option<WindowAppearance>);
        fn open_url(&self, url: &str);
        fn on_open_urls(&self, callback: Box<dyn FnMut(Vec<String>)>);
        fn register_url_scheme(&self, url: &str) -> Task<Result<()>>;
        fn prompt_for_paths(&self, options: PathPromptOptions) -> oneshot::Receiver<Result<Option<Vec<PathBuf>>>>;
        fn prompt_for_new_path(&self, directory: &Path, suggested_name: Option<&str>) -> oneshot::Receiver<Result<Option<PathBuf>>>;
        fn can_select_mixed_files_and_dirs(&self) -> bool;
        fn reveal_path(&self, path: &Path);
        fn open_with_system(&self, path: &Path);
        fn on_quit(&self, callback: Box<dyn FnMut() -> bool>);
        fn on_reopen(&self, callback: Box<dyn FnMut()>);
        fn on_system_sleep(&self, callback: Box<dyn FnMut()>);
        fn on_system_wake(&self, callback: Box<dyn FnMut()>);
        fn set_menus(&self, menus: Vec<Menu>, keymap: &Keymap);
        fn get_menus(&self) -> Option<Vec<OwnedMenu>>;
        fn set_dock_menu(&self, menu: Vec<MenuItem>, keymap: &Keymap);
        fn on_app_menu_action(&self, callback: Box<dyn FnMut(&dyn Action)>);
        fn on_will_open_app_menu(&self, callback: Box<dyn FnMut()>);
        fn on_validate_app_menu_command(&self, callback: Box<dyn FnMut(&dyn Action) -> bool>);
        fn set_initial_windowing(&self, request: WindowingRequest);
        fn request_windowing(&self, request: WindowingRequest) -> Task<Result<()>>;
        fn set_activation_policy(&self, policy: ActivationPolicy);
        fn power_mode(&self) -> PowerMode;
        fn on_power_mode_change(&self, callback: Box<dyn FnMut()>);
        fn thermal_state(&self) -> ThermalState;
        fn on_thermal_state_change(&self, callback: Box<dyn FnMut()>);
        fn prevent_idle_sleep(&self, reason: &str) -> Task<Result<ActivityGuard>>;
        fn show_system_notification(&self, notification: SystemNotification);
        fn dismiss_system_notification(&self, tag: &str) -> Task<()>;
        fn on_system_notification_response(&self, callback: Box<dyn FnMut(SystemNotificationResponse)>);
        fn app_path(&self) -> Result<PathBuf>;
        fn path_for_auxiliary_executable(&self, name: &str) -> Result<PathBuf>;
        fn hide_cursor_until_mouse_moves(&self);
        fn is_cursor_visible(&self) -> bool;
        fn should_auto_hide_scrollbars(&self) -> bool;
        fn read_from_clipboard(&self) -> Option<ClipboardItem>;
        fn write_to_clipboard(&self, item: ClipboardItem);
        fn read_from_find_pasteboard(&self) -> Option<ClipboardItem>;
        fn write_to_find_pasteboard(&self, item: ClipboardItem);
        fn write_credentials(&self, url: &str, username: &str, password: &[u8]) -> Task<Result<()>>;
        fn read_credentials(&self, url: &str) -> Task<Result<Option<(String, Vec<u8>)>>>;
        fn delete_credentials(&self, url: &str) -> Task<Result<()>>;
        fn keyboard_layout(&self) -> Box<dyn PlatformKeyboardLayout>;
        fn keyboard_mapper(&self) -> Rc<dyn PlatformKeyboardMapper>;
        fn on_keyboard_layout_change(&self, callback: Box<dyn FnMut()>);
    }

    /// The host is the app in front; only a window of the Mac's that this
    /// one opened (a choice of files) is brought there.
    fn activate(&self, ignoring_other_apps: bool) {
        if self.inner.active_window().is_some() {
            self.inner.activate(ignoring_other_apps);
        }
    }

    fn active_window(&self) -> Option<AnyWindowHandle> {
        self.inner.active_window().or_else(pane::in_use)
    }

    fn window_stack(&self) -> Option<Vec<AnyWindowHandle>> {
        Some(self.inner.window_stack().into_iter().flatten().chain(pane::handle()).collect())
    }

    fn open_window(&self, handle: AnyWindowHandle, options: WindowParams) -> Result<Box<dyn PlatformWindow>> {
        if pane::handle().is_some() {
            return self.inner.open_window(handle, options);
        }
        Ok(Box::new(pane::Pane::new(handle, options.bounds.size, self.inner.primary_display(), self.inner.window_appearance())?))
    }

    fn set_cursor_style(&self, style: CursorStyle) {
        if self.cursor.replace(Some(style)) != Some(style) {
            say(Say::Cursor(cursor_name(style)));
        }
    }
}

/// The pointer's shapes by the names CSS has for them, which a host of any
/// age and make can take.
fn cursor_name(style: CursorStyle) -> &'static str {
    match style {
        CursorStyle::IBeam => "text",
        CursorStyle::IBeamCursorForVerticalLayout => "vertical-text",
        CursorStyle::Crosshair => "crosshair",
        CursorStyle::ClosedHand => "grabbing",
        CursorStyle::OpenHand => "grab",
        CursorStyle::PointingHand => "pointer",
        CursorStyle::ResizeLeft | CursorStyle::ResizeRight | CursorStyle::ResizeLeftRight => "ew-resize",
        CursorStyle::ResizeUp | CursorStyle::ResizeDown | CursorStyle::ResizeUpDown => "ns-resize",
        CursorStyle::ResizeUpLeftDownRight => "nwse-resize",
        CursorStyle::ResizeUpRightDownLeft => "nesw-resize",
        CursorStyle::ResizeColumn => "col-resize",
        CursorStyle::ResizeRow => "row-resize",
        CursorStyle::OperationNotAllowed => "not-allowed",
        CursorStyle::DragLink => "alias",
        CursorStyle::DragCopy => "copy",
        CursorStyle::ContextualMenu => "context-menu",
        _ => "default",
    }
}
