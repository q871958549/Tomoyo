#include <gtk/gtk.h>
#include <gdk/gdkwayland.h>
#include <wayland-client.h>
#include <cairo.h>
#include <pango/pangocairo.h>
#include <X11/Xlib.h>
#include <X11/Xutil.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

typedef void (*cap_draw_cb)(void *ctx, void *cr, int w, int h);
typedef int (*cap_key_cb)(void *ctx, uint32_t keyval, uint32_t state);
typedef int (*cap_mouse_cb)(void *ctx, int kind, int x, int y, int delta, int btn);
typedef void (*cap_cmd_cb)(void *ctx, uint32_t cmd);
void *tomoyo_cap_attach_fullscreen_overlay(GtkWidget *win);
void tomoyo_cap_detach_fullscreen_overlay(void **p);

typedef struct {
    GtkWidget *win;
    GtkWidget *darea;
    int fullscreen;
    void *ctx;
    cap_draw_cb on_draw;
    cap_key_cb on_key;
    cap_mouse_cb on_mouse;
    cap_cmd_cb on_cmd;
    guint snap_tick;
    int (*advance)(void *);
    double last_rx;
    double last_ry;
    guint32 last_time;
} cap_win_t;

// Only the fullscreen drawing area owns the snap clock. Pin windows and
// modal dialogs must not redirect its damage or keep the callback alive.
static cap_win_t *overlay;
static gboolean on_snap_tick(GtkWidget *area, GdkFrameClock *clock, gpointer data) {
    (void)area; (void)clock;
    cap_win_t *c = data;
    if (c->advance(c->ctx)) return G_SOURCE_CONTINUE;
    c->snap_tick = 0;
    return G_SOURCE_REMOVE;
}
void tomoyo_cap_request_tick(int (*advance)(void *)) {
    cap_win_t *c = overlay;
    if (!c || c->snap_tick) return;
    c->advance = advance;
    c->snap_tick = gtk_widget_add_tick_callback(c->darea, on_snap_tick, c, NULL);
}

void tomoyo_cap_free(void *p) { if (p) free(p); }

static int ensure_gtk(void) { return gtk_init_check(NULL, NULL) ? 1 : 0; }

static void free_pixbuf_data(guchar *pixels, gpointer ud) { (void)ud; free(pixels); }

int tomoyo_cap_clip_set_bgra(const uint8_t *bgra, int w, int h) {
    if (!ensure_gtk() || !bgra || w <= 0 || h <= 0) return 0;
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
    // A Wayland selection is served by its owner. GTK's store() cannot
    // acknowledge a transfer when there is no persistence service.
    GdkDisplay *display = gtk_clipboard_get_display(cb);
    return GDK_IS_WAYLAND_DISPLAY(display) && !gdk_display_supports_clipboard_persistence(display) ? 2 : 1;
}

// Only used by a standalone capture when both the host and wl-copy are
// unavailable. Keep serving transfers while another app has keyboard focus.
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

void tomoyo_cap_clip_set_text(const char *txt) {
    if (!ensure_gtk() || !txt) return;
    GtkClipboard *cb = gtk_clipboard_get(GDK_SELECTION_CLIPBOARD);
    if (cb) {
        gtk_clipboard_set_text(cb, txt, -1);
        gtk_clipboard_set_can_store(cb, NULL, 0);
        gtk_clipboard_store(cb);
        GdkDisplay *d = gdk_display_get_default();
        if (d) gdk_display_flush(d);
        for (int i = 0; i < 15 && gtk_events_pending(); i++) gtk_main_iteration_do(FALSE);
    }
}

char *tomoyo_cap_clip_get_text(void) {
    if (!ensure_gtk()) return NULL;
    GtkClipboard *cb = gtk_clipboard_get(GDK_SELECTION_CLIPBOARD);
    gchar *s = cb ? gtk_clipboard_wait_for_text(cb) : NULL;
    if (!s) return NULL;
    char *out = strdup(s); g_free(s);
    return out;
}

char *tomoyo_cap_clip_get_uris(void) {
    if (!ensure_gtk()) return NULL;
    GtkClipboard *cb = gtk_clipboard_get(GDK_SELECTION_CLIPBOARD);
    if (!cb || !gtk_clipboard_wait_is_uris_available(cb)) return NULL;
    gchar **u = gtk_clipboard_wait_for_uris(cb);
    if (!u) return NULL;
    GString *gs = g_string_new("");
    for (int i = 0; u[i]; i++) { g_string_append(gs, u[i]); g_string_append_c(gs, '\n'); }
    g_strfreev(u);
    char *out = strdup(gs->str); g_string_free(gs, TRUE);
    return out;
}

uint8_t *tomoyo_cap_clip_get_image_bgra(uint32_t *ow, uint32_t *oh, size_t *olen) {
    if (!ensure_gtk()) return NULL;
    GtkClipboard *cb = gtk_clipboard_get(GDK_SELECTION_CLIPBOARD);
    if (!cb || !gtk_clipboard_wait_is_image_available(cb)) return NULL;
    GdkPixbuf *pb = gtk_clipboard_wait_for_image(cb);
    if (!pb) return NULL;
    int w = gdk_pixbuf_get_width(pb), h = gdk_pixbuf_get_height(pb);
    int nc = gdk_pixbuf_get_n_channels(pb), rs = gdk_pixbuf_get_rowstride(pb);
    if (w <= 0 || h <= 0 || w > 4096 || h > 4096) { g_object_unref(pb); return NULL; }
    size_t sz = (size_t)w * (size_t)h * 4;
    uint8_t *bgra = (uint8_t *)malloc(sz);
    if (!bgra) { g_object_unref(pb); return NULL; }
    const guchar *px = gdk_pixbuf_get_pixels(pb);
    for (int y = 0; y < h; y++) {
        for (int x = 0; x < w; x++) {
            const guchar *s = px + y * rs + x * nc;
            size_t i = ((size_t)y * w + x) * 4;
            bgra[i] = s[2]; bgra[i + 1] = s[1]; bgra[i + 2] = s[0]; bgra[i + 3] = nc >= 4 ? s[3] : 255;
        }
    }
    g_object_unref(pb);
    *ow = (uint32_t)w; *oh = (uint32_t)h; *olen = sz;
    return bgra;
}

uint8_t *tomoyo_cap_x11_grab(int *ow, int *oh, size_t *olen) {
    Display *dpy = XOpenDisplay(NULL);
    if (!dpy) return NULL;
    int scr = DefaultScreen(dpy);
    int w = DisplayWidth(dpy, scr), h = DisplayHeight(dpy, scr);
    XImage *img = XGetImage(dpy, RootWindow(dpy, scr), 0, 0, (unsigned)w, (unsigned)h, AllPlanes, ZPixmap);
    if (!img) { XCloseDisplay(dpy); return NULL; }
    size_t sz = (size_t)w * (size_t)h * 4;
    uint8_t *bgra = (uint8_t *)malloc(sz);
    if (bgra) {
        for (int y = 0; y < h; y++) {
            for (int x = 0; x < w; x++) {
                unsigned long px = XGetPixel(img, x, y);
                size_t i = ((size_t)y * w + x) * 4;
                bgra[i] = (uint8_t)(px & 0xff);
                bgra[i + 1] = (uint8_t)((px >> 8) & 0xff);
                bgra[i + 2] = (uint8_t)((px >> 16) & 0xff);
                bgra[i + 3] = 255;
            }
        }
        *ow = w; *oh = h; *olen = sz;
    }
    XDestroyImage(img);
    XCloseDisplay(dpy);
    return bgra;
}

static gboolean on_cap_draw(GtkWidget *w, cairo_t *cr, gpointer ud) {
    cap_win_t *c = (cap_win_t *)ud;
    if (c && c->on_draw) c->on_draw(c->ctx, cr, gtk_widget_get_allocated_width(w), gtk_widget_get_allocated_height(w));
    return FALSE;
}
static gboolean on_cap_key(GtkWidget *w, GdkEventKey *ev, gpointer ud) {
    cap_win_t *c = (cap_win_t *)ud;
    guint kv = ev->keyval;
    if (kv > 0x00FFu && (kv < 0xFF00u || kv > 0xFFFFu)) {
        GdkDisplay *disp = gtk_widget_get_display(w);
        GdkKeymap *km = disp ? gdk_keymap_get_for_display(disp) : NULL;
        guint base = 0;
        if (km && gdk_keymap_translate_keyboard_state(km, ev->hardware_keycode, (GdkModifierType)ev->state, 0, &base, NULL, NULL, NULL) && base != 0) {
            kv = base;
        }
    }
    if (c && c->on_key && c->on_key(c->ctx, (uint32_t)kv, (uint32_t)ev->state)) { gtk_main_quit(); return TRUE; }
    return FALSE;
}
static gboolean on_cap_key_rel(GtkWidget *w, GdkEventKey *ev, gpointer ud) {
    (void)w;
    cap_win_t *c = (cap_win_t *)ud;
    if (c && c->on_key && (ev->keyval == 0xFFE1u || ev->keyval == 0xFFE2u || ev->keyval == 0xFFE9u || ev->keyval == 0xFFEAu || ev->keyval == 0xFFE7u || ev->keyval == 0x0020u)) {
        c->on_key(c->ctx, (uint32_t)ev->keyval, (uint32_t)ev->state | (1u << 30));
    }
    return FALSE;
}
extern int tomoyo_cap_pin_custom_drag_enabled(void);
static cap_win_t *active_pin = NULL;

static gboolean on_cap_btn(GtkWidget *w, GdkEventButton *ev, gpointer ud) {
    (void)w; cap_win_t *c = (cap_win_t *)ud;
    if (!c) return FALSE;
    c->last_rx = ev->x_root;
    c->last_ry = ev->y_root;
    c->last_time = ev->time;
    if (!c->fullscreen && !tomoyo_cap_pin_custom_drag_enabled() && ev->type == GDK_BUTTON_PRESS && ev->button == 1) {
        gtk_window_begin_move_drag(GTK_WINDOW(c->win), (gint)ev->button, (gint)ev->x_root, (gint)ev->y_root, ev->time);
        return TRUE;
    }
    if (!c->on_mouse) return FALSE;
    int kind = (ev->type == GDK_3BUTTON_PRESS) ? 3 : (ev->type == GDK_2BUTTON_PRESS ? 2 : (ev->type == GDK_BUTTON_RELEASE ? 4 : 1));
    if (c->on_mouse(c->ctx, kind, (int)ev->x, (int)ev->y, (int)ev->state, (int)ev->button)) gtk_main_quit();
    return TRUE;
}
static gboolean on_cap_delete(GtkWidget *w, GdkEvent *ev, gpointer ud) {
    (void)ev; (void)ud; gtk_widget_hide(w); gtk_main_quit(); return TRUE;
}
static gboolean on_cap_mot(GtkWidget *w, GdkEventMotion *ev, gpointer ud) {
    (void)w; cap_win_t *c = (cap_win_t *)ud;
    if (c) {
        c->last_rx = ev->x_root;
        c->last_ry = ev->y_root;
        c->last_time = ev->time;
        if (c->on_mouse) c->on_mouse(c->ctx, 5, (int)ev->x, (int)ev->y, (int)ev->state, 0);
    }
    return FALSE;
}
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

static gboolean on_cap_scr(GtkWidget *w, GdkEventScroll *ev, gpointer ud) {
    (void)w; cap_win_t *c = (cap_win_t *)ud;
    if (ev->direction == GDK_SCROLL_SMOOTH && ev->delta_y == 0.0) return TRUE;
    int d = (ev->direction == GDK_SCROLL_UP || ev->delta_y < 0) ? 1 : -1;
    if (c && c->on_mouse) c->on_mouse(c->ctx, 6, (int)ev->x, (int)ev->y, d, (int)ev->state);
    return TRUE;
}
static void sync_wl_fullscreen_opaque_region(cap_win_t *c, int w_hint, int h_hint) {
    if (!c || !c->fullscreen || !c->win) return;
    GdkWindow *gdk_win = gtk_widget_get_window(c->win);
    if (!gdk_win || !GDK_IS_WAYLAND_WINDOW(gdk_win)) return;
    GdkDisplay *disp = gdk_window_get_display(gdk_win);
    if (!disp || !GDK_IS_WAYLAND_DISPLAY(disp)) return;
    struct wl_compositor *comp = gdk_wayland_display_get_wl_compositor(disp);
    struct wl_surface *wl_surf = gdk_wayland_window_get_wl_surface(gdk_win);
    if (!comp || !wl_surf) return;
    int width = w_hint > 0 ? w_hint : gtk_widget_get_allocated_width(c->win);
    int height = h_hint > 0 ? h_hint : gtk_widget_get_allocated_height(c->win);
    if (width <= 0) width = gdk_window_get_width(gdk_win);
    if (height <= 0) height = gdk_window_get_height(gdk_win);
    if (width <= 0 || height <= 0) return;
    struct wl_region *reg = wl_compositor_create_region(comp);
    if (!reg) return;
    wl_region_add(reg, 0, 0, width, height);
    wl_surface_set_opaque_region(wl_surf, reg);
    wl_region_destroy(reg);
}
static void on_cap_realize(GtkWidget *w, gpointer ud) {
    (void)w; sync_wl_fullscreen_opaque_region((cap_win_t *)ud, 0, 0);
}
static gboolean on_cap_configure(GtkWidget *w, GdkEventConfigure *ev, gpointer ud) {
    (void)w; sync_wl_fullscreen_opaque_region((cap_win_t *)ud, ev ? ev->width : 0, ev ? ev->height : 0);
    return FALSE;
}
static void on_cap_size_alloc(GtkWidget *w, GdkRectangle *alloc, gpointer ud) {
    (void)w; sync_wl_fullscreen_opaque_region((cap_win_t *)ud, alloc ? alloc->width : 0, alloc ? alloc->height : 0);
}
void *tomoyo_cap_win_run(
    int w, int h, int fullscreen, int x, int y, void *ctx,
    cap_draw_cb on_draw, cap_key_cb on_key, cap_mouse_cb on_mouse
) {
    if (!ensure_gtk()) return NULL;
    cap_win_t *c = (cap_win_t *)calloc(1, sizeof(cap_win_t));
    c->ctx = ctx; c->fullscreen = fullscreen; c->on_draw = on_draw; c->on_key = on_key; c->on_mouse = on_mouse;
    c->win = gtk_window_new(GTK_WINDOW_TOPLEVEL);
    if (fullscreen) {
        g_signal_connect_after(c->win, "realize", G_CALLBACK(on_cap_realize), c);
        g_signal_connect(c->win, "configure-event", G_CALLBACK(on_cap_configure), c);
        g_signal_connect_after(c->win, "size-allocate", G_CALLBACK(on_cap_size_alloc), c);
    }
    void *wl_ovl = fullscreen ? tomoyo_cap_attach_fullscreen_overlay(c->win) : NULL;
    if (!wl_ovl) {
        GtkWidget *zero_hb = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 0);
        gtk_widget_set_size_request(zero_hb, 0, 0);
        gtk_widget_set_no_show_all(zero_hb, TRUE);
        gtk_window_set_titlebar(GTK_WINDOW(c->win), zero_hb);
        gtk_window_set_decorated(GTK_WINDOW(c->win), FALSE);
        gtk_window_set_resizable(GTK_WINDOW(c->win), !fullscreen);
        gtk_window_set_keep_above(GTK_WINDOW(c->win), TRUE);
        gtk_window_set_skip_taskbar_hint(GTK_WINDOW(c->win), TRUE);
        gtk_window_set_default_size(GTK_WINDOW(c->win), w, h);
        if (fullscreen) gtk_window_fullscreen(GTK_WINDOW(c->win));
        else if (x > -30000 && y > -30000) gtk_window_move(GTK_WINDOW(c->win), x, y);
    }
    c->darea = gtk_drawing_area_new();
    gtk_widget_add_events(c->darea, GDK_BUTTON_PRESS_MASK | GDK_BUTTON_RELEASE_MASK | GDK_POINTER_MOTION_MASK | GDK_SCROLL_MASK | GDK_SMOOTH_SCROLL_MASK);
    gtk_container_add(GTK_CONTAINER(c->win), c->darea);
    g_signal_connect(c->darea, "draw", G_CALLBACK(on_cap_draw), c);
    g_signal_connect(c->darea, "button-press-event", G_CALLBACK(on_cap_btn), c);
    g_signal_connect(c->darea, "button-release-event", G_CALLBACK(on_cap_btn), c);
    g_signal_connect(c->darea, "motion-notify-event", G_CALLBACK(on_cap_mot), c);
    g_signal_connect(c->darea, "scroll-event", G_CALLBACK(on_cap_scr), c);
    g_signal_connect(c->win, "key-press-event", G_CALLBACK(on_cap_key), c);
    g_signal_connect(c->win, "key-release-event", G_CALLBACK(on_cap_key_rel), c);
    g_signal_connect(c->win, "delete-event", G_CALLBACK(on_cap_delete), NULL);
    gtk_widget_show_all(c->win);
    if (fullscreen) {
        sync_wl_fullscreen_opaque_region(c, 0, 0);
        GdkCursor *cur = gdk_cursor_new_for_display(gdk_display_get_default(), GDK_CROSSHAIR);
        if (cur) {
            if (gtk_widget_get_window(c->win)) gdk_window_set_cursor(gtk_widget_get_window(c->win), cur);
            if (gtk_widget_get_window(c->darea)) gdk_window_set_cursor(gtk_widget_get_window(c->darea), cur);
            g_object_unref(cur);
        }
    }
    cap_win_t *previous = overlay;
    cap_win_t *prev_pin = active_pin;
    if (fullscreen) overlay = c;
    else active_pin = c;
    gtk_main();
    overlay = previous;
    active_pin = prev_pin;
    if (c->snap_tick) gtk_widget_remove_tick_callback(c->darea, c->snap_tick);
    gtk_widget_hide(c->win);
    tomoyo_cap_detach_fullscreen_overlay(&wl_ovl);
    gtk_widget_destroy(c->win);
    for (int i = 0; i < 12 && gtk_events_pending(); i++) gtk_main_iteration_do(FALSE);
    GdkDisplay *gd = gdk_display_get_default();
    if (gd) gdk_display_sync(gd);
    free(c);
    return NULL;
}
void tomoyo_cap_damage(const GdkRectangle *rects, size_t count, int w, int h) {
    if (!overlay) return;
    GtkWidget *area = overlay->darea;
    // Convert snapshot pixels to logical widget coordinates. Round
    // outwards and keep the samples used by Cairo at fractional scales.
    double sx = (double)gtk_widget_get_allocated_width(area) / w;
    double sy = (double)gtk_widget_get_allocated_height(area) / h;
    for (size_t i = 0; i < count; i++) {
        const GdkRectangle *r = &rects[i];
        int x = (int)(r->x * sx), y = (int)(r->y * sy);
        gtk_widget_queue_draw_area(area, x-2, y-2, (int)(r->width * sx)+6, (int)(r->height * sy)+6);
    }
}
void tomoyo_cap_win_redraw(void) {
    GList *tops = gtk_window_list_toplevels();
    for (GList *l = tops; l; l = l->next) if (GTK_IS_WIDGET(l->data)) gtk_widget_queue_draw(GTK_WIDGET(l->data));
    g_list_free(tops);
}
static gboolean redraw_once_cb(gpointer ud) { (void)ud; tomoyo_cap_win_redraw(); return G_SOURCE_REMOVE; }
void tomoyo_cap_schedule_redraw(int ms) { g_timeout_add((guint)(ms > 0 ? ms : 50), redraw_once_cb, NULL); }
void tomoyo_cap_win_resize_top(int w, int h) {
    GtkWindow *win = first_toplevel_win();
    if (win) gtk_window_resize(win, w, h);
}
void tomoyo_cap_win_begin_drag(int btn, int rx, int ry) {
    if (active_pin && active_pin->win && active_pin->last_time != 0) {
        gtk_window_begin_move_drag(GTK_WINDOW(active_pin->win), btn, (gint)active_pin->last_rx, (gint)active_pin->last_ry, active_pin->last_time);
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
