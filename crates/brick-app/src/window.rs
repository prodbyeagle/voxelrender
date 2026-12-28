//! The AppKit window and event loop. All AppKit use lives in this file.

use crate::input::{Input, key};
use brick_sys::ffi::{self, NSDefaultRunLoopMode, Point, Rect, Size};
use brick_sys::{Id, Obj, class, msg, nsstring, sel, string_from, while_tracking};
use std::cell::RefCell;

const ACTIVATION_POLICY_REGULAR: isize = 0;
const BACKING_STORE_BUFFERED: usize = 2;
/// Titled, closable, miniaturizable, resizable.
const STYLE_MASK: usize = 0b1111;
/// Gives the window its own space when the green button is clicked.
const FULL_SCREEN_PRIMARY: usize = 1 << 7;
const OCCLUSION_STATE_VISIBLE: usize = 1 << 1;
/// How far one notch of a mouse wheel scrolls.
pub const POINTS_PER_LINE: f64 = 56.0;
const MODIFIER_SHIFT: usize = 1 << 17;
const MODIFIER_COMMAND: usize = 1 << 20;
/// Clicks this close to the edge, in points, resize the window instead of capturing the mouse.
const RESIZE_MARGIN: f64 = 6.0;

mod event {
    pub const LEFT_DOWN: usize = 1;
    pub const LEFT_UP: usize = 2;
    pub const RIGHT_DOWN: usize = 3;
    pub const RIGHT_UP: usize = 4;
    pub const MOVED: usize = 5;
    pub const LEFT_DRAGGED: usize = 6;
    pub const RIGHT_DRAGGED: usize = 7;
    pub const KEY_DOWN: usize = 10;
    pub const KEY_UP: usize = 11;
    pub const FLAGS_CHANGED: usize = 12;
    pub const SCROLL: usize = 22;
    pub const OTHER_DOWN: usize = 25;
    pub const OTHER_UP: usize = 26;
    pub const OTHER_DRAGGED: usize = 27;
}

/// Whoever the events are for.
pub trait Host {
    fn events(&mut self) -> (&mut Window, &mut Input);
    /// Makes one frame.
    fn frame(&mut self);
}

pub struct Window {
    app: Obj,
    window: Obj,
    view: Obj,
    captured: bool,
    quit: bool,
    /// Whether clicks capture the mouse.
    pub captures_clicks: bool,
}

impl Window {
    /// Opens a window showing `layer`. Must run on the main thread.
    pub fn open(title: &str, width: u32, height: u32, layer: &Obj) -> Self {
        unsafe {
            let app = Obj::retain(msg![class(c"NSApplication"), sel::shared_application(); Id])
                .expect("no NSApplication");
            msg![app.id(), sel::set_activation_policy(), ACTIVATION_POLICY_REGULAR => isize; bool];
            msg![app.id(), sel::finish_launching(); ()];

            let frame = Rect {
                origin: Point::default(),
                size: Size {
                    width: width.into(),
                    height: height.into(),
                },
            };
            let window = msg![class(c"NSWindow"), sel::alloc(); Id];
            let window = msg![window, sel::init_window(), frame => Rect, STYLE_MASK => usize,
                BACKING_STORE_BUFFERED => usize, false => bool; Id];
            let window = Obj::from_owned(window).expect("window creation failed");
            // We hold our own reference, so closing must not release one as well.
            msg![window.id(), sel::set_released_when_closed(), false => bool; ()];
            msg![window.id(), sel::set_accepts_mouse_moved_events(), true => bool; ()];

            msg![window.id(), sel::set_collection_behavior(), FULL_SCREEN_PRIMARY => usize; ()];

            let view = Obj::retain(msg![window.id(), sel::content_view(); Id]).expect("no view");
            // Layer first, then wantsLayer: this order makes the view host our layer.
            msg![view.id(), sel::set_layer(), layer.id() => Id; ()];
            msg![view.id(), sel::set_wants_layer(), true => bool; ()];

            let this = Self {
                app,
                window,
                view,
                captured: false,
                quit: false,
                captures_clicks: true,
            };
            this.set_title(title);
            msg![this.window.id(), sel::center(); ()];
            msg![this.window.id(), sel::make_key_and_order_front(), std::ptr::null_mut() => Id; ()];
            msg![this.app.id(), sel::activate(); ()];
            this
        }
    }

    pub fn set_title(&self, title: &str) {
        unsafe { msg![self.window.id(), sel::set_title(), nsstring(title).id() => Id; ()] }
    }

    /// Makes the next [`Window::pump`] return false.
    pub fn close(&mut self) {
        self.quit = true;
    }

    pub fn toggle_full_screen(&self) {
        unsafe {
            msg![self.window.id(), sel::toggle_full_screen(), std::ptr::null_mut() => Id; ()];
        }
    }

    pub fn set_content_size(&self, width: f64, height: f64) {
        let size = Size { width, height };
        unsafe { msg![self.window.id(), sel::set_content_size(), size => Size; ()] }
    }

    /// Content size in pixels, and pixels per point.
    pub fn pixel_size(&self) -> (u32, u32, f64) {
        unsafe {
            let scale = msg![self.window.id(), sel::backing_scale_factor(); f64];
            let Size { width, height } = self.content_size();
            ((width * scale) as u32, (height * scale) as u32, scale)
        }
    }

    fn content_size(&self) -> Size {
        unsafe { msg![self.view.id(), sel::bounds(); Rect].size }
    }

    /// Whether the mouse is captured and steers the camera.
    pub fn is_captured(&self) -> bool {
        self.captured
    }

    /// Whether any part of the window is on screen.
    pub fn is_on_screen(&self) -> bool {
        unsafe {
            msg![self.window.id(), sel::occlusion_state(); usize] & OCCLUSION_STATE_VISIBLE != 0
        }
    }

    /// Whether the user is in this app.
    pub fn is_active(&self) -> bool {
        unsafe { msg![self.app.id(), sel::is_active(); bool] }
    }

    /// Records an event. Returns whether AppKit should see it too.
    unsafe fn handle(&mut self, event: Id, input: &mut Input) -> bool {
        unsafe {
            let kind = msg![event, sel::event_type(); usize];
            match kind {
                event::KEY_DOWN | event::KEY_UP => {
                    let code = msg![event, sel::key_code(); u16];
                    if msg![event, sel::modifier_flags(); usize] & MODIFIER_COMMAND != 0 {
                        self.quit |= kind == event::KEY_DOWN && code == key::Q;
                        // AppKit never delivers key-ups while Command is held, so ignore both.
                        // Held keys were let go when it went down.
                        return true;
                    }
                    input.set_key(code, kind == event::KEY_DOWN);
                    if kind == event::KEY_DOWN {
                        input.add_typed(&string_from(msg![event, sel::characters(); Id]));
                    }
                    // AppKit beeps at key-downs that no view handles.
                    return false;
                }
                event::FLAGS_CHANGED => {
                    let flags = msg![event, sel::modifier_flags(); usize];
                    input.set_modifiers(flags & MODIFIER_SHIFT != 0, flags & MODIFIER_COMMAND != 0);
                }
                event::LEFT_DOWN | event::RIGHT_DOWN | event::OTHER_DOWN => {
                    if self.captured || self.hits_content(event) {
                        input.set_button(msg![event, sel::button_number(); isize] as usize, true);
                        self.record_cursor(event, input);
                        if kind == event::LEFT_DOWN && self.captures_clicks {
                            self.set_captured(true);
                        }
                    }
                }
                event::LEFT_UP | event::RIGHT_UP | event::OTHER_UP => {
                    input.set_button(msg![event, sel::button_number(); isize] as usize, false);
                }
                event::MOVED
                | event::LEFT_DRAGGED
                | event::RIGHT_DRAGGED
                | event::OTHER_DRAGGED => {
                    self.record_cursor(event, input);
                    input.mouse_delta.0 += msg![event, sel::delta_x(); f64];
                    input.mouse_delta.1 += msg![event, sel::delta_y(); f64];
                }
                event::SCROLL => {
                    let delta = msg![event, sel::scrolling_delta_y(); f64];
                    let is_smooth = msg![event, sel::has_precise_scrolling_deltas(); bool];
                    input.scroll += if is_smooth || delta == 0.0 {
                        delta
                    } else {
                        // Mouse wheels count lines, and slow turns count as fractions of one.
                        delta.signum() * delta.abs().max(1.0) * POINTS_PER_LINE
                    };
                }
                _ => {}
            }
            true
        }
    }

    /// Whether the app goes on, after all waiting events are handled.
    fn settle(&mut self, input: &mut Input) -> bool {
        if !self.is_active() {
            input.release_all();
            self.set_captured(false);
        }
        !self.quit && !self.was_closed()
    }

    unsafe fn record_cursor(&self, event: Id, input: &mut Input) {
        // AppKit counts up from the bottom.
        let Point { x, y } = unsafe { msg![event, sel::location_in_window(); Point] };
        input.cursor = (x, self.content_size().height - y);
    }

    unsafe fn hits_content(&self, event: Id) -> bool {
        unsafe {
            let Point { x, y } = msg![event, sel::location_in_window(); Point];
            let Size { width, height } = self.content_size();
            msg![event, sel::event_window(); Id] == self.window.id()
                && (RESIZE_MARGIN..width - RESIZE_MARGIN).contains(&x)
                && (RESIZE_MARGIN..height).contains(&y)
        }
    }

    /// Hides the cursor and pins it in place, leaving only relative movement.
    pub fn set_captured(&mut self, captured: bool) {
        if self.captured == captured {
            return;
        }
        self.captured = captured;
        unsafe {
            ffi::CGAssociateMouseAndMouseCursorPosition((!captured).into());
            if captured {
                ffi::CGDisplayHideCursor(ffi::CGMainDisplayID());
            } else {
                ffi::CGDisplayShowCursor(ffi::CGMainDisplayID());
            }
        }
    }

    /// Minimized windows and hidden apps are also "not visible", but they are coming back.
    fn was_closed(&self) -> bool {
        unsafe {
            !msg![self.window.id(), sel::is_visible(); bool]
                && !msg![self.window.id(), sel::is_miniaturized(); bool]
                && !msg![self.app.id(), sel::is_hidden(); bool]
        }
    }
}

/// Handles all waiting events. Returns false once the user wants to quit.
///
/// AppKit runs its own loop while the user drags the window or its edges, and only returns from it
/// on release. [`Host::frame`] is called meanwhile.
pub fn pump(host: &mut impl Host) -> bool {
    let app = host.events().0.app.clone();
    // Shared with the calls from AppKit's loop, so nothing may stay borrowed while AppKit runs.
    let shared = RefCell::new(&mut *host);
    let tick = || {
        if let Ok(mut host) = shared.try_borrow_mut() {
            host.frame();
        }
    };
    while_tracking(&tick, || unsafe {
        let now = msg![class(c"NSDate"), sel::distant_past(); Id];
        loop {
            let event = msg![app.id(), sel::next_event(), usize::MAX => usize, now => Id,
                NSDefaultRunLoopMode => Id, true => bool; Id];
            if event.is_null() {
                break;
            }
            let forward = {
                let mut host = shared.borrow_mut();
                let (window, input) = host.events();
                window.handle(event, input)
            };
            if forward {
                msg![app.id(), sel::send_event(), event => Id; ()];
            }
        }
    });
    let (window, input) = host.events();
    window.settle(input)
}

impl Drop for Window {
    fn drop(&mut self) {
        self.set_captured(false);
        unsafe { msg![self.window.id(), sel::close(); ()] }
    }
}
