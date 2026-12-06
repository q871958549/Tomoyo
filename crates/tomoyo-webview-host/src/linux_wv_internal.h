#ifndef TOMOYO_LINUX_WV_INTERNAL_H
#define TOMOYO_LINUX_WV_INTERNAL_H

#include <gtk/gtk.h>
#include <webkit2/webkit2.h>
#include <gio/gio.h>
#include <stdint.h>

typedef void (*wv_msg_cb)(void *ctx, const char *json);
typedef int (*wv_key_cb)(void *ctx, uint32_t keyval, uint32_t state);
typedef void (*wv_void_cb)(void *ctx);

typedef struct {
    GtkWidget *window;
    GtkWidget *header;
    GtkCssProvider *css;
    WebKitWebView *webview;
    wv_msg_cb on_msg;
    wv_key_cb on_key;
    wv_void_cb on_focus_in;
    wv_void_cb on_close;
    void *ctx;
    int capture_hotkeys;
    int topmost;
    int frameless;
    gint last_btn, last_rx, last_ry;
    guint32 last_time;
} tomoyo_wv_t;

#endif
