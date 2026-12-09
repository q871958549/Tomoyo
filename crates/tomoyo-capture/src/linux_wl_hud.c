#define _GNU_SOURCE
#include "linux_wl_internal.h"
#include <gdk/gdkwayland.h>
#include <X11/Xlib.h>
#include <X11/extensions/shape.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

static const struct wl_interface zwlr_layer_surface_v1_iface;
static const struct wl_interface zwlr_layer_shell_v1_iface;
static const struct wl_interface *g_ls_types[] = { NULL, NULL, NULL, NULL, NULL, &zwlr_layer_surface_v1_iface, &wl_surface_interface, &wl_output_interface, NULL, NULL };
static const struct wl_message g_ls_shell_reqs[] = { { "get_layer_surface", "no?ous", g_ls_types + 5 }, { "destroy", "3", g_ls_types } };
static const struct wl_interface zwlr_layer_shell_v1_iface = { "zwlr_layer_shell_v1", 4, 2, g_ls_shell_reqs, 0, NULL };
static const struct wl_message g_ls_surf_reqs[] = {
    { "set_size", "uu", g_ls_types }, { "set_anchor", "u", g_ls_types }, { "set_exclusive_zone", "i", g_ls_types },
    { "set_margin", "iiii", g_ls_types }, { "set_keyboard_interactivity", "u", g_ls_types }, { "get_popup", "o", g_ls_types },
    { "ack_configure", "u", g_ls_types }, { "destroy", "", g_ls_types }, { "set_layer", "2u", g_ls_types }
};
static const struct wl_message g_ls_surf_evts[] = { { "configure", "uuu", g_ls_types }, { "closed", "", g_ls_types } };
static const struct wl_interface zwlr_layer_surface_v1_iface = { "zwlr_layer_surface_v1", 4, 9, g_ls_surf_reqs, 2, g_ls_surf_evts };

static struct wl_proxy *g_wl_shell = NULL;
static struct wl_compositor *g_wl_comp = NULL;
static int g_wl_probed = 0;

static void wl_reg_global(void *d, struct wl_registry *reg, uint32_t id, const char *iface, uint32_t ver) {
    (void)d;
    if (strcmp(iface, "zwlr_layer_shell_v1") == 0 && !g_wl_shell) {
        g_wl_shell = (struct wl_proxy *)wl_registry_bind(reg, id, &zwlr_layer_shell_v1_iface, ver < 4 ? ver : 4);
    } else if (strcmp(iface, "wl_compositor") == 0 && !g_wl_comp) {
        g_wl_comp = (struct wl_compositor *)wl_registry_bind(reg, id, &wl_compositor_interface, ver < 4 ? ver : 4);
    }
}
static void wl_reg_rem(void *d, struct wl_registry *r, uint32_t id) { (void)d; (void)r; (void)id; }
static const struct wl_registry_listener g_reg_ls = { wl_reg_global, wl_reg_rem };

int tomoyo_cap_wl_ensure_shell(void) {
    if (!gtk_init_check(NULL, NULL)) return 0;
    GdkDisplay *gd = gdk_display_get_default();
    if (!gd || !GDK_IS_WAYLAND_DISPLAY(gd)) return 0;
    if (!g_wl_probed) {
        g_wl_probed = 1;
        struct wl_display *wd = gdk_wayland_display_get_wl_display(gd);
        if (wd) {
            struct wl_registry *reg = wl_display_get_registry(wd);
            wl_registry_add_listener(reg, &g_reg_ls, NULL);
            wl_display_roundtrip(wd);
            wl_registry_destroy(reg);
        }
    }
    return g_wl_shell != NULL;
}

int tomoyo_cap_wl_shell_version(void) {
    return g_wl_shell ? (int)wl_proxy_get_version(g_wl_shell) : 0;
}

static void ls_on_conf(void *d, struct wl_proxy *ls, uint32_t serial, uint32_t w, uint32_t h) {
    wl_ls_t *s = (wl_ls_t *)d;
    wl_proxy_marshal_flags(ls, 6, NULL, wl_proxy_get_version(ls), 0, serial);
    if (s) {
        s->configured = 1;
        if (s->allow_resize && s->win && GTK_IS_WINDOW(s->win) && w > 0 && h > 0) {
            gtk_widget_set_size_request(s->win, (gint)w, (gint)h);
            gtk_window_resize(GTK_WINDOW(s->win), (gint)w, (gint)h);
        }
    }
}
static void ls_on_closed(void *d, struct wl_proxy *ls) { (void)d; (void)ls; }
static const void *g_ls_cbs[2] = { (void *)ls_on_conf, (void *)ls_on_closed };

struct wl_proxy *tomoyo_cap_wl_attach_layer_surface_on(
    GtkWidget *win, struct wl_output *out, int layer, int w, int h, int x, int y, int kb, const char *ns, wl_ls_t *state
) {
    GdkScreen *scr = gdk_screen_get_default();
    GdkVisual *vis = scr ? gdk_screen_get_rgba_visual(scr) : NULL;
    if (vis) gtk_widget_set_visual(win, vis);
    gtk_widget_set_app_paintable(win, TRUE);
    gtk_window_set_decorated(GTK_WINDOW(win), FALSE);
    gtk_window_set_resizable(GTK_WINDOW(win), FALSE);
    gtk_widget_set_size_request(win, w, h);
    gtk_widget_realize(win);
    GdkWindow *gw = gtk_widget_get_window(win);
    if (!gw || !g_wl_shell) return NULL;
    gdk_wayland_window_set_use_custom_surface(gw);
    struct wl_surface *ws = gdk_wayland_window_get_wl_surface(gw);
    if (!ws) return NULL;
    struct wl_proxy *ls = wl_proxy_marshal_flags(
        g_wl_shell, 0, &zwlr_layer_surface_v1_iface, wl_proxy_get_version(g_wl_shell),
        0, NULL, ws, out, (uint32_t)layer, ns);
    if (!ls) return NULL;
    state->ls = ls;
    state->configured = 0;
    wl_proxy_add_listener(ls, (void (**)(void))g_ls_cbs, state);
    wl_proxy_marshal_flags(ls, 0, NULL, wl_proxy_get_version(ls), 0, (uint32_t)w, (uint32_t)h);
    wl_proxy_marshal_flags(ls, 1, NULL, wl_proxy_get_version(ls), 0, 1u | 4u); /* TOP | LEFT */
    wl_proxy_marshal_flags(ls, 2, NULL, wl_proxy_get_version(ls), 0, -1);
    wl_proxy_marshal_flags(ls, 3, NULL, wl_proxy_get_version(ls), 0, y, 0, 0, x);
    wl_proxy_marshal_flags(ls, 4, NULL, wl_proxy_get_version(ls), 0, (uint32_t)kb);
    wl_surface_commit(ws);
    struct wl_display *wd = gdk_wayland_display_get_wl_display(gdk_display_get_default());
    if (wd) wl_display_roundtrip(wd);
    return ls;
}

struct wl_proxy *tomoyo_cap_wl_attach_layer_surface(GtkWidget *win, int layer, int w, int h, int x, int y, int kb, const char *ns, wl_ls_t *state) {
    return tomoyo_cap_wl_attach_layer_surface_on(win, NULL, layer, w, h, x, y, kb, ns, state);
}

GdkMonitor *tomoyo_cap_find_monitor_for_rect(
    int x, int y, int w, int h, int snap_w, int snap_h, GdkRectangle *out_geom, double *out_sx, double *out_sy
) {
    GdkRectangle fallback = {0, 0, snap_w > 0 ? snap_w : 1920, snap_h > 0 ? snap_h : 1080};
    GdkDisplay *gd = gdk_display_get_default();
    int n = gd ? gdk_display_get_n_monitors(gd) : 0;
    if (n <= 0) {
        if (out_geom) *out_geom = fallback;
        if (out_sx) *out_sx = 1.0;
        if (out_sy) *out_sy = 1.0;
        return NULL;
    }
    int ux0 = 1 << 28, uy0 = 1 << 28, ux1 = -(1 << 28), uy1 = -(1 << 28);
    for (int i = 0; i < n; i++) {
        GdkRectangle g; gdk_monitor_get_geometry(gdk_display_get_monitor(gd, i), &g);
        ux0 = g.x < ux0 ? g.x : ux0;
        uy0 = g.y < uy0 ? g.y : uy0;
        ux1 = (g.x + g.width > ux1) ? (g.x + g.width) : ux1;
        uy1 = (g.y + g.height > uy1) ? (g.y + g.height) : uy1;
    }
    int uw = (ux1 > ux0) ? (ux1 - ux0) : fallback.width;
    int uh = (uy1 > uy0) ? (uy1 - uy0) : fallback.height;
    double sx = (snap_w > 0) ? (double)uw / (double)snap_w : 1.0;
    double sy = (snap_h > 0) ? (double)uh / (double)snap_h : 1.0;
    double cx = ux0 + (x + w * 0.5) * sx;
    double cy = uy0 + (y + h * 0.5) * sy;
    GdkMonitor *best = gdk_display_get_primary_monitor(gd);
    if (!best) best = gdk_display_get_monitor(gd, 0);
    for (int i = 0; i < n; i++) {
        GdkMonitor *m = gdk_display_get_monitor(gd, i);
        GdkRectangle g;
        gdk_monitor_get_geometry(m, &g);
        if (cx >= g.x && cx < g.x + g.width && cy >= g.y && cy < g.y + g.height) { best = m; break; }
    }
    if (out_geom && best) gdk_monitor_get_geometry(best, out_geom);
    if (out_sx) *out_sx = sx;
    if (out_sy) *out_sy = sy;
    return best;
}

static void make_click_through(GtkWidget *win) {
    GdkWindow *gw = gtk_widget_get_window(win);
    if (!gw) return;
    cairo_region_t *empty = cairo_region_create();
    gdk_window_input_shape_combine_region(gw, empty, 0, 0);
    cairo_region_destroy(empty);
    if (GDK_IS_WAYLAND_DISPLAY(gdk_display_get_default()) && g_wl_comp) {
        struct wl_surface *ws = gdk_wayland_window_get_wl_surface(gw);
        if (ws) {
            struct wl_region *reg = wl_compositor_create_region(g_wl_comp);
            wl_surface_set_input_region(ws, reg);
            wl_region_destroy(reg);
            wl_surface_commit(ws);
        }
    }
}

void tomoyo_cap_wl_update_layer_geom(GtkWidget *win, struct wl_proxy *ls, int w, int h, int x, int y) {
    if (!ls) return;
    wl_proxy_marshal_flags(ls, 0, NULL, wl_proxy_get_version(ls), 0, (uint32_t)w, (uint32_t)h);
    wl_proxy_marshal_flags(ls, 3, NULL, wl_proxy_get_version(ls), 0, y, 0, 0, x);
    GdkWindow *gw = gtk_widget_get_window(win);
    struct wl_surface *ws = gw ? gdk_wayland_window_get_wl_surface(gw) : NULL;
    if (ws) wl_surface_commit(ws);
    GdkDisplay *gd = gdk_display_get_default();
    if (gd) gdk_display_flush(gd);
}

void tomoyo_cap_wl_destroy_layer_surface(struct wl_proxy **ls) {
    if (ls && *ls) {
        wl_proxy_marshal_flags(*ls, 7, NULL, wl_proxy_get_version(*ls), WL_MARSHAL_FLAG_DESTROY);
        *ls = NULL;
    }
}

void *tomoyo_cap_attach_fullscreen_overlay(GtkWidget *win) {
    if (!tomoyo_cap_wl_ensure_shell()) return NULL;
    GdkDisplay *gd = gdk_display_get_default();
    if (!gd || gdk_display_get_n_monitors(gd) != 1) return NULL;
    GdkMonitor *mon = gdk_display_get_primary_monitor(gd);
    if (!mon) mon = gdk_display_get_monitor(gd, 0);
    GdkRectangle mg = {0, 0, 0, 0};
    if (mon) gdk_monitor_get_geometry(mon, &mg);
    gtk_window_set_decorated(GTK_WINDOW(win), FALSE);
    gtk_window_set_resizable(GTK_WINDOW(win), FALSE);
    if (mg.width > 0 && mg.height > 0) {
        gtk_window_set_default_size(GTK_WINDOW(win), mg.width, mg.height);
        gtk_widget_set_size_request(win, mg.width, mg.height);
        gtk_window_resize(GTK_WINDOW(win), mg.width, mg.height);
    }
    gtk_widget_realize(win);
    GdkWindow *gw = gtk_widget_get_window(win);
    struct wl_surface *ws = gw ? gdk_wayland_window_get_wl_surface(gw) : NULL;
    if (!gw || !ws) return NULL;
    gdk_wayland_window_set_use_custom_surface(gw);
    wl_ls_t *st = (wl_ls_t *)calloc(1, sizeof(wl_ls_t));
    if (!st) return NULL;
    st->win = win;
    st->allow_resize = 1;
    struct wl_proxy *ls = wl_proxy_marshal_flags(
        g_wl_shell, 0, &zwlr_layer_surface_v1_iface, wl_proxy_get_version(g_wl_shell),
        0, NULL, ws, NULL, 3u, "tomoyo-overlay");
    if (!ls) { free(st); return NULL; }
    st->ls = ls;
    wl_proxy_add_listener(ls, (void (**)(void))g_ls_cbs, st);
    wl_proxy_marshal_flags(ls, 0, NULL, wl_proxy_get_version(ls), 0, 0u, 0u);
    wl_proxy_marshal_flags(ls, 1, NULL, wl_proxy_get_version(ls), 0, 15u);
    wl_proxy_marshal_flags(ls, 2, NULL, wl_proxy_get_version(ls), 0, -1);
    wl_proxy_marshal_flags(ls, 4, NULL, wl_proxy_get_version(ls), 0, 1u);
    wl_surface_commit(ws);
    struct wl_display *wd = gdk_wayland_display_get_wl_display(gd);
    if (wd) wl_display_roundtrip(wd);
    return st;
}

void tomoyo_cap_detach_fullscreen_overlay(void **p) {
    if (!p || !*p) return;
    wl_ls_t *st = (wl_ls_t *)*p;
    st->win = NULL;
    st->allow_resize = 0;
    tomoyo_cap_wl_destroy_layer_surface(&st->ls);
    free(st);
    *p = NULL;
}

/* --- Recording & Scroll Borders (Wayland Layer-Shell TOP or X11 fallback) --- */
static GtkWidget *g_wl_borders[4] = {0};
static wl_ls_t g_wl_border_ls[4];
static int g_border_tones[4] = {0}; /* 0=rec red, 1=scroll blue, 2=scroll accent, 3=scroll alert */
static Display *g_x_dpy = NULL;
static Window g_x_strips[4] = {0};

static gboolean draw_border_strip(GtkWidget *w, cairo_t *cr, gpointer ud) {
    (void)w;
    int idx = (int)(intptr_t)ud;
    int tone = (idx >= 0 && idx < 4) ? g_border_tones[idx] : 0;
    cairo_set_operator(cr, CAIRO_OPERATOR_SOURCE);
    if (tone == 1) cairo_set_source_rgba(cr, 0.231, 0.510, 0.965, 0.96);
    else if (tone == 2) cairo_set_source_rgba(cr, 0.376, 0.647, 0.980, 0.98);
    else if (tone == 3) cairo_set_source_rgba(cr, 0.961, 0.620, 0.043, 0.98);
    else cairo_set_source_rgba(cr, 0.937, 0.267, 0.267, 0.96);
    cairo_paint(cr);
    return TRUE;
}

void tomoyo_cap_rec_borders_hide(void) {
    for (int i = 0; i < 4; i++) {
        tomoyo_cap_wl_destroy_layer_surface(&g_wl_border_ls[i].ls);
        if (g_wl_borders[i]) { gtk_widget_destroy(g_wl_borders[i]); g_wl_borders[i] = NULL; }
    }
    if (g_x_dpy) {
        for (int i = 0; i < 4; i++) if (g_x_strips[i]) { XDestroyWindow(g_x_dpy, g_x_strips[i]); g_x_strips[i] = 0; }
        XFlush(g_x_dpy);
        XCloseDisplay(g_x_dpy);
        g_x_dpy = NULL;
    }
    if (gtk_init_check(NULL, NULL)) {
        GdkDisplay *gd = gdk_display_get_default();
        if (gd) gdk_display_flush(gd);
    }
}

static unsigned long border_x_pixel(int tone) {
    return (tone == 1) ? 0xFF3B82F6UL : (tone == 2) ? 0xFF60A5FAUL : (tone == 3) ? 0xFFF59E0BUL : 0xFFEF4444UL;
}

void tomoyo_cap_scroll_borders_set_tone(int horiz, int alert) {
    int accent_idx = horiz ? 3 : 1;
    for (int i = 0; i < 4; i++) {
        g_border_tones[i] = alert ? 3 : (i == accent_idx ? 2 : 1);
        if (g_wl_borders[i]) gtk_widget_queue_draw(g_wl_borders[i]);
        if (g_x_dpy && g_x_strips[i]) {
            XSetWindowBackground(g_x_dpy, g_x_strips[i], border_x_pixel(g_border_tones[i]));
            XClearWindow(g_x_dpy, g_x_strips[i]);
        }
    }
    if (g_x_dpy) XFlush(g_x_dpy);
}

static void show_edge_borders(int x, int y, int w, int h, int snap_w, int snap_h, int is_scroll, int horiz, int alert) {
    tomoyo_cap_rec_borders_hide();
    if (w < 8 || h < 8) return;
    int accent_idx = horiz ? 3 : 1;
    for (int i = 0; i < 4; i++) {
        g_border_tones[i] = !is_scroll ? 0 : (alert ? 3 : (i == accent_idx ? 2 : 1));
    }
    if (tomoyo_cap_wl_ensure_shell()) {
        GdkRectangle mg = {0, 0, snap_w > 0 ? snap_w : 1920, snap_h > 0 ? snap_h : 1080};
        double sx = 1.0, sy = 1.0;
        GdkMonitor *mon = tomoyo_cap_find_monitor_for_rect(x, y, w, h, snap_w, snap_h, &mg, &sx, &sy);
        struct wl_output *wlo = mon ? gdk_wayland_monitor_get_wl_output(mon) : NULL;
        int lx = (int)(x * sx + 0.5) - mg.x, ly = (int)(y * sy + 0.5) - mg.y;
        int lw = (int)(w * sx + 0.5), lh = (int)(h * sy + 0.5);
        int mw = mg.width > 0 ? mg.width : 1920, mh = mg.height > 0 ? mg.height : 1080;
        int b = 2, g = 2;
        int tb[4] = { b, (is_scroll && !horiz) ? 3 : b, b, (is_scroll && horiz) ? 3 : b };
        int cands[4][4] = {
            { lx - g - b, ly - g - tb[0], lw + (g + b) * 2, tb[0] }, /* Top */
            { lx - g - b, ly + lh + g, lw + (g + b) * 2, tb[1] },    /* Bottom */
            { lx - g - tb[2], ly, tb[2], lh },                        /* Left */
            { lx + lw + g, ly, tb[3], lh }                            /* Right */
        };
        for (int i = 0; i < 4; i++) {
            int rx = cands[i][0], ry = cands[i][1], rw = cands[i][2], rh = cands[i][3];
            /* Edge-safe clipping along axis, and hide completely if flush with monitor edge so zero pixels enter capture. */
            if (i < 2) {
                if (rx < 0) { rw += rx; rx = 0; }
                if (rx + rw > mw) rw = mw - rx;
                if (ry < 0 || ry + rh > mh || rw < 8) continue;
            } else {
                if (ry < 0) { rh += ry; ry = 0; }
                if (ry + rh > mh) rh = mh - ry;
                if (rx < 0 || rx + rw > mw || rh < 8) continue;
            }
            g_wl_borders[i] = gtk_window_new(GTK_WINDOW_TOPLEVEL);
            g_signal_connect(g_wl_borders[i], "draw", G_CALLBACK(draw_border_strip), (gpointer)(intptr_t)i);
            tomoyo_cap_wl_attach_layer_surface_on(g_wl_borders[i], wlo, 2, rw, rh, rx, ry, 0, "tomoyo-border", &g_wl_border_ls[i]);
            gtk_widget_show_all(g_wl_borders[i]);
            make_click_through(g_wl_borders[i]);
        }
        return;
    }
    g_x_dpy = XOpenDisplay(NULL);
    if (!g_x_dpy) return;
    Window root = DefaultRootWindow(g_x_dpy);
    int b = 2, tb[4] = { b, (is_scroll && !horiz) ? 3 : b, b, (is_scroll && horiz) ? 3 : b };
    int sw = snap_w > 0 ? snap_w : w + x + 8, sh = snap_h > 0 ? snap_h : h + y + 8;
    int rects[4][4] = {
        { x - b, y - tb[0], w + b * 2, tb[0] }, { x - b, y + h, w + b * 2, tb[1] },
        { x - tb[2], y, tb[2], h }, { x + w, y, tb[3], h }
    };
    XSetWindowAttributes attr; memset(&attr, 0, sizeof(attr));
    attr.override_redirect = True;
    for (int i = 0; i < 4; i++) {
        int rx = rects[i][0], ry = rects[i][1], rw = rects[i][2], rh = rects[i][3];
        if (rx < 0 || ry < 0 || rx + rw > sw || ry + rh > sh || rw < 2 || rh < 2) continue;
        attr.background_pixel = border_x_pixel(g_border_tones[i]);
        Window win = XCreateWindow(g_x_dpy, root, rx, ry, (unsigned)rw, (unsigned)rh,
                                   0, CopyFromParent, InputOutput, CopyFromParent, CWOverrideRedirect | CWBackPixel, &attr);
        XShapeCombineRectangles(g_x_dpy, win, ShapeInput, 0, 0, NULL, 0, ShapeSet, Unsorted);
        XMapRaised(g_x_dpy, win);
        g_x_strips[i] = win;
    }
    XFlush(g_x_dpy);
}

void tomoyo_cap_rec_borders_show(int x, int y, int w, int h, int snap_w, int snap_h) {
    show_edge_borders(x, y, w, h, snap_w, snap_h, 0, 0, 0);
}

void tomoyo_cap_scroll_borders_show(int x, int y, int w, int h, int snap_w, int snap_h, int horiz, int alert) {
    show_edge_borders(x, y, w, h, snap_w, snap_h, 1, horiz, alert);
}
