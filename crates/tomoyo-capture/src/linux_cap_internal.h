#ifndef TOMOYO_LINUX_CAP_INTERNAL_H
#define TOMOYO_LINUX_CAP_INTERNAL_H

#include <gtk/gtk.h>
#include <stdint.h>

typedef void (*cap_draw_cb)(void *ctx, void *cr, int w, int h);
typedef int (*cap_key_cb)(void *ctx, uint32_t keyval, uint32_t state);
typedef int (*cap_mouse_cb)(void *ctx, int kind, int x, int y, int delta, int btn);
typedef void (*cap_cmd_cb)(void *ctx, uint32_t cmd);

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

extern cap_win_t *g_tomoyo_cap_overlay;
extern cap_win_t *g_tomoyo_cap_active_pin;

int tomoyo_cap_ensure_gtk(void);
void *tomoyo_cap_attach_fullscreen_overlay(GtkWidget *win);
void tomoyo_cap_detach_fullscreen_overlay(void **p);

#endif
