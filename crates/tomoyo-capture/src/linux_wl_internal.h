#ifndef TOMOYO_LINUX_WL_INTERNAL_H
#define TOMOYO_LINUX_WL_INTERNAL_H

#include <gtk/gtk.h>
#include <wayland-client.h>

typedef void (*hud_draw_cb)(void *ctx, void *cr, int w, int h);
typedef int (*hud_mouse_cb)(void *ctx, int kind, int x, int y, int btn);
typedef int (*hud_tick_cb)(void *ctx);

typedef struct {
    struct wl_proxy *ls;
    GtkWidget *win;
    int configured;
    int allow_resize;
} wl_ls_t;

int tomoyo_cap_wl_ensure_shell(void);
int tomoyo_cap_wl_shell_version(void);
struct wl_proxy *tomoyo_cap_wl_attach_layer_surface(
    GtkWidget *win, int layer, int w, int h, int x, int y, int kb, const char *ns, wl_ls_t *state);
struct wl_proxy *tomoyo_cap_wl_attach_layer_surface_on(
    GtkWidget *win, struct wl_output *out, int layer, int w, int h, int x, int y, int kb, const char *ns, wl_ls_t *state);
GdkMonitor *tomoyo_cap_find_monitor_for_rect(
    int x, int y, int w, int h, int snap_w, int snap_h, GdkRectangle *out_geom, double *out_sx, double *out_sy);
void tomoyo_cap_wl_update_layer_geom(GtkWidget *win, struct wl_proxy *ls, int w, int h, int x, int y);
void tomoyo_cap_wl_destroy_layer_surface(struct wl_proxy **ls);
void tomoyo_cap_rec_borders_hide(void);
void tomoyo_cap_scroll_borders_set_tone(int horiz, int alert);

#endif
