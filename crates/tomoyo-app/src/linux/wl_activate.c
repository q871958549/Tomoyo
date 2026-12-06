#define _GNU_SOURCE
#include <gtk/gtk.h>
#include <gdk/gdkwayland.h>
#include <wayland-client.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

static const struct wl_interface xdg_activation_token_v1_iface;
static const struct wl_interface xdg_activation_v1_iface;

static const struct wl_interface *g_act_types[] = {
    NULL,
    &wl_surface_interface,
    &xdg_activation_token_v1_iface,
    NULL,
    NULL,
};

static const struct wl_message g_act_reqs[] = {
    { "destroy", "", g_act_types },
    { "get_activation_token", "n", g_act_types + 2 },
    { "activate", "so", g_act_types + 0 },
};

static const struct wl_interface xdg_activation_v1_iface = {
    "xdg_activation_v1", 1, 3, g_act_reqs, 0, NULL
};

static const struct wl_message g_tok_reqs[] = {
    { "set_serial", "uo", g_act_types + 3 },
    { "set_app_id", "s", g_act_types + 0 },
    { "set_surface", "o", g_act_types + 1 },
    { "commit", "", g_act_types },
    { "destroy", "", g_act_types },
};

static const struct wl_message g_tok_evts[] = {
    { "done", "s", g_act_types + 0 },
};

static const struct wl_interface xdg_activation_token_v1_iface = {
    "xdg_activation_token_v1", 1, 5, g_tok_reqs, 1, g_tok_evts
};

static struct wl_proxy *g_xdg_activation = NULL;
static int g_has_layer_shell = 0;
static int g_wl_probed = 0;

static void wl_reg_global(void *d, struct wl_registry *reg, uint32_t id, const char *iface, uint32_t ver) {
    (void)d; (void)ver;
    if (strcmp(iface, "xdg_activation_v1") == 0 && !g_xdg_activation) {
        g_xdg_activation = (struct wl_proxy *)wl_registry_bind(reg, id, &xdg_activation_v1_iface, 1);
    } else if (strcmp(iface, "zwlr_layer_shell_v1") == 0) {
        g_has_layer_shell = 1;
    }
}

static void wl_reg_rem(void *d, struct wl_registry *r, uint32_t id) {
    (void)d; (void)r; (void)id;
}

static const struct wl_registry_listener g_act_reg_ls = { wl_reg_global, wl_reg_rem };

static struct wl_display *ensure_wl_caps(void) {
    GdkDisplay *gd = gdk_display_get_default();
    if (!gd || !GDK_IS_WAYLAND_DISPLAY(gd)) return NULL;
    struct wl_display *wd = gdk_wayland_display_get_wl_display(gd);
    if (!wd) return NULL;
    if (!g_wl_probed) {
        g_wl_probed = 1;
        struct wl_registry *reg = wl_display_get_registry(wd);
        if (reg) {
            wl_registry_add_listener(reg, &g_act_reg_ls, NULL);
            wl_display_roundtrip(wd);
            wl_registry_destroy(reg);
        }
    }
    return wd;
}

int tomoyo_linux_wl_has_activation(void) {
    ensure_wl_caps();
    return g_xdg_activation != NULL ? 1 : 0;
}

int tomoyo_linux_wl_has_layer_shell(void) {
    ensure_wl_caps();
    return g_has_layer_shell;
}

typedef struct {
    struct wl_surface *surface;
    int done;
} act_tok_state_t;

static void on_tok_done(void *ud, struct wl_proxy *tok, const char *token) {
    act_tok_state_t *st = (act_tok_state_t *)ud;
    if (st && g_xdg_activation && st->surface && token && token[0]) {
        wl_proxy_marshal(g_xdg_activation, 2, token, st->surface);
        st->done = 1;
    }
    if (tok) {
        wl_proxy_marshal(tok, 4);
        wl_proxy_destroy(tok);
    }
}

typedef void (*tok_done_fn)(void *, struct wl_proxy *, const char *);
static const tok_done_fn g_tok_ls[1] = { on_tok_done };

static GtkWindow *find_window_by_title(const char *title) {
    if (!title || !title[0]) return NULL;
    GList *tops = gtk_window_list_toplevels();
    GtkWindow *found = NULL;
    for (GList *l = tops; l; l = l->next) {
        if (!GTK_IS_WINDOW(l->data)) continue;
        GtkWindow *w = GTK_WINDOW(l->data);
        const char *wt = gtk_window_get_title(w);
        if (gtk_widget_get_visible(GTK_WIDGET(w)) && wt && strcmp(wt, title) == 0) {
            found = w;
            break;
        }
    }
    g_list_free(tops);
    return found;
}

int tomoyo_linux_wl_activate_title(const char *title) {
    struct wl_display *wd = ensure_wl_caps();
    if (!wd || !g_xdg_activation) return 0;
    GtkWindow *win = find_window_by_title(title);
    if (!win) return 0;
    GdkWindow *gw = gtk_widget_get_window(GTK_WIDGET(win));
    if (!gw || !GDK_IS_WAYLAND_WINDOW(gw)) return 0;
    struct wl_surface *surf = gdk_wayland_window_get_wl_surface(gw);
    if (!surf) return 0;

    struct wl_proxy *tok = wl_proxy_marshal_constructor(
        g_xdg_activation, 1, &xdg_activation_token_v1_iface, NULL);
    if (!tok) return 0;

    act_tok_state_t st = { surf, 0 };
    wl_proxy_add_listener(tok, (void (**)(void))g_tok_ls, &st);
    wl_proxy_marshal(tok, 1, "tomoyo");
    wl_proxy_marshal(tok, 2, surf);
    wl_proxy_marshal(tok, 3);
    wl_display_roundtrip(wd);
    if (!st.done) {
        wl_proxy_marshal(tok, 4);
        wl_proxy_destroy(tok);
        return 0;
    }
    wl_display_flush(wd);
    return 1;
}
