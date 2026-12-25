//! The panel's window: a window to gpui, and to the Mac nothing at all.
//! What is drawn in it goes into surfaces of graphics memory the host
//! shows as a part of its own window, and what the person does comes from
//! the host's words (`super::heard`).
//!
//! A frame is drawn when the display is due one and something has changed,
//! as any window of gpui's is. It goes into the surface least lately used
//! that the host shows no more (`IOSurfaceIsInUse`, which counts across
//! apps), and is said to the host once the graphics processor is done.

use std::cell::{Cell, RefCell};
use std::ffi::{c_char, c_void};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use gpui::*;
use gpui_platform_apple::metal_renderer::{InstanceBufferPool, MetalRenderer, SurfaceTexture};

use super::{say, Say};

/// How many surfaces go round: one shown, one on its way, one being
/// drawn, and one for a host a frame behind.
const SURFACES: usize = 4;

#[derive(Default)]
struct Callbacks {
    frame: Option<Box<dyn FnMut(RequestFrameOptions)>>,
    input: Option<Box<dyn FnMut(PlatformInput) -> DispatchEventResult>>,
    active: Option<Box<dyn FnMut(bool)>>,
    hover: Option<Box<dyn FnMut(bool)>>,
    resize: Option<Box<dyn FnMut(Size<Pixels>, f32)>>,
    appearance: Option<Box<dyn FnMut()>>,
}

struct Surface {
    memory: SurfaceRef,
    texture: SurfaceTexture,
    size: Size<DevicePixels>,
}

struct State {
    handle: AnyWindowHandle,
    display: Option<Rc<dyn PlatformDisplay>>,
    size: Cell<Size<Pixels>>,
    scale: Cell<f32>,
    appearance: Cell<WindowAppearance>,
    mouse: Cell<Point<Pixels>>,
    modifiers: Cell<Modifiers>,
    active: Cell<bool>,
    hovered: Cell<bool>,
    title: RefCell<String>,
    callbacks: RefCell<Callbacks>,
    input: RefCell<Option<PlatformInputHandler>>,
    renderer: RefCell<MetalRenderer>,
    /// The least lately used first.
    surfaces: RefCell<Vec<Surface>>,
    /// A frame was asked for with no surface free, and is still owed.
    owed: Cell<bool>,
    /// What the host was last told of the caret.
    caret: Cell<Option<Caret>>,
}

/// Whether words can be typed, and where the caret is, for the host's
/// input methods to put their choices at.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize)]
pub struct Caret {
    pub typing: bool,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

thread_local! {
    static PANE: RefCell<Option<Rc<State>>> = const { RefCell::new(None) };
}

fn pane() -> Option<Rc<State>> {
    PANE.with_borrow(|p| p.clone())
}

pub fn handle() -> Option<AnyWindowHandle> {
    pane().map(|p| p.handle)
}

/// The panel's window while the keyboard is in it.
pub fn in_use() -> Option<AnyWindowHandle> {
    pane().filter(|p| p.active.get()).map(|p| p.handle)
}

/// Run with one of the callbacks gpui gave, which it may take back or
/// call in on itself while it runs.
fn with<T: ?Sized, R>(pick: impl Fn(&mut Callbacks) -> &mut Option<Box<T>>, run: impl FnOnce(&mut T) -> R) -> Option<R> {
    let p = pane()?;
    let mut f = pick(&mut p.callbacks.borrow_mut()).take()?;
    let r = run(&mut f);
    let mut all = p.callbacks.borrow_mut();
    let place = pick(&mut all);
    if place.is_none() {
        *place = Some(f);
    }
    Some(r)
}

/// With what has the keyboard and takes words, when anything does.
fn with_input<R>(run: impl FnOnce(&mut PlatformInputHandler) -> R) -> Option<R> {
    let p = pane()?;
    let mut handler = p.input.borrow_mut().take()?;
    let r = run(&mut handler);
    let mut place = p.input.borrow_mut();
    if place.is_none() {
        *place = Some(handler);
    }
    Some(r)
}

// -- what the host says ------------------------------------------------------
// Each is called between gpui's updates, never inside one: gpui is asked
// for one in turn.

pub fn resize(size: Size<Pixels>, scale: f32) {
    let Some(p) = pane() else { return };
    if p.size.get() == size && p.scale.get() == scale {
        return;
    }
    p.size.set(size);
    p.scale.set(scale);
    p.renderer.borrow_mut().update_drawable_size(size.to_device_pixels(scale));
    with(|c| &mut c.resize, |f| f(size, scale));
    frame(true);
}

pub fn appearance(dark: bool) {
    let Some(p) = pane() else { return };
    let to = if dark { WindowAppearance::Dark } else { WindowAppearance::Light };
    if p.appearance.replace(to) != to {
        with(|c| &mut c.appearance, |f| f());
    }
}

pub fn focus(on: bool) {
    let Some(p) = pane() else { return };
    if p.active.replace(on) != on {
        with(|c| &mut c.active, |f| f(on));
    }
}

/// An event of the pointer's, or of the keyboard's that is no word.
pub fn input(event: PlatformInput) -> DispatchEventResult {
    let Some(p) = pane() else { return DispatchEventResult::default() };
    let over = match &event {
        PlatformInput::MouseMove(e) => Some((e.position, e.modifiers, true)),
        PlatformInput::MouseDown(e) => Some((e.position, e.modifiers, true)),
        PlatformInput::MouseUp(e) => Some((e.position, e.modifiers, true)),
        PlatformInput::Scroll(e) => Some((e.position, e.modifiers, true)),
        PlatformInput::MouseExited(e) => Some((e.position, e.modifiers, false)),
        PlatformInput::ModifiersChanged(e) => {
            p.modifiers.set(e.modifiers);
            None
        }
        _ => None,
    };
    if let Some((at, modifiers, inside)) = over {
        p.mouse.set(at);
        p.modifiers.set(modifiers);
        if p.hovered.replace(inside) != inside {
            with(|c| &mut c.hover, |f| f(inside));
        }
    }
    with(|c| &mut c.input, |f| f(event)).unwrap_or_default()
}

/// A key pressed: the page's and the bindings' first, and its character
/// typed where neither took it, as AppKit does it.
pub fn key(keystroke: Keystroke, held: bool) {
    let typed = keystroke.key_char.clone().filter(|c| !keystroke.modifiers.control && !keystroke.modifiers.platform && !keystroke.modifiers.function && !c.chars().any(char::is_control));
    let left = input(PlatformInput::KeyDown(KeyDownEvent { keystroke, is_held: held, prefer_character_input: false })).propagate;
    if let Some(typed) = typed.filter(|_| left) {
        text(&typed);
    }
}

/// Words from an input method, or dictated: put in as they are.
pub fn text(words: &str) {
    with_input(|i| i.replace_text_in_range(None, words));
}

/// Words an input method is still composing, and what of them is chosen,
/// counted in UTF-16 as it counts. None left is the composing given up.
pub fn mark(words: &str, chosen: Option<std::ops::Range<usize>>) {
    with_input(|i| i.replace_and_mark_text_in_range(None, words, chosen));
}

pub fn unmark() {
    with_input(|i| i.unmark_text());
}

/// Frames drawn, or not while the host has the panel put away.
pub fn shown(on: bool) {
    clock::run(on);
    if on {
        if let Some(p) = pane() {
            p.owed.set(true);
        }
    }
}

/// The display is due a frame: gpui draws one if anything has changed.
fn frame(force: bool) {
    let Some(p) = pane() else { return };
    let owed = p.owed.take();
    with(|c| &mut c.frame, |f| f(RequestFrameOptions { require_presentation: owed, force_render: force, ..Default::default() }));
    let caret = with_input(|i| {
        let b = i.ime_candidate_bounds().unwrap_or_default();
        Caret { typing: true, x: b.origin.x.into(), y: b.origin.y.into(), w: b.size.width.into(), h: b.size.height.into() }
    })
    .unwrap_or(Caret { typing: false, x: 0., y: 0., w: 0., h: 0. });
    if p.caret.replace(Some(caret)) != Some(caret) {
        say(Say::Caret(caret));
    }
}

// -- the window, as gpui knows it --------------------------------------------

pub struct Pane(Rc<State>);

impl Pane {
    pub fn new(handle: AnyWindowHandle, size: Size<Pixels>, display: Option<Rc<dyn PlatformDisplay>>, appearance: WindowAppearance) -> anyhow::Result<Self> {
        let mut renderer = MetalRenderer::new_offscreen(Arc::new(parking_lot::Mutex::new(InstanceBufferPool::default())))?;
        let scale = 2.;
        renderer.update_drawable_size(size.to_device_pixels(scale));
        let state = Rc::new(State {
            handle,
            display,
            size: Cell::new(size),
            scale: Cell::new(scale),
            appearance: Cell::new(appearance),
            mouse: Default::default(),
            modifiers: Default::default(),
            active: Cell::new(false),
            hovered: Cell::new(false),
            title: Default::default(),
            callbacks: Default::default(),
            input: Default::default(),
            renderer: RefCell::new(renderer),
            surfaces: Default::default(),
            owed: Cell::new(false),
            caret: Cell::new(None),
        });
        PANE.set(Some(state.clone()));
        clock::run(true);
        Ok(Self(state))
    }
}

impl Drop for Pane {
    fn drop(&mut self) {
        clock::run(false);
        PANE.set(None);
    }
}

impl State {
    /// The surface least lately used that the host is done with, made
    /// when there are too few of this size.
    fn free_surface(&self, size: Size<DevicePixels>) -> Option<Surface> {
        let mut all = self.surfaces.borrow_mut();
        // One of another size goes once the host shows it no more.
        all.retain(|s| s.size == size || s.memory.in_use());
        if let Some(at) = all.iter().position(|s| s.size == size && !s.memory.in_use()).filter(|_| all.iter().filter(|s| s.size == size).count() >= SURFACES) {
            return Some(all.remove(at));
        }
        if all.iter().filter(|s| s.size == size).count() >= SURFACES {
            return None;
        }
        let memory = SurfaceRef::new(size)?;
        // SAFETY: a surface just made, of this size and of four bytes a
        // pixel, which the texture keeps.
        let texture = unsafe { self.renderer.borrow().surface_texture(memory.0, size) }?;
        Some(Surface { memory, texture, size })
    }
}

impl raw_window_handle::HasWindowHandle for Pane {
    fn window_handle(&self) -> std::result::Result<raw_window_handle::WindowHandle<'_>, raw_window_handle::HandleError> {
        Err(raw_window_handle::HandleError::NotSupported)
    }
}

impl raw_window_handle::HasDisplayHandle for Pane {
    fn display_handle(&self) -> std::result::Result<raw_window_handle::DisplayHandle<'_>, raw_window_handle::HandleError> {
        Err(raw_window_handle::HandleError::NotSupported)
    }
}

impl PlatformWindow for Pane {
    fn bounds(&self) -> Bounds<Pixels> {
        Bounds { origin: Point::default(), size: self.0.size.get() }
    }
    fn is_maximized(&self) -> bool {
        false
    }
    fn window_bounds(&self) -> WindowBounds {
        WindowBounds::Windowed(self.bounds())
    }
    fn content_size(&self) -> Size<Pixels> {
        self.0.size.get()
    }
    // Its size is the host's.
    fn resize(&mut self, _: Size<Pixels>) {}
    fn scale_factor(&self) -> f32 {
        self.0.scale.get()
    }
    fn appearance(&self) -> WindowAppearance {
        self.0.appearance.get()
    }
    fn display(&self) -> Option<Rc<dyn PlatformDisplay>> {
        self.0.display.clone()
    }
    fn mouse_position(&self) -> Point<Pixels> {
        self.0.mouse.get()
    }
    fn modifiers(&self) -> Modifiers {
        self.0.modifiers.get()
    }
    fn capslock(&self) -> Capslock {
        Capslock::default()
    }
    fn set_input_handler(&mut self, handler: PlatformInputHandler) {
        *self.0.input.borrow_mut() = Some(handler);
    }
    fn take_input_handler(&mut self) -> Option<PlatformInputHandler> {
        self.0.input.borrow_mut().take()
    }
    // gpui draws the question itself where the system has none to put.
    fn prompt(&self, _: PromptLevel, _: &str, _: Option<&str>, _: &[PromptButton]) -> Option<futures::channel::oneshot::Receiver<usize>> {
        None
    }
    fn activate(&self) {
        say(Say::Focus(true));
    }
    fn is_active(&self) -> bool {
        self.0.active.get()
    }
    // Whether the host shows it is said by the clock's own switch (`clock::run`): to gpui it is always in sight.
    fn visibility(&self) -> WindowVisibility {
        WindowVisibility::Visible
    }
    fn is_hovered(&self) -> bool {
        self.0.hovered.get()
    }
    fn background_appearance(&self) -> WindowBackgroundAppearance {
        WindowBackgroundAppearance::Opaque
    }
    fn set_title(&mut self, title: &str) {
        *self.0.title.borrow_mut() = title.to_string();
    }
    fn get_title(&self) -> String {
        self.0.title.borrow().clone()
    }
    fn set_background_appearance(&self, _: WindowBackgroundAppearance) {}
    fn minimize(&self) {}
    fn zoom(&self) {}
    fn toggle_fullscreen(&self) {}
    fn is_fullscreen(&self) -> bool {
        false
    }
    fn on_request_frame(&self, f: Box<dyn FnMut(RequestFrameOptions)>) {
        self.0.callbacks.borrow_mut().frame = Some(f);
    }
    fn on_input(&self, f: Box<dyn FnMut(PlatformInput) -> DispatchEventResult>) {
        self.0.callbacks.borrow_mut().input = Some(f);
    }
    fn on_active_status_change(&self, f: Box<dyn FnMut(bool)>) {
        self.0.callbacks.borrow_mut().active = Some(f);
    }
    fn on_visibility_change(&self, _: Box<dyn FnMut(WindowVisibility)>) {}
    fn on_hover_status_change(&self, f: Box<dyn FnMut(bool)>) {
        self.0.callbacks.borrow_mut().hover = Some(f);
    }
    fn on_resize(&self, f: Box<dyn FnMut(Size<Pixels>, f32)>) {
        self.0.callbacks.borrow_mut().resize = Some(f);
    }
    fn on_moved(&self, _: Box<dyn FnMut()>) {}
    fn on_should_close(&self, _: Box<dyn FnMut() -> bool>) {}
    fn on_hit_test_window_control(&self, _: Box<dyn FnMut() -> Option<WindowControlArea>>) {}
    fn on_close(&self, _: Box<dyn FnOnce()>) {}
    /// The host's window goes from screen to screen, and says its scale.
    fn on_display_changed(&self, _: Box<dyn FnMut()>) {}
    fn on_appearance_changed(&self, f: Box<dyn FnMut()>) {
        self.0.callbacks.borrow_mut().appearance = Some(f);
    }
    fn draw(&self, scene: &Scene) {
        let size = self.0.size.get().to_device_pixels(self.0.scale.get());
        if size.width.0 <= 0 || size.height.0 <= 0 {
            return;
        }
        let Some(surface) = self.0.free_surface(size) else {
            self.0.owed.set(true);
            return;
        };
        let word = Say::Frame { surface: surface.memory.id(), scale: self.0.scale.get() };
        let drawn = self.0.renderer.borrow_mut().render_to_texture(scene, &surface.texture, size, move || say(word.clone()));
        if let Err(e) = drawn {
            eprintln!("emaki: beside: {e:#}");
        }
        self.0.surfaces.borrow_mut().push(surface);
    }
    fn sprite_atlas(&self) -> Arc<dyn PlatformAtlas> {
        self.0.renderer.borrow().sprite_atlas().clone()
    }
    fn is_subpixel_rendering_supported(&self) -> bool {
        false
    }
    fn gpu_specs(&self) -> Option<GpuSpecs> {
        None
    }
    fn update_ime_position(&self, _: Bounds<Pixels>) {}
}

// -- a surface another app can show ------------------------------------------

struct SurfaceRef(*mut c_void);

#[link(name = "IOSurface", kind = "framework")]
#[link(name = "CoreFoundation", kind = "framework")]
#[link(name = "CoreVideo", kind = "framework")]
extern "C" {
    static kIOSurfaceWidth: *const c_void;
    static kIOSurfaceHeight: *const c_void;
    static kIOSurfaceBytesPerElement: *const c_void;
    static kIOSurfacePixelFormat: *const c_void;
    static kCFTypeDictionaryKeyCallBacks: c_void;
    static kCFTypeDictionaryValueCallBacks: c_void;
    static kCFBooleanTrue: *const c_void;
    fn IOSurfaceCreate(properties: *const c_void) -> *mut c_void;
    fn IOSurfaceGetID(surface: *const c_void) -> u32;
    fn IOSurfaceIsInUse(surface: *const c_void) -> u8;
    fn CFRelease(object: *mut c_void);
    fn CFNumberCreate(alloc: *const c_void, kind: isize, value: *const c_void) -> *mut c_void;
    fn CFStringCreateWithCString(alloc: *const c_void, text: *const c_char, encoding: u32) -> *mut c_void;
    fn CFDictionaryCreate(alloc: *const c_void, keys: *const *const c_void, values: *const *const c_void, count: isize, key_calls: *const c_void, value_calls: *const c_void) -> *mut c_void;
}

impl SurfaceRef {
    /// Four bytes a pixel, blue first, found by its number from the
    /// host's process.
    fn new(size: Size<DevicePixels>) -> Option<Self> {
        const SINT32: isize = 3;
        const UTF8: u32 = 0x0800_0100;
        const BGRA: i32 = i32::from_be_bytes(*b"BGRA");
        // SAFETY: Core Foundation's own calls, each thing made let go of
        // once the dictionary holds it.
        unsafe {
            let number = |n: i32| CFNumberCreate(std::ptr::null(), SINT32, (&n as *const i32).cast());
            let global = CFStringCreateWithCString(std::ptr::null(), c"IOSurfaceIsGlobal".as_ptr(), UTF8);
            let keys: [*const c_void; 5] = [kIOSurfaceWidth, kIOSurfaceHeight, kIOSurfaceBytesPerElement, kIOSurfacePixelFormat, global];
            let numbers = [size.width.0, size.height.0, 4, BGRA].map(number);
            let values: [*const c_void; 5] = [numbers[0], numbers[1], numbers[2], numbers[3], kCFBooleanTrue];
            let properties = CFDictionaryCreate(std::ptr::null(), keys.as_ptr(), values.as_ptr(), keys.len() as isize, &kCFTypeDictionaryKeyCallBacks, &kCFTypeDictionaryValueCallBacks);
            let surface = IOSurfaceCreate(properties);
            CFRelease(properties);
            CFRelease(global);
            numbers.into_iter().for_each(|n| CFRelease(n));
            (!surface.is_null()).then_some(Self(surface))
        }
    }

    fn id(&self) -> u32 {
        // SAFETY: the surface is ours while this is.
        unsafe { IOSurfaceGetID(self.0) }
    }

    fn in_use(&self) -> bool {
        // SAFETY: as above.
        unsafe { IOSurfaceIsInUse(self.0) != 0 }
    }
}

impl Drop for SurfaceRef {
    fn drop(&mut self) {
        // SAFETY: made by `IOSurfaceCreate`, and let go of once.
        unsafe { CFRelease(self.0) }
    }
}

// -- the display's clock -----------------------------------------------------

/// A tick on the main thread each time the display is due a frame.
mod clock {
    use super::*;

    type Link = *mut c_void;
    type Tick = extern "C" fn(Link, *const c_void, *const c_void, u64, *mut u64, *mut c_void) -> i32;

    extern "C" {
        static _dispatch_main_q: c_void;
        fn dispatch_async_f(queue: *const c_void, context: *mut c_void, work: extern "C" fn(*mut c_void));
        fn CVDisplayLinkCreateWithActiveCGDisplays(link: *mut Link) -> i32;
        fn CVDisplayLinkSetOutputCallback(link: Link, tick: Tick, context: *mut c_void) -> i32;
        fn CVDisplayLinkStart(link: Link) -> i32;
        fn CVDisplayLinkStop(link: Link) -> i32;
        fn CVDisplayLinkIsRunning(link: Link) -> u8;
    }

    thread_local! {
        static LINK: Cell<Link> = const { Cell::new(std::ptr::null_mut()) };
    }

    /// A tick waits for the main thread: another before it has come is
    /// the same one.
    static WAITING: AtomicBool = AtomicBool::new(false);

    extern "C" fn tick(_: Link, _: *const c_void, _: *const c_void, _: u64, _: *mut u64, _: *mut c_void) -> i32 {
        if !WAITING.swap(true, Ordering::AcqRel) {
            // SAFETY: the main queue is the system's, and the work takes
            // nothing.
            unsafe { dispatch_async_f(&_dispatch_main_q, std::ptr::null_mut(), due) };
        }
        0
    }

    extern "C" fn due(_: *mut c_void) {
        WAITING.store(false, Ordering::Release);
        frame(false);
    }

    pub fn run(on: bool) {
        // SAFETY: one link, made once on the main thread and kept.
        unsafe {
            if LINK.get().is_null() {
                let mut link = std::ptr::null_mut();
                if CVDisplayLinkCreateWithActiveCGDisplays(&mut link) != 0 || link.is_null() {
                    eprintln!("emaki: beside: no display link");
                    return;
                }
                CVDisplayLinkSetOutputCallback(link, tick, std::ptr::null_mut());
                LINK.set(link);
            }
            match (on, CVDisplayLinkIsRunning(LINK.get()) != 0) {
                (true, false) => CVDisplayLinkStart(LINK.get()),
                (false, true) => CVDisplayLinkStop(LINK.get()),
                _ => 0,
            };
        }
    }
}
