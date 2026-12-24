use gpui::{AnyWindowHandle, Context, Pixels, Task, px};
use instant::Duration;

static INTERVAL: Duration = Duration::from_millis(500);
static PAUSE_DELAY: Duration = Duration::from_millis(300);

// On Windows, Linux, we should use integer to avoid blurry cursor.
#[cfg(not(target_os = "macos"))]
pub(super) const CURSOR_WIDTH: Pixels = px(2.);
#[cfg(target_os = "macos")]
pub(super) const CURSOR_WIDTH: Pixels = px(1.5);
/// The caret's height, as a share of the size of the words. (Studio addition.)
pub(super) const CARET: f32 = 1.2;

/// To manage the Input cursor blinking.
///
/// It will start blinking with a interval of 500ms.
/// Every loop will notify the view to update the `visible`, and Input will observe this update to touch repaint.
///
/// The input painter will check if this in visible state, then it will draw the cursor.
///
/// A turn of the blink paints the caret again by itself, where the painter has
/// said which window it is in (`painted_in`): told to the view, it had the
/// window laid out and painted whole twice a second. (Studio addition.)
pub(crate) struct BlinkCursor {
    visible: bool,
    paused: bool,
    epoch: usize,
    window: Option<AnyWindowHandle>,

    _task: Task<()>,
}

impl BlinkCursor {
    pub(crate) fn new() -> Self {
        Self {
            visible: false,
            paused: false,
            epoch: 0,
            window: None,
            _task: Task::ready(()),
        }
    }

    /// Start the blinking
    pub(crate) fn start(&mut self, cx: &mut Context<Self>) {
        self.blink(self.epoch, cx);
    }

    pub(crate) fn stop(&mut self, cx: &mut Context<Self>) {
        self.epoch = 0;
        cx.notify();
    }

    /// The caret is painted as what is live in this window
    /// (`Window::paint_live`).
    pub(crate) fn painted_in(&mut self, window: AnyWindowHandle) {
        self.window = Some(window);
    }

    fn next_epoch(&mut self) -> usize {
        self.epoch += 1;
        self.epoch
    }

    fn blink(&mut self, epoch: usize, cx: &mut Context<Self>) {
        if self.paused || epoch != self.epoch {
            self.visible = true;
            return;
        }

        self.visible = !self.visible;
        cx.notify();

        self.wait(cx);
    }

    /// Schedule the next blink
    fn wait(&mut self, cx: &mut Context<Self>) {
        let epoch = self.next_epoch();
        self._task = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(INTERVAL).await;
            if let Some(this) = this.upgrade() {
                this.update(cx, |this, cx| this.turn(epoch, cx));
            }
        });
    }

    /// The blink's next turn, off its clock. Behind another app's window the
    /// caret is not drawn, and the clock stops until the window is in front
    /// again. (Studio addition.)
    fn turn(&mut self, epoch: usize, cx: &mut Context<Self>) {
        let Some(window) = self.window.filter(|_| !self.paused && epoch == self.epoch) else {
            return self.blink(epoch, cx);
        };
        let this = cx.weak_entity();
        let front = window.update(cx, |_, window, _| {
            let front = window.is_window_active();
            if front {
                window.request_live_step(move |fits, _, cx| {
                    if !fits {
                        let _ = this.update(cx, |_, cx| cx.notify());
                    }
                });
            }
            front
        });
        match front {
            Ok(true) => {
                self.visible = !self.visible;
                self.wait(cx);
            }
            Ok(false) => self.visible = false,
            Err(_) => self.blink(epoch, cx),
        }
    }

    pub(crate) fn visible(&self) -> bool {
        // Keep showing the cursor if paused
        self.paused || self.visible
    }

    /// Pause the blinking, and delay 500ms to resume the blinking.
    pub(crate) fn pause(&mut self, cx: &mut Context<Self>) {
        self.paused = true;
        self.visible = true;
        cx.notify();

        // delay 500ms to start the blinking
        let epoch = self.next_epoch();
        self._task = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(PAUSE_DELAY).await;

            if let Some(this) = this.upgrade() {
                this.update(cx, |this, cx| {
                    this.paused = false;
                    this.blink(epoch, cx);
                });
            }
        });
    }
}
