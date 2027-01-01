#import <AppKit/AppKit.h>
#import <QuartzCore/QuartzCore.h>
#import <stdint.h>

void *tomoyo_macos_pin_open_image(
    const char *image_path_utf8,
    int x,
    int y,
    int w,
    int h,
    double opacity
) {
    if (!image_path_utf8 || !image_path_utf8[0] || w <= 0 || h <= 0) return NULL;
    @autoreleasepool {
        NSString *path = [NSString stringWithUTF8String:image_path_utf8];
        if (!path) return NULL;
        NSImage *img = [[NSImage alloc] initWithContentsOfFile:path];
        if (!img) return NULL;

        NSRect rect = NSMakeRect((CGFloat)x, (CGFloat)y, (CGFloat)w, (CGFloat)h);
        NSWindowStyleMask style = NSWindowStyleMaskBorderless | NSWindowStyleMaskNonactivatingPanel;
        NSPanel *panel = [[NSPanel alloc] initWithContentRect:rect
                                                    styleMask:style
                                                      backing:NSBackingStoreBuffered
                                                        defer:NO];
        panel.level = NSFloatingWindowLevel;
        panel.collectionBehavior =
            NSWindowCollectionBehaviorCanJoinAllSpaces |
            NSWindowCollectionBehaviorFullScreenAuxiliary;
        panel.movableByWindowBackground = YES;
        panel.hasShadow = YES;
        panel.opaque = NO;
        panel.backgroundColor = [NSColor clearColor];
        double clamped = opacity < 0.2 ? 0.2 : (opacity > 1.0 ? 1.0 : opacity);
        panel.alphaValue = (CGFloat)clamped;

        NSImageView *iv = [[NSImageView alloc] initWithFrame:NSMakeRect(0, 0, (CGFloat)w, (CGFloat)h)];
        iv.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable;
        iv.imageScaling = NSImageScaleProportionallyUpOrDown;
        iv.image = img;
        panel.contentView = iv;
        [panel orderFrontRegardless];
        return (__bridge_retained void *)panel;
    }
}

void tomoyo_macos_pin_set_frame_opacity(void *pin_ptr, int x, int y, int w, int h, double opacity) {
    if (!pin_ptr || w <= 0 || h <= 0) return;
    @autoreleasepool {
        NSPanel *panel = (__bridge NSPanel *)pin_ptr;
        double clamped = opacity < 0.2 ? 0.2 : (opacity > 1.0 ? 1.0 : opacity);
        panel.alphaValue = (CGFloat)clamped;
        [panel setFrame:NSMakeRect((CGFloat)x, (CGFloat)y, (CGFloat)w, (CGFloat)h) display:YES];
    }
}

void tomoyo_macos_pin_close(void *pin_ptr) {
    if (!pin_ptr) return;
    @autoreleasepool {
        NSPanel *panel = (__bridge_transfer NSPanel *)pin_ptr;
        [panel close];
    }
}
