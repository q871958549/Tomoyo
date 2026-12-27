#include "linux_wv_internal.h"
#include <stdlib.h>
#include <string.h>

static int activate_via_kwin_runner(const char *title) {
    if (!title || !title[0]) return 0;
    GError *err = NULL;
    GDBusConnection *bus = g_bus_get_sync(G_BUS_TYPE_SESSION, NULL, &err);
    if (!bus) {
        if (err) g_error_free(err);
        return 0;
    }
    GVariant *res = g_dbus_connection_call_sync(
        bus, "org.kde.KWin", "/WindowsRunner", "org.kde.krunner1", "Match",
        g_variant_new("(s)", title), G_VARIANT_TYPE("(a(sssuda{sv}))"),
        G_DBUS_CALL_FLAGS_NONE, 250, NULL, &err
    );
    if (!res) {
        if (err) g_error_free(err);
        g_object_unref(bus);
        return 0;
    }
    GVariantIter *iter = NULL;
    g_variant_get(res, "(a(sssuda{sv}))", &iter);
    gchar *best_id = NULL;
    const gchar *id = NULL, *mtitle = NULL, *icon = NULL;
    guint32 typ = 0;
    gdouble rel = 0.0;
    GVariant *props = NULL;
    while (g_variant_iter_next(iter, "(&s&s&sud@a{sv})", &id, &mtitle, &icon, &typ, &rel, &props)) {
        if (id && mtitle && strcmp(mtitle, title) == 0) {
            best_id = g_strdup(id);
            if (props) g_variant_unref(props);
            break;
        }
        if (props) g_variant_unref(props);
    }
    g_variant_iter_free(iter);
    g_variant_unref(res);
    int ok = 0;
    if (best_id) {
        GVariant *run_res = g_dbus_connection_call_sync(
            bus, "org.kde.KWin", "/WindowsRunner", "org.kde.krunner1", "Run",
            g_variant_new("(ss)", best_id, ""), NULL, G_DBUS_CALL_FLAGS_NONE, 250, NULL, &err
        );
        if (err) { g_error_free(err); err = NULL; }
        if (run_res) { g_variant_unref(run_res); ok = 1; }
        g_free(best_id);
    }
    g_object_unref(bus);
    return ok;
}

void tomoyo_wv_present(tomoyo_wv_t *h) {
    if (!h || !h->window) return;
    if (!gtk_widget_get_visible(h->window)) gtk_widget_show_all(h->window);
    const char *title = gtk_window_get_title(GTK_WINDOW(h->window));
    if (activate_via_kwin_runner(title)) return;
    const char *wl = getenv("WAYLAND_DISPLAY");
    if (wl && wl[0]) {
        gtk_widget_hide(h->window);
        gtk_window_deiconify(GTK_WINDOW(h->window));
        gtk_widget_show_all(h->window);
    } else {
        gtk_window_deiconify(GTK_WINDOW(h->window));
    }
    gtk_window_present_with_time(GTK_WINDOW(h->window), GDK_CURRENT_TIME);
}

void tomoyo_wv_close(tomoyo_wv_t *h) {
    if (h && h->window) gtk_window_close(GTK_WINDOW(h->window));
}

void tomoyo_wv_begin_drag(tomoyo_wv_t *h) {
    if (!h || !h->window) return;
    gtk_window_begin_move_drag(GTK_WINDOW(h->window), h->last_btn ? h->last_btn : 1, h->last_rx, h->last_ry, h->last_time ? h->last_time : gtk_get_current_event_time());
}

void tomoyo_wv_minimize(tomoyo_wv_t *h) {
    if (h && h->window) gtk_window_iconify(GTK_WINDOW(h->window));
}

void tomoyo_wv_toggle_maximize(tomoyo_wv_t *h) {
    if (!h || !h->window) return;
    GdkWindow *gw = gtk_widget_get_window(h->window);
    if (gw && (gdk_window_get_state(gw) & GDK_WINDOW_STATE_MAXIMIZED)) gtk_window_unmaximize(GTK_WINDOW(h->window));
    else gtk_window_maximize(GTK_WINDOW(h->window));
}

int tomoyo_wv_toggle_topmost(tomoyo_wv_t *h) {
    if (!h || !h->window) return 0;
    h->topmost = !h->topmost;
    gtk_window_set_keep_above(GTK_WINDOW(h->window), h->topmost ? TRUE : FALSE);
    return h->topmost;
}

// GTK dispatches both the WebView message and owner changes on the UI thread.
static uint32_t clipboard_revision = 0;
static void clipboard_owner_changed(GtkClipboard *cb, GdkEventOwnerChange *event, gpointer data) {
    (void)cb; (void)event; (void)data;
    if (++clipboard_revision == 0) clipboard_revision = 1;
}

uint32_t tomoyo_wv_clipboard_revision(void) {
    GtkClipboard *cb = gtk_clipboard_get(GDK_SELECTION_CLIPBOARD);
    if (!cb || !gdk_display_supports_selection_notification(gtk_clipboard_get_display(cb))) return 0;
    if (!clipboard_revision) {
        g_signal_connect(cb, "owner-change", G_CALLBACK(clipboard_owner_changed), NULL);
        clipboard_revision = 1;
    }
    return clipboard_revision;
}

int tomoyo_wv_set_clipboard(const char *text) {
    if (!text) return 0;
    GtkClipboard *cb = gtk_clipboard_get(GDK_SELECTION_CLIPBOARD);
    if (!cb) return 0;
    gtk_clipboard_set_text(cb, text, -1);
    gtk_clipboard_store(cb);
    gchar *saved = gtk_clipboard_wait_for_text(cb);
    int ok = saved && strcmp(text, saved) == 0;
    g_free(saved);
    return ok;
}

void tomoyo_wv_set_clipboard_image(const char *path) {
    if (!path || !*path) return;
    GError *err = NULL;
    GdkPixbuf *pb = gdk_pixbuf_new_from_file(path, &err);
    if (err) g_error_free(err);
    if (!pb) return;
    GtkClipboard *cb = gtk_clipboard_get(GDK_SELECTION_CLIPBOARD);
    if (cb) {
        gtk_clipboard_set_image(cb, pb);
        gtk_clipboard_store(cb);
    }
    g_object_unref(pb);
}

char *tomoyo_wv_pick_folder(tomoyo_wv_t *h, const char *title) {
    GtkWindow *parent = (h && h->window) ? GTK_WINDOW(h->window) : NULL;
    GtkFileChooserNative *dlg = gtk_file_chooser_native_new(
        title ? title : "选择目录", parent, GTK_FILE_CHOOSER_ACTION_SELECT_FOLDER, "选择", "取消"
    );
    char *res = NULL;
    if (gtk_native_dialog_run(GTK_NATIVE_DIALOG(dlg)) == GTK_RESPONSE_ACCEPT) {
        res = gtk_file_chooser_get_filename(GTK_FILE_CHOOSER(dlg));
    }
    g_object_unref(dlg);
    return res;
}

char *tomoyo_wv_pick_file(tomoyo_wv_t *h, const char *title) {
    GtkWindow *parent = (h && h->window) ? GTK_WINDOW(h->window) : NULL;
    GtkFileChooserNative *dlg = gtk_file_chooser_native_new(
        title ? title : "选择文件", parent, GTK_FILE_CHOOSER_ACTION_OPEN, "选择", "取消"
    );
    char *res = NULL;
    if (gtk_native_dialog_run(GTK_NATIVE_DIALOG(dlg)) == GTK_RESPONSE_ACCEPT) {
        res = gtk_file_chooser_get_filename(GTK_FILE_CHOOSER(dlg));
    }
    g_object_unref(dlg);
    return res;
}

void tomoyo_wv_enable_devtools(tomoyo_wv_t *h) {
    if (!h || !h->webview) return;
    WebKitSettings *ws = webkit_web_view_get_settings(h->webview);
    if (ws) webkit_settings_set_enable_developer_extras(ws, TRUE);
    WebKitWebInspector *insp = webkit_web_view_get_inspector(h->webview);
    if (insp) webkit_web_inspector_show(insp);
}

void tomoyo_wv_free_str(char *s) {
    if (s) g_free(s);
}

typedef struct {
    void (*fn)(void *);
    void *data;
} idle_task_t;

static gboolean on_idle_run(gpointer ud) {
    idle_task_t *t = (idle_task_t *)ud;
    if (t && t->fn) t->fn(t->data);
    free(t);
    return G_SOURCE_REMOVE;
}

void tomoyo_wv_schedule_idle(void (*fn)(void *), void *data) {
    idle_task_t *t = (idle_task_t *)malloc(sizeof(idle_task_t));
    if (!t) return;
    t->fn = fn;
    t->data = data;
    g_idle_add(on_idle_run, t);
}

void tomoyo_wv_destroy(tomoyo_wv_t *h) {
    if (!h) return;
    if (h->css) g_object_unref(h->css);
    free(h);
}
