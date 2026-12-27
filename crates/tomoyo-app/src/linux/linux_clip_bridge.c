#include <gtk/gtk.h>
#include <gdk/gdk.h>
#include <gio/gio.h>
#include <gio/gdesktopappinfo.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

int tomoyo_wl_clip_active(void);
int tomoyo_wl_clip_has_mime(const char *mime);
int tomoyo_wl_clip_set(const char *m1, const char *m2, const uint8_t *data, size_t len);
uint8_t *tomoyo_wl_clip_read(const char *mime, size_t *out_len);

void tomoyo_linux_free_ptr(void *p) { if (p) free(p); }

int tomoyo_linux_launch_desktop(const char *desktop_path) {
    if (!desktop_path) return 0;
    GDesktopAppInfo *info = g_desktop_app_info_new_from_filename(desktop_path);
    if (!info) return 0;
    GdkDisplay *disp = gdk_display_get_default();
    GAppLaunchContext *ctx = disp ? G_APP_LAUNCH_CONTEXT(gdk_display_get_app_launch_context(disp)) : NULL;
    GError *err = NULL;
    gboolean ok = g_app_info_launch(G_APP_INFO(info), NULL, ctx, &err);
    if (err) g_error_free(err);
    if (ctx) g_object_unref(ctx);
    g_object_unref(info);
    return ok ? 1 : 0;
}

int tomoyo_linux_clipboard_set_text(const char *text) {
    if (!text) return 0;
    if (tomoyo_wl_clip_active()) {
        return tomoyo_wl_clip_set("text/plain;charset=utf-8", "UTF8_STRING", (const uint8_t *)text, strlen(text));
    }
    GtkClipboard *cb = gtk_clipboard_get(GDK_SELECTION_CLIPBOARD);
    if (!cb) return 0;
    gtk_clipboard_set_text(cb, text, -1);
    gtk_clipboard_store(cb);
    return 1;
}

char *tomoyo_linux_clipboard_get_text(void) {
    if (tomoyo_wl_clip_active()) {
        const char *mimes[] = { "text/plain;charset=utf-8", "UTF8_STRING", "text/plain" };
        for (int i = 0; i < 3; i++) {
            if (tomoyo_wl_clip_has_mime(mimes[i])) {
                size_t len = 0;
                uint8_t *raw = tomoyo_wl_clip_read(mimes[i], &len);
                if (raw && len > 0) return (char *)raw;
                free(raw);
            }
        }
        return NULL;
    }
    GtkClipboard *cb = gtk_clipboard_get(GDK_SELECTION_CLIPBOARD);
    if (!cb) return NULL;
    gchar *txt = gtk_clipboard_wait_for_text(cb);
    if (!txt) return NULL;
    char *copy = strdup(txt);
    g_free(txt);
    return copy;
}

static const char *WL_IMG_MIMES[] = { "image/png", "image/jpeg", "image/webp", "image/bmp" };

int tomoyo_linux_clipboard_has_rich(void) {
    if (tomoyo_wl_clip_active()) {
        if (tomoyo_wl_clip_has_mime("text/uri-list")) return 1;
        for (int i = 0; i < 4; i++) if (tomoyo_wl_clip_has_mime(WL_IMG_MIMES[i])) return 1;
        return 0;
    }
    GtkClipboard *cb = gtk_clipboard_get(GDK_SELECTION_CLIPBOARD);
    if (!cb) return 0;
    return (gtk_clipboard_wait_is_uris_available(cb) || gtk_clipboard_wait_is_image_available(cb)) ? 1 : 0;
}

int tomoyo_linux_clipboard_is_confidential(void) {
    if (tomoyo_wl_clip_active() && tomoyo_wl_clip_has_mime("x-kde-passwordManagerHint")) {
        size_t len = 0;
        uint8_t *dat = tomoyo_wl_clip_read("x-kde-passwordManagerHint", &len);
        int secret = (dat && len >= 6 && memcmp(dat, "secret", 6) == 0) ? 1 : 0;
        free(dat);
        return secret;
    }
    GtkClipboard *cb = gtk_clipboard_get(GDK_SELECTION_CLIPBOARD);
    if (!cb) return 0;
    GdkAtom hint = gdk_atom_intern_static_string("x-kde-passwordManagerHint");
    GtkSelectionData *sd = gtk_clipboard_wait_for_contents(cb, hint);
    if (!sd) return 0;
    gint len = 0;
    const guchar *dat = gtk_selection_data_get_data_with_length(sd, &len);
    int secret = (dat && len >= 6 && memcmp(dat, "secret", 6) == 0) ? 1 : 0;
    gtk_selection_data_free(sd);
    return secret;
}

char *tomoyo_linux_clipboard_get_uris(void) {
    if (tomoyo_wl_clip_active()) {
        if (!tomoyo_wl_clip_has_mime("text/uri-list")) return NULL;
        size_t len = 0;
        uint8_t *raw = tomoyo_wl_clip_read("text/uri-list", &len);
        if (raw && len > 0) return (char *)raw;
        free(raw);
        return NULL;
    }
    GtkClipboard *cb = gtk_clipboard_get(GDK_SELECTION_CLIPBOARD);
    if (!cb || !gtk_clipboard_wait_is_uris_available(cb)) return NULL;
    gchar **uris = gtk_clipboard_wait_for_uris(cb);
    if (!uris) return NULL;
    GString *gs = g_string_new("");
    for (int i = 0; uris[i]; i++) {
        g_string_append(gs, uris[i]);
        g_string_append_c(gs, '\n');
    }
    g_strfreev(uris);
    char *out = strdup(gs->str);
    g_string_free(gs, TRUE);
    return out;
}

uint8_t *tomoyo_linux_clipboard_get_wl_image(int *out_kind, size_t *olen) {
    if (out_kind) *out_kind = 0;
    if (olen) *olen = 0;
    if (!tomoyo_wl_clip_active()) return NULL;
    for (int i = 0; i < 4; i++) {
        if (!tomoyo_wl_clip_has_mime(WL_IMG_MIMES[i])) continue;
        size_t len = 0;
        uint8_t *buf = tomoyo_wl_clip_read(WL_IMG_MIMES[i], &len);
        if (buf && len > 0) {
            if (out_kind) *out_kind = i + 1;
            if (olen) *olen = len;
            return buf;
        }
        free(buf);
    }
    return NULL;
}

uint8_t *tomoyo_linux_clipboard_get_image_rgba(uint32_t *ow, uint32_t *oh, size_t *olen) {
    GdkPixbuf *pb = NULL;
    if (tomoyo_wl_clip_active()) {
        int kind = 0;
        size_t plen = 0;
        uint8_t *pbuf = tomoyo_linux_clipboard_get_wl_image(&kind, &plen);
        if (!pbuf || plen == 0) { free(pbuf); return NULL; }
        GInputStream *is = g_memory_input_stream_new_from_data(pbuf, (gssize)plen, free);
        pb = gdk_pixbuf_new_from_stream(is, NULL, NULL);
        g_object_unref(is);
    } else {
        GtkClipboard *cb = gtk_clipboard_get(GDK_SELECTION_CLIPBOARD);
        if (!cb || !gtk_clipboard_wait_is_image_available(cb)) return NULL;
        pb = gtk_clipboard_wait_for_image(cb);
    }
    if (!pb) return NULL;
    int w = gdk_pixbuf_get_width(pb), h = gdk_pixbuf_get_height(pb);
    int nc = gdk_pixbuf_get_n_channels(pb), rs = gdk_pixbuf_get_rowstride(pb);
    if (w <= 0 || h <= 0 || w > 24000 || h > 24000 || (uint64_t)w * (uint64_t)h > 64000000ULL) { g_object_unref(pb); return NULL; }
    size_t sz = (size_t)w * (size_t)h * 4;
    uint8_t *rgba = (uint8_t *)malloc(sz);
    if (!rgba) { g_object_unref(pb); return NULL; }
    const guchar *px = gdk_pixbuf_get_pixels(pb);
    for (int y = 0; y < h; y++) {
        for (int x = 0; x < w; x++) {
            const guchar *s = px + y * rs + x * nc;
            size_t di = ((size_t)y * w + x) * 4;
            rgba[di] = s[0]; rgba[di + 1] = s[1]; rgba[di + 2] = s[2];
            rgba[di + 3] = nc >= 4 ? s[3] : 255;
        }
    }
    g_object_unref(pb);
    *ow = (uint32_t)w; *oh = (uint32_t)h; *olen = sz;
    return rgba;
}

int tomoyo_linux_clipboard_set_image_png(const char *path) {
    if (!path || !path[0]) return 0;
    if (tomoyo_wl_clip_active()) {
        FILE *f = fopen(path, "rb");
        if (!f) return 0;
        if (fseek(f, 0, SEEK_END) != 0) { fclose(f); return 0; }
        long flen = ftell(f);
        if (flen <= 0 || flen > 32L * 1024L * 1024L || fseek(f, 0, SEEK_SET) != 0) { fclose(f); return 0; }
        uint8_t *buf = (uint8_t *)malloc((size_t)flen);
        if (!buf) { fclose(f); return 0; }
        size_t nr = fread(buf, 1, (size_t)flen, f);
        fclose(f);
        int ok = (nr == (size_t)flen) ? tomoyo_wl_clip_set("image/png", NULL, buf, nr) : 0;
        free(buf);
        return ok;
    }
    GdkPixbuf *pb = gdk_pixbuf_new_from_file(path, NULL);
    if (!pb) return 0;
    GtkClipboard *cb = gtk_clipboard_get(GDK_SELECTION_CLIPBOARD);
    if (cb) {
        gtk_clipboard_set_image(cb, pb);
        gtk_clipboard_store(cb);
    }
    g_object_unref(pb);
    return cb ? 1 : 0;
}

int tomoyo_linux_clipboard_set_file_uri(const char *path) {
    if (!path || !path[0]) return 0;
    gchar *uri = g_filename_to_uri(path, NULL, NULL);
    if (!uri) return 0;
    char *list = g_strdup_printf("%s\r\n", uri);
    g_free(uri);
    int ok = 0;
    if (tomoyo_wl_clip_active()) {
        ok = tomoyo_wl_clip_set("text/uri-list", "text/plain;charset=utf-8", (const uint8_t *)list, strlen(list));
    } else {
        GtkClipboard *cb = gtk_clipboard_get(GDK_SELECTION_CLIPBOARD);
        if (cb) {
            gtk_clipboard_set_text(cb, list, -1);
            gtk_clipboard_store(cb);
            ok = 1;
        }
    }
    g_free(list);
    return ok;
}

// Non-blocking: a nested gtk_dialog_run here would re-enter the launcher.
static void flow_copy_response(GtkDialog *dialog, gint response, gpointer unused) {
    (void)unused;
    if (response == GTK_RESPONSE_ACCEPT) {
        const char *text = g_object_get_data(G_OBJECT(dialog), "result");
        if (!tomoyo_linux_clipboard_set_text(text)) {
            gtk_message_dialog_format_secondary_text(GTK_MESSAGE_DIALOG(dialog),
                "未能写入剪贴板，请稍后重试。");
            return;
        }
    }
    gtk_widget_destroy(GTK_WIDGET(dialog));
}

void tomoyo_linux_offer_result(const char *text) {
    GtkWidget *dialog = gtk_message_dialog_new(NULL, 0, GTK_MESSAGE_QUESTION, GTK_BUTTONS_NONE,
        "处理期间剪贴板有更新");
    gtk_window_set_title(GTK_WINDOW(dialog), "Tomoyo · 工作流结果");
    gtk_message_dialog_format_secondary_text(GTK_MESSAGE_DIALOG(dialog),
        "要用工作流结果替换最新内容吗？不会自动粘贴。");
    gtk_dialog_add_buttons(GTK_DIALOG(dialog), "保留现有内容", GTK_RESPONSE_CANCEL,
        "复制工作流结果", GTK_RESPONSE_ACCEPT, NULL);
    gtk_dialog_set_default_response(GTK_DIALOG(dialog), GTK_RESPONSE_CANCEL);
    g_object_set_data_full(G_OBJECT(dialog), "result", g_strdup(text), g_free);
    g_signal_connect(dialog, "response", G_CALLBACK(flow_copy_response), NULL);
    gtk_widget_show_all(dialog);
}
