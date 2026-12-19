//! Every Objective-C selector the engine sends. Each is registered once and cached.

use crate::Sel;
use crate::objc::sel_registerName;
use std::ffi::c_void;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicPtr, Ordering};

macro_rules! selectors {
    ($($name:ident = $text:literal;)*) => {$(
        #[inline]
        pub fn $name() -> Sel {
            static CACHE: AtomicPtr<c_void> = AtomicPtr::new(null_mut());
            let mut sel = CACHE.load(Ordering::Relaxed);
            if sel.is_null() {
                sel = unsafe { sel_registerName(concat!($text, "\0").as_ptr().cast()) };
                CACHE.store(sel, Ordering::Relaxed);
            }
            Sel(sel)
        }
    )*};
}

selectors! {
    // NSObject
    alloc = "alloc";
    new = "new";
    responds_to_selector = "respondsToSelector:";
    retain_count = "retainCount";

    // Foundation
    distant_past = "distantPast";
    localized_description = "localizedDescription";
    string_with_utf8_string = "stringWithUTF8String:";
    utf8_string = "UTF8String";

    // NSApplication
    activate = "activate";
    finish_launching = "finishLaunching";
    is_active = "isActive";
    is_hidden = "isHidden";
    next_event = "nextEventMatchingMask:untilDate:inMode:dequeue:";
    send_event = "sendEvent:";
    set_activation_policy = "setActivationPolicy:";
    shared_application = "sharedApplication";

    // NSWindow and NSView
    backing_scale_factor = "backingScaleFactor";
    bounds = "bounds";
    center = "center";
    close = "close";
    content_view = "contentView";
    init_window = "initWithContentRect:styleMask:backing:defer:";
    is_miniaturized = "isMiniaturized";
    is_visible = "isVisible";
    make_key_and_order_front = "makeKeyAndOrderFront:";
    occlusion_state = "occlusionState";
    set_accepts_mouse_moved_events = "setAcceptsMouseMovedEvents:";
    set_content_size = "setContentSize:";
    set_layer = "setLayer:";
    set_released_when_closed = "setReleasedWhenClosed:";
    set_title = "setTitle:";
    set_wants_layer = "setWantsLayer:";
    window_number = "windowNumber";

    // NSEvent
    button_number = "buttonNumber";
    delta_x = "deltaX";
    delta_y = "deltaY";
    event_type = "type";
    event_window = "window";
    key_code = "keyCode";
    location_in_window = "locationInWindow";
    modifier_flags = "modifierFlags";
    scrolling_delta_y = "scrollingDeltaY";

    // CAMetalLayer and CAMetalDrawable
    next_drawable = "nextDrawable";
    set_contents_scale = "setContentsScale:";
    set_device = "setDevice:";
    set_display_sync_enabled = "setDisplaySyncEnabled:";
    set_drawable_size = "setDrawableSize:";
    texture = "texture";

    // MTLDevice
    name = "name";
    new_command_queue = "newCommandQueue";
    new_texture = "newTextureWithDescriptor:";
    supports_raytracing = "supportsRaytracing";

    // MTLCommandQueue, MTLCommandBuffer, encoders
    command_buffer = "commandBuffer";
    command_queue = "commandQueue";
    commit = "commit";
    end_encoding = "endEncoding";
    error = "error";
    gpu_end_time = "GPUEndTime";
    gpu_start_time = "GPUStartTime";
    present_drawable = "presentDrawable:";
    render_command_encoder = "renderCommandEncoderWithDescriptor:";
    status = "status";
    wait_until_completed = "waitUntilCompleted";

    // MTLRenderPassDescriptor
    color_attachments = "colorAttachments";
    object_at_indexed_subscript = "objectAtIndexedSubscript:";
    render_pass_descriptor = "renderPassDescriptor";
    set_clear_color = "setClearColor:";
    set_load_action = "setLoadAction:";
    set_store_action = "setStoreAction:";
    set_texture = "setTexture:";

    // MTLTexture and MTLTextureDescriptor
    get_bytes = "getBytes:bytesPerRow:fromRegion:mipmapLevel:";
    set_pixel_format = "setPixelFormat:";
    set_storage_mode = "setStorageMode:";
    set_usage = "setUsage:";
    texture_2d_descriptor = "texture2DDescriptorWithPixelFormat:width:height:mipmapped:";
}
