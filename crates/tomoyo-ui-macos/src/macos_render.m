#import <AppKit/AppKit.h>
#import <ApplicationServices/ApplicationServices.h>
#import <CoreGraphics/CoreGraphics.h>
#import <CoreText/CoreText.h>
#import <WebKit/WebKit.h>
#import <QuartzCore/QuartzCore.h>
#import <stdint.h>
#import <string.h>

typedef struct {
    const char *title;
    const char *subtitle;
    const char *badge;
    int selected;
} tomoyo_mac_row_t;

typedef void (*tomoyo_mac_wv_cb)(void *ctx, const char *msg_utf8);

static CGColorRef tomoyo_cg_rgb(uint32_t rgb, CGFloat alpha) {
    CGFloat r = ((rgb >> 16) & 0xFF) / 255.0;
    CGFloat g = ((rgb >> 8) & 0xFF) / 255.0;
    CGFloat b = (rgb & 0xFF) / 255.0;
    return CGColorCreateGenericRGB(r, g, b, alpha);
}

static void tomoyo_draw_text(
    CGContextRef ctx,
    const char *utf8,
    CGFloat x,
    CGFloat baseline_y,
    CGFloat size,
    uint32_t rgb,
    BOOL bold
) {
    if (!utf8 || !utf8[0]) return;
    NSString *str = [NSString stringWithUTF8String:utf8];
    if (!str) return;
    CFStringRef font_name = bold ? CFSTR("SFProText-Medium") : CFSTR("SFProText-Regular");
    CTFontRef font = CTFontCreateWithName(font_name, size, NULL);
    if (!font) font = CTFontCreateWithName(CFSTR("HelveticaNeue"), size, NULL);
    CGColorRef color = tomoyo_cg_rgb(rgb, 1.0);
    NSDictionary *attrs = @{
        (id)kCTFontAttributeName: (__bridge id)font,
        (id)kCTForegroundColorAttributeName: (__bridge id)color,
    };
    CFAttributedStringRef astr = CFAttributedStringCreate(
        kCFAllocatorDefault, (__bridge CFStringRef)str, (__bridge CFDictionaryRef)attrs);
    if (astr) {
        CTLineRef line = CTLineCreateWithAttributedString(astr);
        if (line) {
            CGContextSetTextPosition(ctx, x, baseline_y);
            CTLineDraw(line, ctx);
            CFRelease(line);
        }
        CFRelease(astr);
    }
    if (color) CGColorRelease(color);
    if (font) CFRelease(font);
}

static void tomoyo_fill_rounded_rect(CGContextRef ctx, CGRect rc, CGFloat rad, uint32_t rgb, CGFloat alpha) {
    CGPathRef p = CGPathCreateWithRoundedRect(rc, rad, rad, NULL);
    CGColorRef col = tomoyo_cg_rgb(rgb, alpha);
    CGContextSetFillColorWithColor(ctx, col);
    CGContextAddPath(ctx, p);
    CGContextFillPath(ctx);
    CGColorRelease(col);
    CGPathRelease(p);
}

int tomoyo_macos_render_panel(
    void *panel_ptr,
    int w,
    int h,
    int scale,
    uint32_t bg_rgb,
    uint32_t fg_rgb,
    uint32_t muted_rgb,
    uint32_t accent_rgb,
    const char *query,
    const tomoyo_mac_row_t *rows,
    size_t row_count
) {
    if (!panel_ptr || w <= 0 || h <= 0) return 0;
    @autoreleasepool {
        int sc = scale < 1 ? 1 : (scale > 3 ? 3 : scale);
        int pw = w * sc, ph = h * sc;
        CGColorSpaceRef cs = CGColorSpaceCreateDeviceRGB();
        CGContextRef ctx = CGBitmapContextCreate(
            NULL, (size_t)pw, (size_t)ph, 8, (size_t)pw * 4, cs,
            kCGImageAlphaPremultipliedLast | kCGBitmapByteOrder32Big);
        CGColorSpaceRelease(cs);
        if (!ctx) return 0;

        CGContextScaleCTM(ctx, (CGFloat)sc, (CGFloat)sc);
        tomoyo_fill_rounded_rect(ctx, CGRectMake(0, 0, (CGFloat)w, (CGFloat)h), 14.0, bg_rgb, 0.94);

        const char *q = (query && query[0]) ? query : "Search apps, files, clipboard, plugins...";
        uint32_t q_col = (query && query[0]) ? fg_rgb : muted_rgb;
        tomoyo_draw_text(ctx, q, 22.0, (CGFloat)h - 38.0, 16.0, q_col, NO);

        tomoyo_fill_rounded_rect(ctx, CGRectMake(14.0, (CGFloat)h - 56.0, (CGFloat)w - 28.0, 1.0), 0.5, muted_rgb, 0.25);

        CGFloat row_h = 52.0;
        for (size_t i = 0; i < row_count && rows; i++) {
            CGFloat row_y = (CGFloat)h - 62.0 - (CGFloat)(i + 1) * row_h;
            if (row_y < 8.0) break;
            if (rows[i].selected) {
                tomoyo_fill_rounded_rect(ctx, CGRectMake(10.0, row_y, (CGFloat)w - 20.0, row_h - 4.0), 8.0, accent_rgb, 0.20);
            }
            tomoyo_draw_text(ctx, rows[i].title, 22.0, row_y + 27.0, 14.0, fg_rgb, YES);
            tomoyo_draw_text(ctx, rows[i].subtitle, 22.0, row_y + 10.0, 11.5, muted_rgb, NO);
            if (rows[i].badge && rows[i].badge[0]) {
                tomoyo_draw_text(ctx, rows[i].badge, (CGFloat)w - 86.0, row_y + 20.0, 11.0, accent_rgb, YES);
            }
        }

        CGImageRef img = CGBitmapContextCreateImage(ctx);
        CGContextRelease(ctx);
        if (!img) return 0;

        NSPanel *panel = (__bridge NSPanel *)panel_ptr;
        NSView *cv = panel.contentView;
        cv.wantsLayer = YES;
        cv.layer.contentsScale = (CGFloat)sc;
        cv.layer.contents = (__bridge id)img;
        CGImageRelease(img);
        return 1;
    }
}

@interface TomoyoWebViewBox : NSObject <WKScriptMessageHandler, NSWindowDelegate>
@property (nonatomic, strong) NSWindow *window;
@property (nonatomic, strong) WKWebView *webView;
@property (nonatomic, assign) tomoyo_mac_wv_cb callback;
@property (nonatomic, assign) void *userCtx;
@end

@implementation TomoyoWebViewBox
- (void)userContentController:(WKUserContentController *)uc didReceiveScriptMessage:(WKScriptMessage *)msg {
    (void)uc;
    if (!self.callback) return;
    NSString *body = [msg.body isKindOfClass:[NSString class]] ? (NSString *)msg.body : [msg.body description];
    if (body) self.callback(self.userCtx, [body UTF8String]);
}
@end

void *tomoyo_macos_webview_open_html(
    const char *title,
    int w,
    int h,
    const char *html,
    tomoyo_mac_wv_cb cb,
    void *ctx
) {
    @autoreleasepool {
        TomoyoWebViewBox *box = [[TomoyoWebViewBox alloc] init];
        box.callback = cb;
        box.userCtx = ctx;

        WKWebViewConfiguration *cfg = [[WKWebViewConfiguration alloc] init];
        [cfg.userContentController addScriptMessageHandler:box name:@"tomoyo"];
        NSRect frame = NSMakeRect(0, 0, (CGFloat)(w > 200 ? w : 760), (CGFloat)(h > 200 ? h : 540));
        WKWebView *wv = [[WKWebView alloc] initWithFrame:frame configuration:cfg];
        box.webView = wv;

        NSWindowStyleMask mask = NSWindowStyleMaskTitled | NSWindowStyleMaskClosable | NSWindowStyleMaskResizable;
        NSWindow *win = [[NSWindow alloc] initWithContentRect:frame styleMask:mask backing:NSBackingStoreBuffered defer:NO];
        win.title = title ? [NSString stringWithUTF8String:title] : @"Tomoyo";
        win.contentView = wv;
        [win center];
        [win makeKeyAndOrderFront:nil];
        box.window = win;

        if (html) {
            [wv loadHTMLString:[NSString stringWithUTF8String:html] baseURL:nil];
        }
        return (__bridge_retained void *)box;
    }
}

int tomoyo_macos_webview_eval_js(void *wv_ptr, const char *js) {
    if (!wv_ptr || !js) return 0;
    @autoreleasepool {
        TomoyoWebViewBox *box = (__bridge TomoyoWebViewBox *)wv_ptr;
        NSString *script = [NSString stringWithUTF8String:js];
        if (!script) return 0;
        [box.webView evaluateJavaScript:script completionHandler:nil];
        return 1;
    }
}

void tomoyo_macos_webview_close(void *wv_ptr) {
    if (!wv_ptr) return;
    @autoreleasepool {
        TomoyoWebViewBox *box = (__bridge_transfer TomoyoWebViewBox *)wv_ptr;
        [box.webView.configuration.userContentController removeScriptMessageHandlerForName:@"tomoyo"];
        box.callback = NULL;
        [box.window close];
        box.window = nil;
        box.webView = nil;
    }
}

int tomoyo_macos_ax_trusted(int prompt) {
    @autoreleasepool {
        NSDictionary *opts = @{ (__bridge id)kAXTrustedCheckOptionPrompt: @(prompt != 0) };
        return AXIsProcessTrustedWithOptions((__bridge CFDictionaryRef)opts) ? 1 : 0;
    }
}

int tomoyo_macos_screen_capture_trusted(void) {
    return CGPreflightScreenCaptureAccess() ? 1 : 0;
}
