#include "linux_cap_internal.h"
#include <gdk/gdkwayland.h>
#include <stdlib.h>

static GtkWindow *first_toplevel_win(void) {
    GList *tops = gtk_window_list_toplevels();
    GtkWindow *found = NULL;
    for (GList *l = tops; l; l = l->next) {
        if (GTK_IS_WINDOW(l->data) && gtk_window_get_window_type(GTK_WINDOW(l->data)) == GTK_WINDOW_TOPLEVEL) {
            found = GTK_WINDOW(l->data);
            break;
        }
    }
    g_list_free(tops);
    return found;
}

void tomoyo_cap_damage(const GdkRectangle *rects, size_t count, int w, int h) {
    if (!g_tomoyo_cap_overlay) return;
    GtkWidget *area = g_tomoyo_cap_overlay->darea;
    // Convert snapshot pixels to logical widget coordinates. Round
    // outwards and keep the samples used by Cairo at fractional scales.
    double sx = (double)gtk_widget_get_allocated_width(area) / w;
    double sy = (double)gtk_widget_get_allocated_height(area) / h;
    for (size_t i = 0; i < count; i++) {
        const GdkRectangle *r = &rects[i];
        int x = (int)(r->x * sx), y = (int)(r->y * sy);
        gtk_widget_queue_draw_area(area, x - 2, y - 2, (int)(r->width * sx) + 6, (int)(r->height * sy) + 6);
    }
}

void tomoyo_cap_win_redraw(void) {
    GList *tops = gtk_window_list_toplevels();
    for (GList *l = tops; l; l = l->next) {
        if (GTK_IS_WIDGET(l->data)) gtk_widget_queue_draw(GTK_WIDGET(l->data));
    }
    g_list_free(tops);
}

static gboolean redraw_once_cb(gpointer ud) {
    (void)ud;
    tomoyo_cap_win_redraw();
    return G_SOURCE_REMOVE;
}

void tomoyo_cap_schedule_redraw(int ms) {
    g_timeout_add((guint)(ms > 0 ? ms : 50), redraw_once_cb, NULL);
}

void tomoyo_cap_win_resize_top(int w, int h) {
    GtkWindow *win = first_toplevel_win();
    if (win) gtk_window_resize(win, w, h);
}

void tomoyo_cap_win_begin_drag(int btn, int rx, int ry) {
    if (g_tomoyo_cap_active_pin && g_tomoyo_cap_active_pin->win && g_tomoyo_cap_active_pin->last_time != 0) {
        gtk_window_begin_move_drag(
            GTK_WINDOW(g_tomoyo_cap_active_pin->win),
            btn,
            (gint)g_tomoyo_cap_active_pin->last_rx,
            (gint)g_tomoyo_cap_active_pin->last_ry,
            g_tomoyo_cap_active_pin->last_time
        );
        return;
    }
    GtkWindow *win = first_toplevel_win();
    if (win) gtk_window_begin_move_drag(win, btn, rx, ry, GDK_CURRENT_TIME);
}

void tomoyo_cap_win_quit(void) { gtk_main_quit(); }

void tomoyo_cap_set_cursor(int kind) {
    GList *tops = gtk_window_list_toplevels();
    for (GList *l = tops; l; l = l->next) {
        if (GTK_IS_WIDGET(l->data) && gtk_widget_get_window(GTK_WIDGET(l->data))) {
            GdkCursorType ct = GDK_CROSSHAIR;
            if (kind == 1) ct = GDK_HAND2;
            else if (kind == 2) ct = GDK_FLEUR;
            else if (kind == 3) ct = GDK_TOP_LEFT_CORNER;
            else if (kind == 4) ct = GDK_TOP_RIGHT_CORNER;
            else if (kind == 5) ct = GDK_SB_V_DOUBLE_ARROW;
            else if (kind == 6) ct = GDK_SB_H_DOUBLE_ARROW;
            else if (kind == 7) ct = GDK_XTERM;
            GdkCursor *cur = gdk_cursor_new_for_display(gdk_display_get_default(), ct);
            if (cur) {
                gdk_window_set_cursor(gtk_widget_get_window(GTK_WIDGET(l->data)), cur);
                GtkWidget *ch = GTK_IS_BIN(l->data) ? gtk_bin_get_child(GTK_BIN(l->data)) : NULL;
                if (ch && gtk_widget_get_window(ch)) gdk_window_set_cursor(gtk_widget_get_window(ch), cur);
                g_object_unref(cur);
            }
        }
    }
    g_list_free(tops);
}

static void free_pixbuf_data(guchar *pixels, gpointer ud) { (void)ud; free(pixels); }

int tomoyo_cap_clip_set_bgra(const uint8_t *bgra, int w, int h) {
    if (!tomoyo_cap_ensure_gtk() || !bgra || w <= 0 || h <= 0) return 0;
    size_t sz = (size_t)w * (size_t)h * 4;
    uint8_t *rgba = (uint8_t *)malloc(sz);
    if (!rgba) return 0;
    for (int y = 0; y < h; y++) {
        for (int x = 0; x < w; x++) {
            size_t i = ((size_t)y * w + x) * 4;
            rgba[i] = bgra[i + 2]; rgba[i + 1] = bgra[i + 1]; rgba[i + 2] = bgra[i]; rgba[i + 3] = bgra[i + 3];
        }
    }
    GdkPixbuf *pb = gdk_pixbuf_new_from_data(rgba, GDK_COLORSPACE_RGB, TRUE, 8, w, h, w * 4, free_pixbuf_data, NULL);
    GtkClipboard *cb = gtk_clipboard_get(GDK_SELECTION_CLIPBOARD);
    if (cb && pb) {
        gtk_clipboard_set_image(cb, pb);
        gtk_clipboard_set_can_store(cb, NULL, 0);
        gtk_clipboard_store(cb);
        GdkDisplay *d = gdk_display_get_default();
        if (d) gdk_display_flush(d);
        for (int i = 0; i < 20 && gtk_events_pending(); i++) gtk_main_iteration_do(FALSE);
    }
    if (!pb) return 0;
    g_object_unref(pb);
    if (!cb) return 0;
    GdkDisplay *display = gtk_clipboard_get_display(cb);
    return GDK_IS_WAYLAND_DISPLAY(display) && !gdk_display_supports_clipboard_persistence(display) ? 2 : 1;
}

int tomoyo_cap_hold_image(void) {
    GtkWidget *d = gtk_message_dialog_new(NULL, 0, GTK_MESSAGE_INFO, GTK_BUTTONS_NONE,
        "%s", "请在关闭此窗口前粘贴图片");
    gtk_window_set_title(GTK_WINDOW(d), "Tomoyo");
    gtk_message_dialog_format_secondary_text(GTK_MESSAGE_DIALOG(d), "%s",
        "主程序未接收图片。切到目标窗口粘贴，或将图片另存为文件。");
    gtk_dialog_add_buttons(GTK_DIALOG(d), "另存为…", GTK_RESPONSE_ACCEPT, "关闭", GTK_RESPONSE_CLOSE, NULL);
    int response = gtk_dialog_run(GTK_DIALOG(d));
    gtk_widget_destroy(d);
    return response == GTK_RESPONSE_ACCEPT;
}
