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
    bytes = "bytes";
    count = "count";
    data_length = "length";
    distant_past = "distantPast";
    localized_description = "localizedDescription";
    string_with_utf8_string = "stringWithUTF8String:";
    utf8_string = "UTF8String";

    // CoreMotion
    device_motion = "deviceMotion";
    attitude = "attitude";
    authorization_status = "authorizationStatus";
    init = "init";
    is_device_motion_available = "isDeviceMotionAvailable";
    rotation_matrix = "rotationMatrix";
    start_device_motion_updates = "startDeviceMotionUpdates";
    stop_device_motion_updates = "stopDeviceMotionUpdates";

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
    set_collection_behavior = "setCollectionBehavior:";
    set_content_size = "setContentSize:";
    set_layer = "setLayer:";
    set_released_when_closed = "setReleasedWhenClosed:";
    set_title = "setTitle:";
    set_wants_layer = "setWantsLayer:";
    toggle_full_screen = "toggleFullScreen:";

    // NSEvent
    button_number = "buttonNumber";
    delta_x = "deltaX";
    delta_y = "deltaY";
    event_type = "type";
    event_window = "window";
    has_precise_scrolling_deltas = "hasPreciseScrollingDeltas";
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
    set_framebuffer_only = "setFramebufferOnly:";
    texture = "texture";

    // MTLDevice
    name = "name";
    new_buffer_with_bytes = "newBufferWithBytes:length:options:";
    new_buffer_with_length = "newBufferWithLength:options:";
    new_command_queue = "newCommandQueue";
    new_compute_pipeline = "newComputePipelineStateWithFunction:error:";
    new_library_with_source = "newLibraryWithSource:options:error:";
    new_texture = "newTextureWithDescriptor:";
    supports_raytracing = "supportsRaytracing";

    // MTLCounterSet, MTLCounterSampleBuffer and the attachments that sample into them
    counter_sets = "counterSets";
    new_counter_sample_buffer = "newCounterSampleBufferWithDescriptor:error:";
    resolve_counter_range = "resolveCounterRange:";
    sample_buffer_attachments = "sampleBufferAttachments";
    sample_timestamps = "sampleTimestamps:gpuTimestamp:";
    set_counter_set = "setCounterSet:";
    set_end_of_encoder_sample_index = "setEndOfEncoderSampleIndex:";
    set_end_of_fragment_sample_index = "setEndOfFragmentSampleIndex:";
    set_sample_buffer = "setSampleBuffer:";
    set_sample_count = "setSampleCount:";
    set_start_of_encoder_sample_index = "setStartOfEncoderSampleIndex:";
    set_start_of_vertex_sample_index = "setStartOfVertexSampleIndex:";
    supports_counter_sampling = "supportsCounterSampling:";

    // MTLEvent, which orders work within a command buffer
    encode_signal_event = "encodeSignalEvent:value:";
    encode_wait_for_event = "encodeWaitForEvent:value:";
    new_event = "newEvent";

    // MTLCompileOptions, MTLLibrary, MTLComputePipelineState
    max_threads_per_group = "maxTotalThreadsPerThreadgroup";
    new_function_with_name = "newFunctionWithName:";
    set_math_mode = "setMathMode:";

    // MTLCommandQueue, MTLCommandBuffer, MTLComputeCommandEncoder
    command_buffer = "commandBuffer";
    commit = "commit";
    compute_command_encoder = "computeCommandEncoderWithDispatchType:";
    compute_command_encoder_with_descriptor = "computeCommandEncoderWithDescriptor:";
    compute_pass_descriptor = "computePassDescriptor";
    set_dispatch_type = "setDispatchType:";
    memory_barrier = "memoryBarrierWithScope:";
    dispatch_threads = "dispatchThreads:threadsPerThreadgroup:";
    dispatch_indirect =
        "dispatchThreadgroupsWithIndirectBuffer:indirectBufferOffset:threadsPerThreadgroup:";
    draw_indexed_indirect = "drawIndexedPrimitives:indexType:indexBuffer:indexBufferOffset:indirectBuffer:indirectBufferOffset:";
    set_depth_stencil_state = "setDepthStencilState:";
    set_fragment_buffer = "setFragmentBuffer:offset:atIndex:";
    set_fragment_bytes = "setFragmentBytes:length:atIndex:";
    draw_primitives = "drawPrimitives:vertexStart:vertexCount:instanceCount:";
    end_encoding = "endEncoding";
    error = "error";
    gpu_end_time = "GPUEndTime";
    gpu_start_time = "GPUStartTime";
    present_drawable = "presentDrawable:";
    set_buffer = "setBuffer:offset:atIndex:";
    set_bytes = "setBytes:length:atIndex:";
    set_pipeline = "setComputePipelineState:";
    render_command_encoder = "renderCommandEncoderWithDescriptor:";
    set_fragment_texture = "setFragmentTexture:atIndex:";
    set_render_pipeline = "setRenderPipelineState:";
    set_vertex_buffer = "setVertexBuffer:offset:atIndex:";
    set_vertex_bytes = "setVertexBytes:length:atIndex:";
    set_texture = "setTexture:atIndex:";
    status = "status";
    wait_until_completed = "waitUntilCompleted";

    // MTLBuffer, MTLTexture, MTLTextureDescriptor
    contents = "contents";
    replace_region = "replaceRegion:mipmapLevel:withBytes:bytesPerRow:";
    get_bytes = "getBytes:bytesPerRow:fromRegion:mipmapLevel:";
    pixel_format = "pixelFormat";
    set_pixel_format = "setPixelFormat:";
    set_storage_mode = "setStorageMode:";
    set_usage = "setUsage:";
    texture_2d_descriptor = "texture2DDescriptorWithPixelFormat:width:height:mipmapped:";
    texture_height = "height";
    texture_width = "width";

    // MTLRenderPipelineDescriptor, MTLRenderPassDescriptor and their attachments
    color_attachments = "colorAttachments";
    depth_attachment = "depthAttachment";
    new_depth_stencil_state = "newDepthStencilStateWithDescriptor:";
    set_clear_color = "setClearColor:";
    set_clear_depth = "setClearDepth:";
    set_depth_attachment_format = "setDepthAttachmentPixelFormat:";
    set_depth_compare = "setDepthCompareFunction:";
    set_depth_write = "setDepthWriteEnabled:";
    new_render_pipeline = "newRenderPipelineStateWithDescriptor:error:";
    object_at_indexed_subscript = "objectAtIndexedSubscript:";
    render_pass_descriptor = "renderPassDescriptor";
    set_attachment_texture = "setTexture:";
    set_blending_enabled = "setBlendingEnabled:";
    set_destination_alpha_blend_factor = "setDestinationAlphaBlendFactor:";
    set_destination_rgb_blend_factor = "setDestinationRGBBlendFactor:";
    set_fragment_function = "setFragmentFunction:";
    set_load_action = "setLoadAction:";
    set_store_action = "setStoreAction:";
    set_vertex_function = "setVertexFunction:";

    // MTLFXTemporalScalerDescriptor and MTLFXTemporalScaler
    encode_to_command_buffer = "encodeToCommandBuffer:";
    new_temporal_scaler = "newTemporalScalerWithDevice:";
    set_auto_exposure_enabled = "setAutoExposureEnabled:";
    set_color_texture = "setColorTexture:";
    set_color_texture_format = "setColorTextureFormat:";
    set_depth_reversed = "setDepthReversed:";
    set_depth_texture = "setDepthTexture:";
    set_depth_texture_format = "setDepthTextureFormat:";
    set_input_height = "setInputHeight:";
    set_input_width = "setInputWidth:";
    set_jitter_offset_x = "setJitterOffsetX:";
    set_jitter_offset_y = "setJitterOffsetY:";
    set_motion_texture = "setMotionTexture:";
    set_motion_texture_format = "setMotionTextureFormat:";
    set_reactive_mask_texture = "setReactiveMaskTexture:";
    set_reactive_mask_texture_enabled = "setReactiveMaskTextureEnabled:";
    set_reactive_mask_texture_format = "setReactiveMaskTextureFormat:";
    set_output_height = "setOutputHeight:";
    set_output_texture = "setOutputTexture:";
    set_output_texture_format = "setOutputTextureFormat:";
    set_output_width = "setOutputWidth:";
    set_reset = "setReset:";
    supports_device = "supportsDevice:";
}
