#include "linux_wl_internal.h"
#include <gdk/gdkwayland.h>
#include <signal.h>
#include <string.h>

static volatile sig_atomic_t g_sig_act = 0;
static void on_sig(int s) { g_sig_act = (s == SIGUSR1) ? 1 : 2; }
int tomoyo_cap_signal_action(void) { int v = (int)g_sig_act; g_sig_act = 0; return v; }
void tomoyo_cap_install_rec_signals(void) {
    struct sigaction sa; memset(&sa, 0, sizeof(sa)); sa.sa_handler = on_sig; sigemptyset(&sa.sa_mask);
    sigaction(SIGUSR1, &sa, NULL); sigaction(SIGTERM, &sa, NULL); sigaction(SIGINT, &sa, NULL);
}
int tomoyo_cap_pid_alive(int pid) { return pid > 1 && kill((pid_t)pid, 0) == 0; }
void tomoyo_cap_send_usr1(int pid) { if (pid > 1) kill((pid_t)pid, SIGUSR1); }

typedef struct {
    GtkWidget *win, *da;
    void *ctx;
    hud_draw_cb on_draw;
    hud_mouse_cb on_mouse;
    hud_tick_cb on_tick;
    wl_ls_t wl;
    int is_wl, lx, ly, lw, lh, max_w, max_h;
    int dragging;
    double drag_sx, drag_sy;
    guint tid;
} hud_win_t;

static hud_win_t *g_hud = NULL;

static gboolean hud_draw(GtkWidget *w, cairo_t *cr, gpointer ud) {
    hud_win_t *hw = (hud_win_t *)ud;
    cairo_save(cr); cairo_set_operator(cr, CAIRO_OPERATOR_CLEAR); cairo_paint(cr); cairo_restore(cr);
    if (hw && hw->on_draw) hw->on_draw(hw->ctx, cr, gtk_widget_get_allocated_width(w), gtk_widget_get_allocated_height(w));
    return TRUE;
}
static gboolean hud_btn(GtkWidget *w, GdkEventButton *ev, gpointer ud) {
    (void)w; hud_win_t *hw = (hud_win_t *)ud;
    if (!hw || !hw->on_mouse) return FALSE;
    int k = (ev->type == GDK_BUTTON_RELEASE) ? 4 : 1;
    if (k == 4) hw->dragging = 0;
    int rc = hw->on_mouse(hw->ctx, k, (int)ev->x, (int)ev->y, (int)ev->button);
    if (rc == 2 && k == 1 && ev->button == 1) {
        if (hw->is_wl && hw->wl.ls) { hw->dragging = 1; hw->drag_sx = ev->x; hw->drag_sy = ev->y; }
        else gtk_window_begin_move_drag(GTK_WINDOW(hw->win), 1, (gint)ev->x_root, (gint)ev->y_root, ev->time);
    } else if (rc == 1) gtk_main_quit();
    else if (k == 1 && hw->da) gtk_widget_queue_draw(hw->da);
    return TRUE;
}
static gboolean hud_mot(GtkWidget *w, GdkEventMotion *ev, gpointer ud) {
    (void)w; hud_win_t *hw = (hud_win_t *)ud;
    if (!hw) return FALSE;
    if (hw->dragging && hw->is_wl && hw->wl.ls) {
        int nx = hw->lx + (int)(ev->x - hw->drag_sx), ny = hw->ly + (int)(ev->y - hw->drag_sy);
        if (hw->max_w > hw->lw + 8) { if (nx < 4) nx = 4; else if (nx > hw->max_w - hw->lw - 4) nx = hw->max_w - hw->lw - 4; }
        if (hw->max_h > hw->lh + 8) { if (ny < 4) ny = 4; else if (ny > hw->max_h - hw->lh - 4) ny = hw->max_h - hw->lh - 4; }
        if (nx != hw->lx || ny != hw->ly) {
            hw->lx = nx; hw->ly = ny;
            tomoyo_cap_wl_update_layer_geom(hw->win, hw->wl.ls, hw->lw, hw->lh, nx, ny);
        }
        return TRUE;
    }
    if (hw->on_mouse) hw->on_mouse(hw->ctx, 5, (int)ev->x, (int)ev->y, 0);
    return FALSE;
}
static gboolean hud_tick(gpointer ud) {
    hud_win_t *hw = (hud_win_t *)ud;
    if (hw && hw->on_tick && hw->on_tick(hw->ctx)) { if (hw->da) gtk_widget_queue_draw(hw->da); return G_SOURCE_CONTINUE; }
    if (hw) hw->tid = 0;
    return G_SOURCE_REMOVE;
}
static gboolean hud_del(GtkWidget *w, GdkEvent *e, gpointer ud) { (void)w; (void)e; (void)ud; gtk_main_quit(); return TRUE; }
static gboolean hud_key(GtkWidget *w, GdkEventKey *ev, gpointer ud) {
    (void)w; hud_win_t *hw = (hud_win_t *)ud;
    if (ev->keyval == 0xFF1B) { gtk_main_quit(); return TRUE; }
    if (hw && hw->on_mouse) {
        int rc = hw->on_mouse(hw->ctx, 9, (int)ev->keyval, (int)ev->state, 0);
        if (rc == 1) gtk_main_quit();
        else if (rc == 3 && hw->da) gtk_widget_queue_draw(hw->da);
        if (rc) return TRUE;
    }
    return FALSE;
}

void tomoyo_cap_rec_hud_redraw(void) { if (g_hud && g_hud->da) gtk_widget_queue_draw(g_hud->da); }
void tomoyo_cap_rec_hud_resize(int w, int h) {
    if (!g_hud || !g_hud->win) return;
    g_hud->lw = w; g_hud->lh = h;
    if (g_hud->max_w > w + 8 && g_hud->lx > g_hud->max_w - w - 6) g_hud->lx = g_hud->max_w - w - 6;
    if (g_hud->max_h > h + 8 && g_hud->ly > g_hud->max_h - h - 6) g_hud->ly = g_hud->max_h - h - 6;
    gtk_widget_set_size_request(g_hud->win, w, h); gtk_window_resize(GTK_WINDOW(g_hud->win), w, h);
    if (g_hud->is_wl && g_hud->wl.ls) tomoyo_cap_wl_update_layer_geom(g_hud->win, g_hud->wl.ls, w, h, g_hud->lx, g_hud->ly);
}
void tomoyo_cap_rec_hud_quit(void) { gtk_main_quit(); }

void tomoyo_cap_rec_hud_run(
    const char *title, int w, int h, int x, int y, int snap_w, int snap_h,
    void *ctx, hud_draw_cb on_draw, hud_mouse_cb on_mouse, hud_tick_cb on_tick
) {
    if (!gtk_init_check(NULL, NULL)) return;
    int is_wl = tomoyo_cap_wl_ensure_shell();
    GdkRectangle mg = {0, 0, snap_w > 0 ? snap_w : 1920, snap_h > 0 ? snap_h : 1080};
    GdkDisplay *gd = gdk_display_get_default();
    if (gd && gdk_display_get_n_monitors(gd) > 0) {
        GdkMonitor *mon = gdk_display_get_primary_monitor(gd) ? gdk_display_get_primary_monitor(gd) : gdk_display_get_monitor(gd, 0);
        gdk_monitor_get_geometry(mon, &mg);
    }
    double sx = (is_wl && snap_w > 0 && mg.width > 0) ? (double)mg.width / (double)snap_w : 1.0;
    double sy = (is_wl && snap_h > 0 && mg.height > 0) ? (double)mg.height / (double)snap_h : 1.0;
    hud_win_t hw; memset(&hw, 0, sizeof(hw));
    hw.ctx = ctx; hw.on_draw = on_draw; hw.on_mouse = on_mouse; hw.on_tick = on_tick; hw.is_wl = is_wl; hw.lw = w; hw.lh = h;
    hw.max_w = mg.width > 0 ? mg.width : 1920; hw.max_h = mg.height > 0 ? mg.height : 1080;
    hw.lx = (int)(x * sx + 0.5); hw.ly = (int)(y * sy + 0.5);
    if (hw.lx < 4) hw.lx = 4; else if (hw.lx > hw.max_w - w - 4) hw.lx = hw.max_w - w - 4;
    if (hw.ly < 4) hw.ly = 4; else if (hw.ly > hw.max_h - h - 4) hw.ly = hw.max_h - h - 4;
    g_hud = &hw;
    hw.win = gtk_window_new(GTK_WINDOW_TOPLEVEL);
    gtk_window_set_title(GTK_WINDOW(hw.win), title ? title : "Tomoyo 录屏控制");
    GdkScreen *scr = gdk_screen_get_default(); GdkVisual *vis = scr ? gdk_screen_get_rgba_visual(scr) : NULL;
    if (vis) gtk_widget_set_visual(hw.win, vis);
    gtk_widget_set_app_paintable(hw.win, TRUE);
    hw.da = gtk_drawing_area_new();
    gtk_widget_add_events(hw.da, GDK_BUTTON_PRESS_MASK | GDK_BUTTON_RELEASE_MASK | GDK_POINTER_MOTION_MASK);
    gtk_container_add(GTK_CONTAINER(hw.win), hw.da);
    g_signal_connect(hw.da, "draw", G_CALLBACK(hud_draw), &hw);
    g_signal_connect(hw.da, "button-press-event", G_CALLBACK(hud_btn), &hw);
    g_signal_connect(hw.da, "button-release-event", G_CALLBACK(hud_btn), &hw);
    g_signal_connect(hw.da, "motion-notify-event", G_CALLBACK(hud_mot), &hw);
    g_signal_connect(hw.win, "key-press-event", G_CALLBACK(hud_key), &hw);
    g_signal_connect(hw.win, "delete-event", G_CALLBACK(hud_del), NULL);
    if (is_wl) {
        int kb = tomoyo_cap_wl_shell_version() >= 4 ? 2 : 0;
        tomoyo_cap_wl_attach_layer_surface(hw.win, 3, w, h, hw.lx, hw.ly, kb, "tomoyo-rec-hud", &hw.wl);
    } else {
        gtk_window_set_decorated(GTK_WINDOW(hw.win), FALSE); gtk_window_set_resizable(GTK_WINDOW(hw.win), FALSE);
        gtk_window_set_keep_above(GTK_WINDOW(hw.win), TRUE); gtk_window_set_skip_taskbar_hint(GTK_WINDOW(hw.win), TRUE);
        gtk_window_set_default_size(GTK_WINDOW(hw.win), w, h); gtk_widget_set_size_request(hw.win, w, h);
        gtk_window_move(GTK_WINDOW(hw.win), hw.lx, hw.ly);
    }
    gtk_widget_show_all(hw.win);
    hw.tid = g_timeout_add(150, hud_tick, &hw);
    gtk_main();
    if (hw.tid) { g_source_remove(hw.tid); hw.tid = 0; }
    tomoyo_cap_wl_destroy_layer_surface(&hw.wl.ls); gtk_widget_destroy(hw.win); tomoyo_cap_rec_borders_hide(); g_hud = NULL;
}
