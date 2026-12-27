#define _GNU_SOURCE
#include "linux_wl_internal.h"
#include <gdk/gdkwayland.h>
#include <string.h>

typedef void (*scroll_draw_cb)(void *ctx, int win_id, void *cr, int w, int h);
typedef int  (*scroll_mouse_cb)(void *ctx, int win_id, int kind, int x, int y, int delta_or_btn);
typedef int  (*scroll_tick_cb)(void *ctx);

typedef struct {
    GtkWidget *win, *da;
    wl_ls_t wl;
    int win_id, lx, ly, w, h, visible, accept_focus, is_wl;
    struct wl_output *mon_out;
    int mon_x, mon_y, mon_w, mon_h;
    int dragging;
    double drag_sx, drag_sy;
    void *ctx;
    scroll_draw_cb on_draw;
    scroll_mouse_cb on_mouse;
} panel_win_t;

typedef struct {
    panel_win_t hud;
    panel_win_t prev;
    void *ctx;
    scroll_tick_cb on_tick;
    guint tid;
} scroll_ui_t;

static scroll_ui_t *g_ui = NULL;

/* The previous request and session are closed before offering another. */
int tomoyo_cap_scroll_reselect(const char *interruption) {
    GtkWidget *d = gtk_message_dialog_new(NULL, GTK_DIALOG_MODAL, GTK_MESSAGE_WARNING, GTK_BUTTONS_NONE,
        "%s", interruption ? interruption : "请共享长截图选区所在的显示器");
    gtk_message_dialog_format_secondary_text(GTK_MESSAGE_DIALOG(d), "%s", interruption ?
        "已保留长截图选区。重新共享时，请选择带有当前桌面预览的屏幕。" :
        "请点击带有当前桌面预览的屏幕。“共享虚拟屏幕”会新建空白桌面。");
    gtk_dialog_add_buttons(GTK_DIALOG(d), "取消", GTK_RESPONSE_CANCEL,
        interruption ? "重新共享" : "重新选择", GTK_RESPONSE_ACCEPT, NULL);
    gtk_dialog_set_default_response(GTK_DIALOG(d), GTK_RESPONSE_ACCEPT);
    int response = gtk_dialog_run(GTK_DIALOG(d));
    gtk_widget_destroy(d);
    return response == GTK_RESPONSE_ACCEPT;
}

void tomoyo_cap_scroll_ui_monitor_metrics(
    int x, int y, int w, int h, int snap_w, int snap_h,
    int *olx, int *oly, int *olw, int *olh, int *omw, int *omh, double *osx, double *osy
) {
    gtk_init_check(NULL, NULL);
    GdkRectangle mg = {0, 0, snap_w > 0 ? snap_w : 1920, snap_h > 0 ? snap_h : 1080};
    double sx = 1.0, sy = 1.0;
    tomoyo_cap_find_monitor_for_rect(x, y, w, h, snap_w, snap_h, &mg, &sx, &sy);
    if (olx) *olx = (int)(x * sx + 0.5) - mg.x;
    if (oly) *oly = (int)(y * sy + 0.5) - mg.y;
    if (olw) *olw = (int)(w * sx + 0.5);
    if (olh) *olh = (int)(h * sy + 0.5);
    if (omw) *omw = mg.width > 0 ? mg.width : 1920;
    if (omh) *omh = mg.height > 0 ? mg.height : 1080;
    if (osx) *osx = sx;
    if (osy) *osy = sy;
}

static void destroy_panel(panel_win_t *p) {
    if (!p) return;
    if (p->is_wl) tomoyo_cap_wl_destroy_layer_surface(&p->wl.ls);
    if (p->win) {
        gtk_widget_destroy(p->win);
        p->win = NULL;
        p->da = NULL;
    }
    p->dragging = 0;
}

static gboolean panel_draw(GtkWidget *w, cairo_t *cr, gpointer ud) {
    panel_win_t *p = (panel_win_t *)ud;
    cairo_save(cr); cairo_set_operator(cr, CAIRO_OPERATOR_CLEAR); cairo_paint(cr); cairo_restore(cr);
    if (p && p->on_draw) p->on_draw(p->ctx, p->win_id, cr, gtk_widget_get_allocated_width(w), gtk_widget_get_allocated_height(w));
    return TRUE;
}

static gboolean panel_btn(GtkWidget *w, GdkEventButton *ev, gpointer ud) {
    (void)w;
    panel_win_t *p = (panel_win_t *)ud;
    if (!p || !p->on_mouse) return FALSE;
    if (ev->type != GDK_BUTTON_PRESS && ev->type != GDK_BUTTON_RELEASE) return TRUE;
    int k = (ev->type == GDK_BUTTON_RELEASE) ? 4 : 1;
    if (k == 4) {
        p->dragging = 0;
        if (!p->is_wl && p->win && p->win_id == 0) {
            int gx = 0, gy = 0;
            gtk_window_get_position(GTK_WINDOW(p->win), &gx, &gy);
            p->lx = gx - p->mon_x; p->ly = gy - p->mon_y;
        }
    }
    int rc = p->on_mouse(p->ctx, p->win_id, k, (int)ev->x, (int)ev->y, (int)ev->button);
    if (rc == 2 && k == 1 && ev->button == 1 && p->win_id == 0) {
        if (p->is_wl && p->wl.ls) { p->dragging = 1; p->drag_sx = ev->x; p->drag_sy = ev->y; }
        else gtk_window_begin_move_drag(GTK_WINDOW(p->win), 1, (gint)ev->x_root, (gint)ev->y_root, ev->time);
    } else if (rc == 1) {
        gtk_main_quit();
    } else if (rc == 3 || k == 1) {
        if (g_ui && g_ui->hud.da) gtk_widget_queue_draw(g_ui->hud.da);
        if (g_ui && g_ui->prev.da) gtk_widget_queue_draw(g_ui->prev.da);
    }
    return TRUE;
}

static gboolean panel_mot(GtkWidget *w, GdkEventMotion *ev, gpointer ud) {
    (void)w;
    panel_win_t *p = (panel_win_t *)ud;
    if (!p) return FALSE;
    if (p->dragging && p->is_wl && p->wl.ls) {
        int nx = p->lx + (int)(ev->x - p->drag_sx);
        int ny = p->ly + (int)(ev->y - p->drag_sy);
        if (nx < 4) nx = 4;
        if (ny < 4) ny = 4;
        if (p->mon_w > p->w + 8 && nx > p->mon_w - p->w - 4) nx = p->mon_w - p->w - 4;
        if (p->mon_h > p->h + 8 && ny > p->mon_h - p->h - 4) ny = p->mon_h - p->h - 4;
        if (nx != p->lx || ny != p->ly) {
            p->lx = nx; p->ly = ny;
            tomoyo_cap_wl_update_layer_geom(p->win, p->wl.ls, p->w, p->h, nx, ny);
        }
        return TRUE;
    }
    if (p->on_mouse) {
        int rc = p->on_mouse(p->ctx, p->win_id, 5, (int)ev->x, (int)ev->y, 0);
        if (rc == 3 && p->da) gtk_widget_queue_draw(p->da);
    }
    return FALSE;
}

// A stale hover hint used to mask the recovery instructions after a
// direction change, even when the pointer was back over the page.
static gboolean panel_leave(GtkWidget *w, GdkEventCrossing *ev, gpointer ud) {
    (void)ev;
    panel_win_t *p = (panel_win_t *)ud;
    if (p && p->on_mouse && p->on_mouse(p->ctx, p->win_id, 5, -1, -1, 0) == 3)
        gtk_widget_queue_draw(w);
    return FALSE;
}

static gboolean panel_scroll(GtkWidget *w, GdkEventScroll *ev, gpointer ud) {
    (void)w;
    panel_win_t *p = (panel_win_t *)ud;
    if (!p || !p->on_mouse) return FALSE;
    int delta = 0;
    if (ev->direction == GDK_SCROLL_UP) delta = 120;
    else if (ev->direction == GDK_SCROLL_DOWN) delta = -120;
    else if (ev->direction == GDK_SCROLL_SMOOTH) {
        double dx = 0.0, dy = 0.0;
        if (gdk_event_get_scroll_deltas((GdkEvent *)ev, &dx, &dy)) {
            double scaled = -dy * 120.0;
            delta = (int)(scaled + (scaled >= 0.0 ? 0.5 : -0.5));
        }
    }
    if (delta != 0) {
        int rc = p->on_mouse(p->ctx, p->win_id, 6, (int)ev->x, (int)ev->y, delta);
        if (rc == 3 && p->da) gtk_widget_queue_draw(p->da);
    }
    return TRUE;
}

static gboolean panel_key(GtkWidget *w, GdkEventKey *ev, gpointer ud) {
    (void)w;
    panel_win_t *p = (panel_win_t *)ud;
    if (ev->keyval == 0xFF1B) { gtk_main_quit(); return TRUE; }
    if (p && p->on_mouse) {
        int rc = p->on_mouse(p->ctx, p->win_id, 9, (int)ev->keyval, 0, (int)ev->state);
        if (rc == 1) gtk_main_quit();
        else if (rc == 3) {
            if (g_ui && g_ui->hud.da) gtk_widget_queue_draw(g_ui->hud.da);
            if (g_ui && g_ui->prev.da) gtk_widget_queue_draw(g_ui->prev.da);
        }
        if (rc) return TRUE;
    }
    return FALSE;
}

static gboolean panel_del(GtkWidget *w, GdkEvent *e, gpointer ud) {
    (void)w; (void)e; (void)ud;
    gtk_main_quit();
    return TRUE;
}

static void create_panel(panel_win_t *p) {
    destroy_panel(p);
    if (!p || !p->visible || p->w <= 0 || p->h <= 0) return;
    p->win = gtk_window_new(GTK_WINDOW_TOPLEVEL);
    gtk_window_set_title(GTK_WINDOW(p->win), p->win_id == 0 ? "Tomoyo 长截图" : "Tomoyo 长截图预览");
    gtk_window_set_accept_focus(GTK_WINDOW(p->win), p->accept_focus ? TRUE : FALSE);
    GdkScreen *scr = gdk_screen_get_default();
    GdkVisual *vis = scr ? gdk_screen_get_rgba_visual(scr) : NULL;
    if (vis) gtk_widget_set_visual(p->win, vis);
    gtk_widget_set_app_paintable(p->win, TRUE);
    p->da = gtk_drawing_area_new();
    gint mask = GDK_BUTTON_PRESS_MASK | GDK_BUTTON_RELEASE_MASK | GDK_POINTER_MOTION_MASK | GDK_LEAVE_NOTIFY_MASK;
    if (p->win_id == 1) mask |= GDK_SCROLL_MASK | GDK_SMOOTH_SCROLL_MASK;
    gtk_widget_add_events(p->da, mask);
    gtk_container_add(GTK_CONTAINER(p->win), p->da);
    g_signal_connect(p->da, "draw", G_CALLBACK(panel_draw), p);
    g_signal_connect(p->da, "button-press-event", G_CALLBACK(panel_btn), p);
    g_signal_connect(p->da, "button-release-event", G_CALLBACK(panel_btn), p);
    g_signal_connect(p->da, "motion-notify-event", G_CALLBACK(panel_mot), p);
    if (p->win_id == 1) g_signal_connect(p->da, "scroll-event", G_CALLBACK(panel_scroll), p);
    if (p->win_id == 0) {
        g_signal_connect(p->da, "leave-notify-event", G_CALLBACK(panel_leave), p);
        g_signal_connect(p->win, "key-press-event", G_CALLBACK(panel_key), p);
        g_signal_connect(p->win, "delete-event", G_CALLBACK(panel_del), p);
    }
    if (p->is_wl) {
        int kb = (p->accept_focus && tomoyo_cap_wl_shell_version() >= 4) ? 2 : 0;
        const char *ns = (p->win_id == 0) ? "tomoyo-scroll-hud" : "tomoyo-scroll-preview";
        tomoyo_cap_wl_attach_layer_surface_on(p->win, p->mon_out, 3, p->w, p->h, p->lx, p->ly, kb, ns, &p->wl);
    } else {
        gtk_window_set_decorated(GTK_WINDOW(p->win), FALSE);
        gtk_window_set_resizable(GTK_WINDOW(p->win), FALSE);
        gtk_window_set_keep_above(GTK_WINDOW(p->win), TRUE);
        gtk_window_set_skip_taskbar_hint(GTK_WINDOW(p->win), TRUE);
        gtk_window_set_skip_pager_hint(GTK_WINDOW(p->win), TRUE);
        gtk_window_set_default_size(GTK_WINDOW(p->win), p->w, p->h);
        gtk_widget_set_size_request(p->win, p->w, p->h);
        gtk_window_move(GTK_WINDOW(p->win), p->mon_x + p->lx, p->mon_y + p->ly);
    }
    gtk_widget_show_all(p->win);
}

static gboolean ui_tick(gpointer ud) {
    scroll_ui_t *ui = (scroll_ui_t *)ud;
    if (!ui || !ui->on_tick) return G_SOURCE_CONTINUE;
    int rc = ui->on_tick(ui->ctx);
    if (rc < 0) {
        ui->tid = 0;
        gtk_main_quit();
        return G_SOURCE_REMOVE;
    }
    if (rc > 0) {
        if (ui->hud.da) gtk_widget_queue_draw(ui->hud.da);
        if (ui->prev.da) gtk_widget_queue_draw(ui->prev.da);
    }
    return G_SOURCE_CONTINUE;
}

void tomoyo_cap_scroll_ui_update_preview(int visible, int lx, int ly, int pw, int ph) {
    if (!g_ui) return;
    panel_win_t *p = &g_ui->prev;
    int changed = (p->lx != lx || p->ly != ly || p->w != pw || p->h != ph);
    p->visible = visible; p->lx = lx; p->ly = ly; p->w = pw; p->h = ph;
    if (!visible) { destroy_panel(p); return; }
    if (!p->win) { create_panel(p); return; }
    if (changed) {
        gtk_widget_set_size_request(p->win, pw, ph);
        gtk_window_resize(GTK_WINDOW(p->win), pw, ph);
        if (p->is_wl && p->wl.ls) tomoyo_cap_wl_update_layer_geom(p->win, p->wl.ls, pw, ph, lx, ly);
        else gtk_window_move(GTK_WINDOW(p->win), p->mon_x + lx, p->mon_y + ly);
    }
    if (p->da) gtk_widget_queue_draw(p->da);
}


void tomoyo_cap_scroll_ui_get_hud_rect(int *ox, int *oy, int *ow, int *oh) {
    if (!g_ui) return;
    if (!g_ui->hud.is_wl && g_ui->hud.win) {
        int gx = 0, gy = 0;
        gtk_window_get_position(GTK_WINDOW(g_ui->hud.win), &gx, &gy);
        g_ui->hud.lx = gx - g_ui->hud.mon_x;
        g_ui->hud.ly = gy - g_ui->hud.mon_y;
    }
    if (ox) *ox = g_ui->hud.lx;
    if (oy) *oy = g_ui->hud.ly;
    if (ow) *ow = g_ui->hud.w;
    if (oh) *oh = g_ui->hud.h;
}

void tomoyo_cap_scroll_ui_redraw(void) {
    if (!g_ui) return;
    if (g_ui->hud.da) gtk_widget_queue_draw(g_ui->hud.da);
    if (g_ui->prev.da) gtk_widget_queue_draw(g_ui->prev.da);
}

void tomoyo_cap_scroll_ui_run(
    int reg_x, int reg_y, int reg_w, int reg_h, int snap_w, int snap_h,
    int hx, int hy, int hw, int hh, int pvis, int px, int py, int pw, int ph,
    void *ctx, scroll_draw_cb on_draw, scroll_mouse_cb on_mouse, scroll_tick_cb on_tick
) {
    if (!gtk_init_check(NULL, NULL)) return;
    int is_wl = tomoyo_cap_wl_ensure_shell();
    GdkRectangle mg = {0, 0, 1920, 1080};
    GdkMonitor *mon = tomoyo_cap_find_monitor_for_rect(reg_x, reg_y, reg_w, reg_h, snap_w, snap_h, &mg, NULL, NULL);
    struct wl_output *wlo = (is_wl && mon) ? gdk_wayland_monitor_get_wl_output(mon) : NULL;
    scroll_ui_t ui;
    memset(&ui, 0, sizeof(ui));
    ui.ctx = ctx; ui.on_tick = on_tick;
    panel_win_t base;
    memset(&base, 0, sizeof(base));
    base.visible = 1;
    base.is_wl = is_wl;
    base.mon_out = wlo;
    base.mon_x = mg.x;
    base.mon_y = mg.y;
    base.mon_w = mg.width > 0 ? mg.width : 1920;
    base.mon_h = mg.height > 0 ? mg.height : 1080;
    base.ctx = ctx;
    base.on_draw = on_draw;
    base.on_mouse = on_mouse;
    ui.hud = base;
    ui.hud.win_id = 0; ui.hud.lx = hx; ui.hud.ly = hy; ui.hud.w = hw; ui.hud.h = hh; ui.hud.accept_focus = 0;
    ui.prev = base;
    ui.prev.win_id = 1; ui.prev.lx = px; ui.prev.ly = py; ui.prev.w = pw; ui.prev.h = ph;
    ui.prev.visible = pvis; ui.prev.accept_focus = 0;
    g_ui = &ui;
    create_panel(&ui.hud);
    if (pvis) create_panel(&ui.prev);
    ui.tid = g_timeout_add(35, ui_tick, &ui);
    gtk_main();
    if (ui.tid) { g_source_remove(ui.tid); ui.tid = 0; }
    destroy_panel(&ui.prev);
    destroy_panel(&ui.hud);
    tomoyo_cap_rec_borders_hide();
    g_ui = NULL;
}
