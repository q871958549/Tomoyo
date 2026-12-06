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

static const struct wl_interface *g_ls_types[] = {
    NULL, NULL, NULL, NULL, NULL,
    &zwlr_layer_surface_v1_iface, &wl_surface_interface, &wl_output_interface, NULL, NULL
};
static const struct wl_message g_ls_shell_reqs[] = {
    { "get_layer_surface", "no?ous", g_ls_types + 5 },
    { "destroy", "3", g_ls_types }
};
static const struct wl_interface zwlr_layer_shell_v1_iface = {
    "zwlr_layer_shell_v1", 4, 2, g_ls_shell_reqs, 0, NULL
};
static const struct wl_message g_ls_surf_reqs[] = {
    { "set_size", "uu", g_ls_types },
    { "set_anchor", "u", g_ls_types },
    { "set_exclusive_zone", "i", g_ls_types },
    { "set_margin", "iiii", g_ls_types },
    { "set_keyboard_interactivity", "u", g_ls_types },
    { "get_popup", "o", g_ls_types },
    { "ack_configure", "u", g_ls_types },
    { "destroy", "", g_ls_types },
    { "set_layer", "2u", g_ls_types }
};
static const struct wl_message g_ls_surf_evts[] = {
    { "configure", "uuu", g_ls_types },
    { "closed", "", g_ls_types }
};
static const struct wl_interface zwlr_layer_surface_v1_iface = {
    "zwlr_layer_surface_v1", 4, 9, g_ls_surf_reqs, 2, g_ls_surf_evts
};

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

struct wl_proxy *tomoyo_cap_wl_attach_layer_surface(GtkWidget *win, int layer, int w, int h, int x, int y, int kb, const char *ns, wl_ls_t *state) {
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
        0, NULL, ws, NULL, (uint32_t)layer, ns);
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

/* --- Recording Borders (Wayland Layer-Shell TOP or X11 fallback) --- */
static GtkWidget *g_wl_borders[4] = {0};
static wl_ls_t g_wl_border_ls[4];
static Display *g_x_dpy = NULL;
static Window g_x_strips[4] = {0};

static gboolean draw_border_strip(GtkWidget *w, cairo_t *cr, gpointer ud) {
    (void)w; (void)ud;
    cairo_set_operator(cr, CAIRO_OPERATOR_SOURCE);
    cairo_set_source_rgba(cr, 0.937, 0.267, 0.267, 0.96);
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
        for (int i = 0; i < 12 && gtk_events_pending(); i++) gtk_main_iteration_do(FALSE);
        GdkDisplay *gd = gdk_display_get_default();
        if (gd) gdk_display_flush(gd);
    }
}

void tomoyo_cap_rec_borders_show(int x, int y, int w, int h, int snap_w, int snap_h) {
    tomoyo_cap_rec_borders_hide();
    if (w < 8 || h < 8) return;
    int sw = snap_w > 0 ? snap_w : w;
    int sh = snap_h > 0 ? snap_h : h;
    if (tomoyo_cap_wl_ensure_shell()) {
        GdkDisplay *gd = gdk_display_get_default();
        GdkRectangle mg = {0, 0, sw, sh};
        if (gd && gdk_display_get_n_monitors(gd) > 0) gdk_monitor_get_geometry(gdk_display_get_primary_monitor(gd) ? gdk_display_get_primary_monitor(gd) : gdk_display_get_monitor(gd, 0), &mg);
        double sx = mg.width > 0 ? (double)mg.width / (double)sw : 1.0;
        double sy = mg.height > 0 ? (double)mg.height / (double)sh : 1.0;
        int lx = (int)(x * sx + 0.5), ly = (int)(y * sy + 0.5), lw = (int)(w * sx + 0.5), lh = (int)(h * sy + 0.5);
        int mw = mg.width > 0 ? mg.width : sw, mh = mg.height > 0 ? mg.height : sh;
        int b = 2, g = 2;
        int rx0 = lx - g - b; if (rx0 < 0) rx0 = 0;
        int ry0 = ly - g - b; if (ry0 < 0) ry0 = 0;
        int rx1 = lx + lw + g; if (rx1 > mw - b) rx1 = mw - b;
        int ry1 = ly + lh + g; if (ry1 > mh - b) ry1 = mh - b;
        int bw = (rx1 + b - rx0); if (bw < 8) bw = 8;
        int bh = (ry1 + b - ry0); if (bh < 8) bh = 8;
        int rects[4][4] = {
            { rx0, ry0, bw, b },
            { rx0, ry1, bw, b },
            { rx0, ry0 + b, b, bh - b * 2 > 2 ? bh - b * 2 : 2 },
            { rx1, ry0 + b, b, bh - b * 2 > 2 ? bh - b * 2 : 2 }
        };
        for (int i = 0; i < 4; i++) {
            g_wl_borders[i] = gtk_window_new(GTK_WINDOW_TOPLEVEL);
            g_signal_connect(g_wl_borders[i], "draw", G_CALLBACK(draw_border_strip), NULL);
            tomoyo_cap_wl_attach_layer_surface(g_wl_borders[i], 2, rects[i][2], rects[i][3], rects[i][0], rects[i][1], 0, "tomoyo-border", &g_wl_border_ls[i]);
            gtk_widget_show_all(g_wl_borders[i]);
            make_click_through(g_wl_borders[i]);
        }
        return;
    }
    g_x_dpy = XOpenDisplay(NULL);
    if (!g_x_dpy) return;
    Window root = DefaultRootWindow(g_x_dpy);
    int b = 2, rects[4][4] = { { x - b, y - b, w + b * 2, b }, { x - b, y + h, w + b * 2, b }, { x - b, y, b, h }, { x + w, y, b, h } };
    XSetWindowAttributes attr; memset(&attr, 0, sizeof(attr));
    attr.override_redirect = True; attr.background_pixel = 0xFFEF4444UL;
    for (int i = 0; i < 4; i++) {
        Window win = XCreateWindow(g_x_dpy, root, rects[i][0], rects[i][1], (unsigned)rects[i][2], (unsigned)rects[i][3],
                                   0, CopyFromParent, InputOutput, CopyFromParent, CWOverrideRedirect | CWBackPixel, &attr);
        XShapeCombineRectangles(g_x_dpy, win, ShapeInput, 0, 0, NULL, 0, ShapeSet, Unsorted);
        XMapRaised(g_x_dpy, win);
        g_x_strips[i] = win;
    }
    XFlush(g_x_dpy);
}
