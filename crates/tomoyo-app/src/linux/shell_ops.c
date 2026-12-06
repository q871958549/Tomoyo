#include "shell_internal.h"
#ifdef GDK_WINDOWING_WAYLAND
#include <gdk/gdkwayland.h>
#endif
#include <stdlib.h>

int tomoyo_linux_ui_is_wayland(void) {
#ifdef GDK_WINDOWING_WAYLAND
    GdkDisplay *gd = gdk_display_get_default();
    return (gd && GDK_IS_WAYLAND_DISPLAY(gd)) ? 1 : 0;
#else
    return 0;
#endif
}

void tomoyo_linux_ui_get_size(tomoyo_app_t *a, int *ow, int *oh) {
    if (a && a->window) gtk_window_get_size(GTK_WINDOW(a->window), ow, oh);
    else { if (ow) *ow = 0; if (oh) *oh = 0; }
}

void tomoyo_linux_ui_show(tomoyo_app_t *a, int x, int y, int w, int h) {
    if (!a) return;
    a->prog_x = x; a->prog_y = y; a->prog_w = w; a->prog_h = h;
    a->last_w = w; a->last_h = h; a->last_x = x; a->last_y = y;
    a->ever_shown = 1;
    a->show_until = g_get_monotonic_time() + 180000;
    gtk_window_resize(GTK_WINDOW(a->window), w, h);
    if (!tomoyo_linux_ui_is_wayland()) gtk_window_move(GTK_WINDOW(a->window), x, y);
    gtk_entry_set_overwrite_mode(GTK_ENTRY(a->entry), FALSE);
    a->has_preedit = 0;
    gtk_widget_show_all(a->window);
    gtk_window_present(GTK_WINDOW(a->window));
    gtk_widget_grab_focus(a->entry);
}

void tomoyo_linux_ui_resize(tomoyo_app_t *a, int w, int h) {
    if (!a || a->in_user_resize || g_get_monotonic_time() < a->user_resize_until) return;
    if (w == a->last_w && h == a->last_h) return;
    a->prog_w = w; a->prog_h = h;
    a->last_w = w; a->last_h = h;
    gtk_window_resize(GTK_WINDOW(a->window), w, h);
}

void tomoyo_linux_ui_hide(tomoyo_app_t *a) {
    if (a) gtk_widget_hide(a->window);
}

int tomoyo_linux_ui_is_visible(tomoyo_app_t *a) {
    return (a && gtk_widget_get_visible(a->window)) ? 1 : 0;
}

void tomoyo_linux_ui_queue_draw(tomoyo_app_t *a) {
    if (a) gtk_widget_queue_draw(a->darea);
}

void tomoyo_linux_ui_screen_info(tomoyo_app_t *a, int *ox, int *oy, int *ow, int *oh, int *oscale) {
    GdkDisplay *d = gdk_display_get_default();
    GdkMonitor *m = d ? gdk_display_get_primary_monitor(d) : NULL;
    if (a && d && a->window && gtk_widget_get_window(a->window)) {
        GdkMonitor *cur = gdk_display_get_monitor_at_window(d, gtk_widget_get_window(a->window));
        if (cur) m = cur;
    }
    if (m) {
        GdkRectangle rc;
        gdk_monitor_get_workarea(m, &rc);
        *ox = rc.x; *oy = rc.y; *ow = rc.width; *oh = rc.height;
        int sf = gdk_monitor_get_scale_factor(m);
        *oscale = sf > 0 ? sf : 1;
    } else {
        *ox = 0; *oy = 0; *ow = 1920; *oh = 1080; *oscale = 1;
    }
}

void tomoyo_linux_ui_focus_entry(tomoyo_app_t *a) {
    if (!a || !a->window || !a->entry) return;
    int s = 0, e = 0;
    gboolean had_sel = gtk_editable_get_selection_bounds(GTK_EDITABLE(a->entry), &s, &e);
    int pos = gtk_editable_get_position(GTK_EDITABLE(a->entry));
    gtk_window_present(GTK_WINDOW(a->window));
    gtk_widget_grab_focus(a->entry);
    if (had_sel) gtk_editable_select_region(GTK_EDITABLE(a->entry), s, e);
    else gtk_editable_set_position(GTK_EDITABLE(a->entry), pos);
}

int tomoyo_linux_ui_is_active(tomoyo_app_t *a) { return (a && a->window && gtk_window_is_active(GTK_WINDOW(a->window))) ? 1 : 0; }

int tomoyo_linux_entry_has_selection(tomoyo_app_t *a) {
    int s = 0, e = 0;
    return (a && a->entry && gtk_editable_get_selection_bounds(GTK_EDITABLE(a->entry), &s, &e)) ? 1 : 0;
}

void tomoyo_linux_entry_edit_cmd(tomoyo_app_t *a, int op) {
    if (!a || !a->entry) return;
    if (op == 1) gtk_editable_cut_clipboard(GTK_EDITABLE(a->entry));
    else if (op == 2) gtk_editable_copy_clipboard(GTK_EDITABLE(a->entry));
    else if (op == 3) gtk_editable_paste_clipboard(GTK_EDITABLE(a->entry));
    else if (op == 4) gtk_editable_select_region(GTK_EDITABLE(a->entry), 0, -1);
}

typedef struct { void (*fn)(void *); void *data; } ui_idle_t;
static gboolean run_ui_idle(gpointer ud) {
    ui_idle_t *t = (ui_idle_t *)ud;
    if (t && t->fn) t->fn(t->data);
    free(t);
    return G_SOURCE_REMOVE;
}
void tomoyo_linux_schedule_idle(void (*fn)(void *), void *data) {
    ui_idle_t *t = (ui_idle_t *)malloc(sizeof(ui_idle_t));
    if (t) { t->fn = fn; t->data = data; g_idle_add(run_ui_idle, t); }
}

typedef struct { int (*fn)(void *); void *data; } ui_timer_t;
static gboolean run_timer_cb(gpointer ud) {
    ui_timer_t *t = (ui_timer_t *)ud;
    return (t && t->fn && t->fn(t->data)) ? G_SOURCE_CONTINUE : G_SOURCE_REMOVE;
}
uint32_t tomoyo_linux_add_timeout(uint32_t ms, int (*fn)(void *), void *data) {
    ui_timer_t *t = (ui_timer_t *)malloc(sizeof(ui_timer_t));
    if (!t) return 0;
    t->fn = fn; t->data = data;
    return g_timeout_add_full(G_PRIORITY_DEFAULT, ms, run_timer_cb, t, free);
}
void tomoyo_linux_remove_source(uint32_t id) { if (id) g_source_remove(id); }
void tomoyo_linux_ui_run(void) { gtk_main(); }
void tomoyo_linux_ui_quit(void) { gtk_main_quit(); }
void tomoyo_linux_ui_destroy(tomoyo_app_t *a) {
    if (!a) return;
    if (a->tray) g_object_unref(a->tray);
    if (a->css) g_object_unref(a->css);
    if (a->window) gtk_widget_destroy(a->window);
    free(a);
}
