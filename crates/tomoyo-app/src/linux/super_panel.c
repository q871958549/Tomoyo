#include <gtk/gtk.h>
#ifdef GDK_WINDOWING_WAYLAND
#include <gdk/gdkwayland.h>
#endif
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>

typedef void (*tomoyo_sp_pick_cb)(void *ctx, int idx);

static GtkWidget *g_sp_win = NULL;
static GtkCssProvider *g_sp_css = NULL;
static tomoyo_sp_pick_cb g_sp_cb = NULL;
static void *g_sp_ctx = NULL;
static size_t g_sp_count = 0;
static gint64 g_sp_guard_until_us = 0;
static uint64_t g_sp_seq = 0;

static GtkWidget *g_sp_trans_box = NULL;
static GtkWidget *g_sp_trans_main = NULL;
static GtkWidget *g_sp_trans_meta = NULL;
static GtkWidget *g_sp_trans_dict = NULL;
static GtkWidget *g_sp_trans_btns = NULL;
static GtkWidget *g_sp_btn_copy = NULL;

void tomoyo_linux_super_panel_close(void) {
    if (g_sp_win) {
        GtkWidget *w = g_sp_win;
        g_sp_win = NULL;
        g_sp_cb = NULL;
        g_sp_ctx = NULL;
        g_sp_count = 0;
        g_sp_seq = 0;
        g_sp_guard_until_us = 0;
        g_sp_trans_box = NULL;
        g_sp_trans_main = NULL;
        g_sp_trans_meta = NULL;
        g_sp_trans_dict = NULL;
        g_sp_trans_btns = NULL;
        g_sp_btn_copy = NULL;
        gtk_widget_destroy(w);
    }
}

static void dispatch_pick(int idx) {
    tomoyo_sp_pick_cb cb = g_sp_cb;
    void *ctx = g_sp_ctx;
    tomoyo_linux_super_panel_close();
    if (cb) cb(ctx, idx);
}

static void on_btn_clicked(GtkButton *b, gpointer ud) {
    (void)b;
    dispatch_pick(GPOINTER_TO_INT(ud));
}

static gboolean on_sp_key(GtkWidget *w, GdkEventKey *ev, gpointer ud) {
    (void)w; (void)ud;
    if (ev->keyval == GDK_KEY_Escape) {
        tomoyo_linux_super_panel_close();
        return TRUE;
    }
    if (ev->keyval >= GDK_KEY_1 && ev->keyval <= GDK_KEY_6) {
        size_t idx = (size_t)(ev->keyval - GDK_KEY_1);
        if (idx < g_sp_count) {
            dispatch_pick((int)idx);
            return TRUE;
        }
    }
    return FALSE;
}

static gboolean on_sp_focus_out(GtkWidget *w, GdkEventFocus *ev, gpointer ud) {
    (void)w; (void)ev; (void)ud;
    if (g_get_monotonic_time() >= g_sp_guard_until_us) {
        tomoyo_linux_super_panel_close();
    }
    return FALSE;
}

static void apply_sp_css(
    GtkWidget *win, uint32_t bg_rgb, uint32_t fg_rgb, uint32_t muted_rgb,
    uint32_t border_rgb, uint32_t accent_rgb, const char *font_css
) {
    if (!g_sp_css) g_sp_css = gtk_css_provider_new();
    const char *fam = (font_css && font_css[0]) ? font_css : "sans-serif";
    unsigned ar = (accent_rgb >> 16) & 0xff, ag = (accent_rgb >> 8) & 0xff, ab = accent_rgb & 0xff;
    gchar *css = g_strdup_printf(
        "window#tomoyo-sp { background-color: #%06x; border: 1px solid #%06x; border-radius: 10px; } "
        "label#tomoyo-sp-hdr { color: #%06x; font-family: %s; font-size: 12px; padding: 6px 10px 4px 10px; } "
        "box#tomoyo-sp-trans { background-color: rgba(%u,%u,%u,0.08); border: 1px solid rgba(%u,%u,%u,0.22); border-radius: 8px; padding: 8px 10px; margin: 2px 4px 6px 4px; } "
        "label#tomoyo-sp-tmain { color: #%06x; font-family: %s; font-size: 13.5px; font-weight: 500; } "
        "label#tomoyo-sp-tmeta { color: #%06x; font-family: %s; font-size: 11px; } "
        "label#tomoyo-sp-tdict { color: #%06x; font-family: %s; font-size: 11.5px; } "
        "button.tomoyo-sp-mini { background: rgba(%u,%u,%u,0.14); background-image: none; color: #%06x; "
        "font-family: %s; font-size: 11.5px; border: none; border-radius: 5px; padding: 3px 8px; min-height: 22px; box-shadow: none; } "
        "button.tomoyo-sp-mini:hover { background-color: rgba(%u,%u,%u,0.28); } "
        "button.tomoyo-sp-btn { background: transparent; background-image: none; color: #%06x; "
        "font-family: %s; font-size: 13px; border: none; border-radius: 6px; padding: 6px 10px; box-shadow: none; } "
        "button.tomoyo-sp-btn:hover, button.tomoyo-sp-btn:focus { background-color: rgba(%u,%u,%u,0.16); color: #%06x; }",
        bg_rgb & 0xffffff, border_rgb & 0xffffff,
        muted_rgb & 0xffffff, fam,
        ar, ag, ab, ar, ag, ab,
        fg_rgb & 0xffffff, fam,
        muted_rgb & 0xffffff, fam,
        fg_rgb & 0xffffff, fam,
        ar, ag, ab, fg_rgb & 0xffffff, fam,
        ar, ag, ab,
        fg_rgb & 0xffffff, fam,
        ar, ag, ab, fg_rgb & 0xffffff);
    if (css) {
        gtk_css_provider_load_from_data(g_sp_css, css, -1, NULL);
        g_free(css);
    }
    gtk_style_context_add_provider_for_screen(
        gtk_widget_get_screen(win), GTK_STYLE_PROVIDER(g_sp_css), GTK_STYLE_PROVIDER_PRIORITY_APPLICATION);
}

static void position_near_pointer(GtkWindow *win, int width_px, int est_h) {
#ifdef GDK_WINDOWING_WAYLAND
    GdkDisplay *gd = gdk_display_get_default();
    if (gd && GDK_IS_WAYLAND_DISPLAY(gd)) return;
#endif
    GdkDisplay *d = gdk_display_get_default();
    GdkSeat *seat = d ? gdk_display_get_default_seat(d) : NULL;
    GdkDevice *ptr = seat ? gdk_seat_get_pointer(seat) : NULL;
    if (!d || !ptr) return;
    int px = 120, py = 120;
    gdk_device_get_position(ptr, NULL, &px, &py);
    GdkMonitor *mon = gdk_display_get_monitor_at_point(d, px, py);
    GdkRectangle wa = { 0, 0, 1920, 1080 };
    if (mon) gdk_monitor_get_workarea(mon, &wa);
    int x = (px + 10 + width_px > wa.x + wa.width) ? (wa.x + wa.width - width_px - 8) : (px + 10);
    int y = (py + 10 + est_h > wa.y + wa.height) ? (wa.y + wa.height - est_h - 8) : (py + 10);
    if (x < wa.x) x = wa.x + 8;
    if (y < wa.y) y = wa.y + 8;
    gtk_window_move(win, x, y);
}

static GtkWidget *make_wrap_label(const char *name, const char *initial) {
    GtkWidget *lbl = gtk_label_new(initial ? initial : "");
    gtk_widget_set_name(lbl, name);
    gtk_label_set_xalign(GTK_LABEL(lbl), 0.0f);
    gtk_label_set_line_wrap(GTK_LABEL(lbl), TRUE);
    gtk_label_set_line_wrap_mode(GTK_LABEL(lbl), PANGO_WRAP_WORD_CHAR);
    gtk_label_set_max_width_chars(GTK_LABEL(lbl), 36);
    gtk_label_set_selectable(GTK_LABEL(lbl), FALSE);
    return lbl;
}

void tomoyo_linux_super_panel_show(
    const char *header, const char *const *labels, size_t n,
    uint32_t bg_rgb, uint32_t fg_rgb, uint32_t muted_rgb,
    uint32_t border_rgb, uint32_t accent_rgb, const char *font_css,
    int show_inline_trans, uint64_t seq, const char *loading_label,
    const char *copy_label, const char *open_label,
    tomoyo_sp_pick_cb on_pick, void *ctx
) {
    tomoyo_linux_super_panel_close();
    if (!labels || n == 0) return;
    if (n > 6) n = 6;
    int width_px = show_inline_trans ? 316 : 240;

    GtkWidget *win = gtk_window_new(GTK_WINDOW_TOPLEVEL);
    gtk_widget_set_name(win, "tomoyo-sp");
    gtk_window_set_title(GTK_WINDOW(win), "Tomoyo Super Panel");
    GdkScreen *scr = gdk_screen_get_default();
    GdkVisual *vis = scr ? gdk_screen_get_rgba_visual(scr) : NULL;
    if (vis) gtk_widget_set_visual(win, vis);
    GtkWidget *zero_hb = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 0);
    gtk_widget_set_size_request(zero_hb, 0, 0);
    gtk_widget_set_no_show_all(zero_hb, TRUE);
    gtk_window_set_titlebar(GTK_WINDOW(win), zero_hb);
    gtk_window_set_decorated(GTK_WINDOW(win), FALSE);
    gtk_window_set_resizable(GTK_WINDOW(win), FALSE);
    gtk_window_set_skip_taskbar_hint(GTK_WINDOW(win), TRUE);
    gtk_window_set_skip_pager_hint(GTK_WINDOW(win), TRUE);
    gtk_window_set_keep_above(GTK_WINDOW(win), TRUE);
    gtk_widget_set_size_request(win, width_px, -1);
    apply_sp_css(win, bg_rgb, fg_rgb, muted_rgb, border_rgb, accent_rgb, font_css);

    GtkWidget *vbox = gtk_box_new(GTK_ORIENTATION_VERTICAL, 2);
    gtk_container_set_border_width(GTK_CONTAINER(vbox), 6);
    GtkWidget *hdr = gtk_label_new(header ? header : "Tomoyo");
    gtk_widget_set_name(hdr, "tomoyo-sp-hdr");
    gtk_label_set_xalign(GTK_LABEL(hdr), 0.0f);
    gtk_label_set_ellipsize(GTK_LABEL(hdr), PANGO_ELLIPSIZE_END);
    gtk_label_set_max_width_chars(GTK_LABEL(hdr), show_inline_trans ? 36 : 28);
    gtk_box_pack_start(GTK_BOX(vbox), hdr, FALSE, FALSE, 0);

    if (show_inline_trans) {
        g_sp_seq = seq;
        g_sp_trans_box = gtk_box_new(GTK_ORIENTATION_VERTICAL, 4);
        gtk_widget_set_name(g_sp_trans_box, "tomoyo-sp-trans");
        g_sp_trans_main = make_wrap_label("tomoyo-sp-tmain", loading_label ? loading_label : "正在极速翻译…");
        g_sp_trans_meta = make_wrap_label("tomoyo-sp-tmeta", "");
        g_sp_trans_dict = make_wrap_label("tomoyo-sp-tdict", "");
        gtk_widget_set_no_show_all(g_sp_trans_meta, TRUE);
        gtk_widget_set_no_show_all(g_sp_trans_dict, TRUE);

        g_sp_trans_btns = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 6);
        gtk_widget_set_no_show_all(g_sp_trans_btns, TRUE);
        g_sp_btn_copy = gtk_button_new_with_label(copy_label ? copy_label : "复制译文");
        gtk_style_context_add_class(gtk_widget_get_style_context(g_sp_btn_copy), "tomoyo-sp-mini");
        g_signal_connect(g_sp_btn_copy, "clicked", G_CALLBACK(on_btn_clicked), GINT_TO_POINTER(-10));
        GtkWidget *btn_open = gtk_button_new_with_label(open_label ? open_label : "多源对照");
        gtk_style_context_add_class(gtk_widget_get_style_context(btn_open), "tomoyo-sp-mini");
        g_signal_connect(btn_open, "clicked", G_CALLBACK(on_btn_clicked), GINT_TO_POINTER(-11));
        gtk_box_pack_start(GTK_BOX(g_sp_trans_btns), g_sp_btn_copy, FALSE, FALSE, 0);
        gtk_box_pack_start(GTK_BOX(g_sp_trans_btns), btn_open, FALSE, FALSE, 0);
        gtk_widget_show(g_sp_btn_copy);
        gtk_widget_show(btn_open);

        gtk_box_pack_start(GTK_BOX(g_sp_trans_box), g_sp_trans_main, FALSE, FALSE, 0);
        gtk_box_pack_start(GTK_BOX(g_sp_trans_box), g_sp_trans_meta, FALSE, FALSE, 0);
        gtk_box_pack_start(GTK_BOX(g_sp_trans_box), g_sp_trans_dict, FALSE, FALSE, 0);
        gtk_box_pack_start(GTK_BOX(g_sp_trans_box), g_sp_trans_btns, FALSE, FALSE, 2);
        gtk_box_pack_start(GTK_BOX(vbox), g_sp_trans_box, FALSE, FALSE, 0);
    }

    GtkWidget *first_btn = NULL;
    for (size_t i = 0; i < n; i++) {
        char buf[192];
        snprintf(buf, sizeof(buf), "%zu. %s", i + 1, labels[i] ? labels[i] : "");
        GtkWidget *btn = gtk_button_new_with_label(buf);
        gtk_style_context_add_class(gtk_widget_get_style_context(btn), "tomoyo-sp-btn");
        GtkWidget *child = gtk_bin_get_child(GTK_BIN(btn));
        if (GTK_IS_LABEL(child)) {
            gtk_label_set_xalign(GTK_LABEL(child), 0.0f);
            gtk_label_set_ellipsize(GTK_LABEL(child), PANGO_ELLIPSIZE_END);
        }
        g_signal_connect(btn, "clicked", G_CALLBACK(on_btn_clicked), GINT_TO_POINTER((int)i));
        gtk_box_pack_start(GTK_BOX(vbox), btn, FALSE, FALSE, 0);
        if (!first_btn) first_btn = btn;
    }
    gtk_container_add(GTK_CONTAINER(win), vbox);
    g_signal_connect(win, "key-press-event", G_CALLBACK(on_sp_key), NULL);
    g_signal_connect(win, "focus-out-event", G_CALLBACK(on_sp_focus_out), NULL);

    g_sp_win = win; g_sp_cb = on_pick; g_sp_ctx = ctx; g_sp_count = n;
    g_sp_guard_until_us = g_get_monotonic_time() + 300000;
    position_near_pointer(GTK_WINDOW(win), width_px, (show_inline_trans ? 110 : 44) + (int)n * 34);
    gtk_widget_show_all(win);
    gtk_window_present(GTK_WINDOW(win));
    if (first_btn) gtk_widget_grab_focus(first_btn);
}

void tomoyo_linux_super_panel_set_trans(
    uint64_t seq, int ok, const char *translated, const char *meta, const char *dict
) {
    if (!g_sp_win || seq != g_sp_seq || !g_sp_trans_box || !g_sp_trans_main) return;
    gtk_label_set_text(GTK_LABEL(g_sp_trans_main), (translated && translated[0]) ? translated : "");
    if (g_sp_trans_meta) {
        if (meta && meta[0]) {
            gtk_label_set_text(GTK_LABEL(g_sp_trans_meta), meta);
            gtk_widget_show(g_sp_trans_meta);
        } else {
            gtk_widget_hide(g_sp_trans_meta);
        }
    }
    if (g_sp_trans_dict) {
        if (dict && dict[0]) {
            gtk_label_set_text(GTK_LABEL(g_sp_trans_dict), dict);
            gtk_widget_show(g_sp_trans_dict);
        } else {
            gtk_widget_hide(g_sp_trans_dict);
        }
    }
    if (g_sp_btn_copy) {
        if (ok) gtk_widget_show(g_sp_btn_copy);
        else gtk_widget_hide(g_sp_btn_copy);
    }
    if (g_sp_trans_btns) gtk_widget_show(g_sp_trans_btns);
    gtk_widget_show(g_sp_trans_box);
    g_sp_guard_until_us = g_get_monotonic_time() + 220000;
    gtk_widget_queue_resize(g_sp_win);
    gtk_window_resize(GTK_WINDOW(g_sp_win), 316, 1);
}
