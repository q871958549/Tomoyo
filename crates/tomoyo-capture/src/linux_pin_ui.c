#include <gtk/gtk.h>
#ifdef GDK_WINDOWING_WAYLAND
#include <gdk/gdkwayland.h>
#endif
#include <gdk-pixbuf/gdk-pixbuf.h>
#include <cairo.h>
#include <glib-unix.h>
#include <signal.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

typedef void (*cap_pin_menu_cb)(void *ctx, int cmd);

static GtkWidget *g_pin_menu = NULL;
static int g_pin_click_through = 0;
static int g_pin_sigusr1_registered = 0;

static void free_rgb_buf(guchar *pixels, gpointer ud) {
    (void)ud;
    free(pixels);
}

int tomoyo_cap_save_jpeg(const char *path, const uint8_t *bgra, int w, int h, int quality) {
    if (!path || !bgra || w <= 0 || h <= 0) return 0;
    size_t sz = (size_t)w * (size_t)h * 3;
    uint8_t *rgb = (uint8_t *)malloc(sz);
    if (!rgb) return 0;
    for (int y = 0; y < h; y++) {
        for (int x = 0; x < w; x++) {
            size_t si = ((size_t)y * (size_t)w + (size_t)x) * 4;
            size_t di = ((size_t)y * (size_t)w + (size_t)x) * 3;
            rgb[di] = bgra[si + 2];
            rgb[di + 1] = bgra[si + 1];
            rgb[di + 2] = bgra[si];
        }
    }
    GdkPixbuf *pb = gdk_pixbuf_new_from_data(rgb, GDK_COLORSPACE_RGB, FALSE, 8, w, h, w * 3, free_rgb_buf, NULL);
    if (!pb) {
        free(rgb);
        return 0;
    }
    int q = quality < 50 ? 50 : (quality > 100 ? 100 : quality);
    char qbuf[8];
    snprintf(qbuf, sizeof(qbuf), "%d", q);
    GError *err = NULL;
    gboolean ok = gdk_pixbuf_save(pb, path, "jpeg", &err, "quality", qbuf, NULL);
    if (err) g_error_free(err);
    g_object_unref(pb);
    return ok ? 1 : 0;
}

char *tomoyo_cap_save_dialog(const char *init_dir, const char *default_name, int *out_filter_idx) {
    if (out_filter_idx) *out_filter_idx = 1;
    if (!gtk_init_check(NULL, NULL)) return NULL;
    GtkFileChooserNative *dlg = gtk_file_chooser_native_new(
        "保存截图", NULL, GTK_FILE_CHOOSER_ACTION_SAVE, "保存", "取消"
    );
    if (!dlg) return NULL;
    GtkFileChooser *fc = GTK_FILE_CHOOSER(dlg);
    gtk_file_chooser_set_do_overwrite_confirmation(fc, TRUE);
    if (init_dir && init_dir[0]) gtk_file_chooser_set_current_folder(fc, init_dir);
    if (default_name && default_name[0]) gtk_file_chooser_set_current_name(fc, default_name);

    GtkFileFilter *f_png = gtk_file_filter_new();
    gtk_file_filter_set_name(f_png, "PNG 无损图片 (*.png)");
    gtk_file_filter_add_pattern(f_png, "*.png");
    gtk_file_chooser_add_filter(fc, f_png);

    GtkFileFilter *f_jpg = gtk_file_filter_new();
    gtk_file_filter_set_name(f_jpg, "JPEG 图片 (*.jpg)");
    gtk_file_filter_add_pattern(f_jpg, "*.jpg");
    gtk_file_filter_add_pattern(f_jpg, "*.jpeg");
    gtk_file_chooser_add_filter(fc, f_jpg);

    GtkFileFilter *f_bmp = gtk_file_filter_new();
    gtk_file_filter_set_name(f_bmp, "BMP 位图 (*.bmp)");
    gtk_file_filter_add_pattern(f_bmp, "*.bmp");
    gtk_file_chooser_add_filter(fc, f_bmp);

    gtk_file_chooser_set_filter(fc, f_png);

    char *out = NULL;
    if (gtk_native_dialog_run(GTK_NATIVE_DIALOG(dlg)) == GTK_RESPONSE_ACCEPT) {
        GtkFileFilter *active = gtk_file_chooser_get_filter(fc);
        if (out_filter_idx) {
            if (active == f_jpg) *out_filter_idx = 2;
            else if (active == f_bmp) *out_filter_idx = 3;
            else *out_filter_idx = 1;
        }
        gchar *fname = gtk_file_chooser_get_filename(fc);
        if (fname) {
            out = strdup(fname);
            g_free(fname);
        }
    }
    g_object_unref(dlg);
    for (int i = 0; i < 12 && gtk_events_pending(); i++) gtk_main_iteration_do(FALSE);
    return out;
}

void tomoyo_cap_pin_set_opacity(double opacity) {
    double op = opacity < 0.2 ? 0.2 : (opacity > 1.0 ? 1.0 : opacity);
    GList *tops = gtk_window_list_toplevels();
    for (GList *l = tops; l; l = l->next) {
        if (GTK_IS_WINDOW(l->data)) gtk_widget_set_opacity(GTK_WIDGET(l->data), op);
    }
    g_list_free(tops);
}

void tomoyo_cap_pin_set_click_through(int enabled) {
    g_pin_click_through = enabled ? 1 : 0;
    GList *tops = gtk_window_list_toplevels();
    for (GList *l = tops; l; l = l->next) {
        if (!GTK_IS_WINDOW(l->data) || gtk_window_get_window_type(GTK_WINDOW(l->data)) != GTK_WINDOW_TOPLEVEL) continue;
        if (g_pin_click_through) {
            cairo_region_t *empty = cairo_region_create();
            gtk_widget_input_shape_combine_region(GTK_WIDGET(l->data), empty);
            cairo_region_destroy(empty);
        } else {
            gtk_widget_input_shape_combine_region(GTK_WIDGET(l->data), NULL);
        }
    }
    g_list_free(tops);
}

static gboolean on_pin_sigusr1(gpointer ud) {
    (void)ud;
    GList *tops = gtk_window_list_toplevels();
    for (GList *l = tops; l; l = l->next) {
        if (!GTK_IS_WINDOW(l->data) || gtk_window_get_window_type(GTK_WINDOW(l->data)) != GTK_WINDOW_TOPLEVEL) continue;
        GtkWidget *w = GTK_WIDGET(l->data);
        if (gtk_widget_get_visible(w)) {
            gtk_widget_hide(w);
        } else {
            gtk_widget_show_all(w);
            gtk_window_present(GTK_WINDOW(w));
            if (g_pin_click_through) {
                tomoyo_cap_pin_set_click_through(0);
            }
        }
    }
    g_list_free(tops);
    return G_SOURCE_CONTINUE;
}

void tomoyo_cap_pin_register_sigusr1(void) {
    if (!g_pin_sigusr1_registered) {
        g_pin_sigusr1_registered = 1;
        g_unix_signal_add(SIGUSR1, on_pin_sigusr1, NULL);
    }
}

int tomoyo_cap_send_sigusr1(int pid) {
    if (pid <= 0) return 0;
    if (kill((pid_t)pid, 0) != 0) return -1;
    return kill((pid_t)pid, SIGUSR1) == 0 ? 1 : 0;
}

typedef struct {
    cap_pin_menu_cb cb;
    void *ctx;
    int cmd;
} pin_menu_item_ctx_t;

static void on_pin_menu_item_activate(GtkMenuItem *mi, gpointer ud) {
    (void)mi;
    pin_menu_item_ctx_t *mc = (pin_menu_item_ctx_t *)ud;
    if (mc && mc->cb) mc->cb(mc->ctx, mc->cmd);
}

static void free_pin_menu_ctx(gpointer data, GClosure *closure) {
    (void)closure;
    free(data);
}

static void add_pin_menu_item(
    GtkWidget *menu, const char *label, int is_check, int checked,
    cap_pin_menu_cb cb, void *ctx, int cmd
) {
    GtkWidget *mi = is_check
        ? gtk_check_menu_item_new_with_label(label)
        : gtk_menu_item_new_with_label(label);
    if (is_check) gtk_check_menu_item_set_active(GTK_CHECK_MENU_ITEM(mi), checked ? TRUE : FALSE);
    pin_menu_item_ctx_t *mc = (pin_menu_item_ctx_t *)malloc(sizeof(pin_menu_item_ctx_t));
    if (mc) {
        mc->cb = cb; mc->ctx = ctx; mc->cmd = cmd;
        g_signal_connect_data(mi, "activate", G_CALLBACK(on_pin_menu_item_activate), mc, free_pin_menu_ctx, 0);
    }
    gtk_menu_shell_append(GTK_MENU_SHELL(menu), mi);
}

static int g_pin_custom_drag = 0;

int tomoyo_cap_pin_custom_drag_enabled(void) {
    return g_pin_custom_drag;
}

void tomoyo_cap_win_set_custom_drag(int enabled) {
    g_pin_custom_drag = enabled ? 1 : 0;
}

void tomoyo_cap_win_move_resize_top(int x, int y, int w, int h) {
    GList *tops = gtk_window_list_toplevels();
    for (GList *l = tops; l; l = l->next) {
        if (GTK_IS_WINDOW(l->data) && gtk_window_get_window_type(GTK_WINDOW(l->data)) == GTK_WINDOW_TOPLEVEL) {
            gtk_window_move(GTK_WINDOW(l->data), x, y);
            gtk_window_resize(GTK_WINDOW(l->data), w, h);
            break;
        }
    }
    g_list_free(tops);
}

int tomoyo_cap_win_get_pos(int *ox, int *oy) {
    int ok = 0;
    GList *tops = gtk_window_list_toplevels();
    for (GList *l = tops; l; l = l->next) {
        if (GTK_IS_WINDOW(l->data) && gtk_window_get_window_type(GTK_WINDOW(l->data)) == GTK_WINDOW_TOPLEVEL) {
#ifdef GDK_WINDOWING_WAYLAND
            GdkWindow *gw = gtk_widget_get_window(GTK_WIDGET(l->data));
            if (gw && GDK_IS_WAYLAND_WINDOW(gw)) {
                break;
            }
#endif
            int x = 0, y = 0;
            gtk_window_get_position(GTK_WINDOW(l->data), &x, &y);
            if (ox) *ox = x;
            if (oy) *oy = y;
            ok = 1;
            break;
        }
    }
    g_list_free(tops);
    return ok;
}

void tomoyo_cap_pin_popup_menu(
    int has_text, double opacity, int click_through, int ocr_active,
    int mini_thumb, int show_grid, int has_closed_pin, const char *filter_lbl, cap_pin_menu_cb cb, void *ctx
) {
    if (g_pin_menu) {
        gtk_widget_destroy(g_pin_menu);
        g_pin_menu = NULL;
    }
    GtkWidget *menu = gtk_menu_new();
    g_pin_menu = menu;
    int pct = (int)(opacity * 100.0 + 0.5);
    char op_dec[64], filt_item[96];
    snprintf(op_dec, sizeof(op_dec), "降低透明度 (-15%% · 当前 %d%%)", pct);
    snprintf(filt_item, sizeof(filt_item), "渲染模式: %s (P)", filter_lbl ? filter_lbl : "自动");

    if (has_text) {
        add_pin_menu_item(menu, "复制原始文本 (Ctrl+C)", 0, 0, cb, ctx, 1);
        add_pin_menu_item(menu, "复制为图片", 0, 0, cb, ctx, 10);
    } else {
        add_pin_menu_item(menu, "复制原图 (Ctrl+C)", 0, 0, cb, ctx, 1);
        add_pin_menu_item(menu, "复制当前视野/缩放图 (Ctrl+Shift+C)", 0, 0, cb, ctx, 10);
    }
    add_pin_menu_item(menu, "复制色值 (C / Shift+C 切格式)", 0, 0, cb, ctx, 11);
    add_pin_menu_item(menu, "另存为图片 (Ctrl+S)", 0, 0, cb, ctx, 2);
    gtk_menu_shell_append(GTK_MENU_SHELL(menu), gtk_separator_menu_item_new());
    add_pin_menu_item(menu, "划选文字模式 (T)", 1, ocr_active, cb, ctx, 13);
    if (!has_text) {
        add_pin_menu_item(menu, "静默识别并复制文字 (Shift+O)", 0, 0, cb, ctx, 12);
        add_pin_menu_item(menu, "OCR 识图审校窗 (O)", 0, 0, cb, ctx, 3);
    }
    add_pin_menu_item(menu, has_text ? "翻译原文 (L)" : "截图翻译 (L)", 0, 0, cb, ctx, 4);
    gtk_menu_shell_append(GTK_MENU_SHELL(menu), gtk_separator_menu_item_new());
    add_pin_menu_item(menu, "100% 原始尺寸 (1 / 0)", 0, 0, cb, ctx, 20);
    add_pin_menu_item(menu, "适配屏幕 (Shift+0)", 0, 0, cb, ctx, 14);
    add_pin_menu_item(menu, "迷你缩略图 (M)", 1, mini_thumb, cb, ctx, 15);
    add_pin_menu_item(menu, filt_item, 0, 0, cb, ctx, 16);
    add_pin_menu_item(menu, "高倍显示像素网格 (>=400%)", 1, show_grid, cb, ctx, 17);
    add_pin_menu_item(menu, op_dec, 0, 0, cb, ctx, 6);
    add_pin_menu_item(menu, "提高透明度 (+15%)", 0, 0, cb, ctx, 7);
    add_pin_menu_item(menu, "鼠标穿透 (Alt+X)", 1, click_through, cb, ctx, 8);
    add_pin_menu_item(menu, "重置 100% 与不透明度 (R)", 0, 0, cb, ctx, 5);
    gtk_menu_shell_append(GTK_MENU_SHELL(menu), gtk_separator_menu_item_new());
    add_pin_menu_item(menu, "↺ 恢复刚关闭的贴图 (Ctrl+Shift+Z)", 0, 0, cb, ctx, 21);
    GList *children = gtk_container_get_children(GTK_CONTAINER(menu));
    GList *last = g_list_last(children);
    if (last && last->data && !has_closed_pin) {
        gtk_widget_set_sensitive(GTK_WIDGET(last->data), FALSE);
    }
    g_list_free(children);
    add_pin_menu_item(menu, "关闭贴图 (双击 / 中键 / Esc)", 0, 0, cb, ctx, 9);

    gtk_widget_show_all(menu);
    gtk_menu_popup_at_pointer(GTK_MENU(menu), NULL);
}

static gboolean apply_pin_title_idle(gpointer ud) {
    char *title = (char *)ud;
    GList *tops = gtk_window_list_toplevels();
    for (GList *l = tops; l; l = l->next) {
        if (GTK_IS_WINDOW(l->data)) {
            gtk_window_set_title(GTK_WINDOW(l->data), title ? title : "Tomoyo Pin");
        }
    }
    g_list_free(tops);
    free(title);
    return G_SOURCE_REMOVE;
}

void tomoyo_cap_pin_set_title(const char *title) {
    g_idle_add(apply_pin_title_idle, strdup(title ? title : "Tomoyo Pin"));
}
