#include "shell_internal.h"
#include <stdlib.h>
#include <string.h>

typedef struct {
    tomoyo_cmd_cb cb;
    void *ctx;
    uint32_t cmd;
    tomoyo_app_t *app;
} menu_pick_t;

static void on_popup_activate(GtkMenuItem *it, gpointer ud) {
    (void)it;
    menu_pick_t *p = (menu_pick_t *)ud;
    if (p && p->app) p->app->menu_picked = 1;
    if (p && p->cb) p->cb(p->ctx, p->cmd);
}

static void free_menu_pick(gpointer ud, GClosure *cl) {
    (void)cl;
    free(ud);
}

static gboolean destroy_menu_idle(gpointer ud) {
    gtk_widget_destroy(GTK_WIDGET(ud));
    g_object_unref(ud);
    return G_SOURCE_REMOVE;
}

static void on_popup_done(GtkMenuShell *ms, gpointer ud) {
    menu_pick_t *p = (menu_pick_t *)ud;
    uint32_t code = (p && p->app && p->app->menu_picked) ? 0xFFFFFFFEu : 0u;
    if (p && p->cb) p->cb(p->ctx, code);
    g_idle_add(destroy_menu_idle, ms);
}

static void show_tray_binding(GtkWidget *menu, const char *slot, int local) {
    GtkMenuItem *row = g_object_get_data(G_OBJECT(menu), slot);
    if (!row) return;
    const char *label = g_object_get_data(G_OBJECT(row), local ? "with-key" : "without-key");
    if (label && g_strcmp0(gtk_menu_item_get_label(row), label))
        gtk_menu_item_set_label(row, label);
}

void tomoyo_linux_tray_set_title(tomoyo_app_t *a, const char *title, const char *status, int local) {
    if (!a || !a->tray || !title) return;
    app_indicator_set_title(a->tray, title);
    if (!a->tray_menu || !status) return;
    GtkMenuItem *row = g_object_get_data(G_OBJECT(a->tray_menu), "context-status");
    if (row && g_strcmp0(gtk_menu_item_get_label(row), status) != 0)
        gtk_menu_item_set_label(row, status);
    show_tray_binding(a->tray_menu, "main", local);
    show_tray_binding(a->tray_menu, "panel", local);
}

// Transient notifications never take focus. A capture may start before the
// desktop has acknowledged Notify, so also dismiss out-of-date replies.
static guint hint_serial, hint_id;
static gint64 hint_started;
static const char *hint_service = "org.freedesktop.Notifications";
static const char *hint_path = "/org/freedesktop/Notifications";

static void close_hint(GDBusConnection *bus, guint id) {
    if (id) g_dbus_connection_call(bus, hint_service, hint_path, hint_service,
        "CloseNotification", g_variant_new("(u)", id), NULL,
        G_DBUS_CALL_FLAGS_NO_AUTO_START, 500, NULL, NULL, NULL);
}

static void on_hint_sent(GObject *src, GAsyncResult *result, gpointer data) {
    GDBusConnection *bus = G_DBUS_CONNECTION(src);
    GVariant *reply = g_dbus_connection_call_finish(bus, result, NULL);
    if (!reply) return;
    guint id = 0;
    g_variant_get(reply, "(u)", &id);
    g_variant_unref(reply);
    if (GPOINTER_TO_UINT(data) == hint_serial) hint_id = id;
    else close_hint(bus, id);
}

void tomoyo_linux_context_hint(const char *status) {
    ++hint_serial;
    gint64 now = g_get_monotonic_time();
    if (now - hint_started > 3 * G_USEC_PER_SEC) hint_id = 0;
    if (!hint_id && !status) return;
    GDBusConnection *bus = g_bus_get_sync(G_BUS_TYPE_SESSION, NULL, NULL);
    if (!bus) return;
    if (status) {
        hint_started = now;
        GVariantBuilder hints;
        g_variant_builder_init(&hints, G_VARIANT_TYPE("a{sv}"));
        g_variant_builder_add(&hints, "{sv}", "transient", g_variant_new_boolean(TRUE));
        g_variant_builder_add(&hints, "{sv}", "suppress-sound", g_variant_new_boolean(TRUE));
        g_dbus_connection_call(bus, hint_service, hint_path, hint_service,
            "Notify", g_variant_new("(susssasa{sv}i)", "Tomoyo", hint_id, "input-keyboard",
                                    status, "", NULL, &hints, 1800),
            G_VARIANT_TYPE("(u)"), G_DBUS_CALL_FLAGS_NO_AUTO_START, 1000, NULL,
            on_hint_sent, GUINT_TO_POINTER(hint_serial));
    } else {
        close_hint(bus, hint_id);
    }
    hint_id = 0;
    g_object_unref(bus);
}

void tomoyo_linux_tray_set_menu(tomoyo_app_t *a, const tomoyo_menu_item_t *items, size_t n) {
    if (!a || !a->tray || !items) return;
    GtkWidget *menu = gtk_menu_new();
    for (size_t i = 0; i < n; i++) {
        if (!items[i].label || strcmp(items[i].label, "---") == 0) {
            gtk_menu_shell_append(GTK_MENU_SHELL(menu), gtk_separator_menu_item_new());
            continue;
        }
        GtkWidget *mi = items[i].checked
            ? gtk_check_menu_item_new_with_label(items[i].label)
            : gtk_menu_item_new_with_label(items[i].label);
        if (!items[i].cmd) g_object_set_data(G_OBJECT(menu), "context-status", mi);
        if (items[i].cmd == 1 || items[i].cmd == 5) {
            const char *end = strstr(items[i].label, " (");
            if (end) {
                g_object_set_data(G_OBJECT(menu), items[i].cmd == 1 ? "main" : "panel", mi);
                g_object_set_data_full(G_OBJECT(mi), "with-key", g_strdup(items[i].label), g_free);
                g_object_set_data_full(G_OBJECT(mi), "without-key", g_strndup(items[i].label, end - items[i].label), g_free);
            }
        }
        if (items[i].checked) gtk_check_menu_item_set_active(GTK_CHECK_MENU_ITEM(mi), TRUE);
        if (items[i].disabled) gtk_widget_set_sensitive(mi, FALSE);
        menu_pick_t *p = (menu_pick_t *)malloc(sizeof(menu_pick_t));
        p->cb = a->on_tray_cmd; p->ctx = a->ctx; p->cmd = items[i].cmd; p->app = NULL;
        g_signal_connect_data(mi, "activate", G_CALLBACK(on_popup_activate), p, free_menu_pick, 0);
        gtk_menu_shell_append(GTK_MENU_SHELL(menu), mi);
    }
    gtk_widget_show_all(menu);
    app_indicator_set_menu(a->tray, GTK_MENU(menu));
    a->tray_menu = menu;
}

void tomoyo_linux_tray_setup(tomoyo_app_t *a, const char *icon_path, const char *hotkey_lbl) {
    if (!a || !icon_path) return;
    G_GNUC_BEGIN_IGNORE_DEPRECATIONS
    a->tray = app_indicator_new("tomoyo-launcher", icon_path, APP_INDICATOR_CATEGORY_APPLICATION_STATUS);
    G_GNUC_END_IGNORE_DEPRECATIONS
    app_indicator_set_status(a->tray, APP_INDICATOR_STATUS_ACTIVE);
    app_indicator_set_title(a->tray, hotkey_lbl ? hotkey_lbl : "Tomoyo");
    const tomoyo_menu_item_t defaults[] = {
        { "显示 Tomoyo", 1, -1, 0, 0 }, { "设置中心...", 2, -1, 0, 0 },
        { "---", 0, -1, 0, 1 }, { "退出 Tomoyo", 9, -1, 0, 0 }
    };
    tomoyo_linux_tray_set_menu(a, defaults, sizeof(defaults) / sizeof(defaults[0]));
}

void tomoyo_linux_show_popup(
    tomoyo_app_t *a,
    const tomoyo_menu_item_t *items,
    size_t n,
    tomoyo_cmd_cb cb,
    void *ctx
) {
    if (a) a->menu_picked = 0;
    GtkWidget *root = (GtkWidget *)g_object_ref_sink(gtk_menu_new());
    GtkWidget **subs = (GtkWidget **)calloc(n > 0 ? n : 1, sizeof(GtkWidget *));
    for (size_t i = 0; i < n && subs; i++) {
        GtkWidget *pm = (items[i].parent_idx >= 0 && (size_t)items[i].parent_idx < n && subs[items[i].parent_idx])
            ? subs[items[i].parent_idx] : root;
        if (!items[i].label || strcmp(items[i].label, "---") == 0) {
            gtk_menu_shell_append(GTK_MENU_SHELL(pm), gtk_separator_menu_item_new());
            continue;
        }
        gboolean is_sub = (items[i].cmd == 0);
        GtkWidget *mi = (!is_sub && items[i].checked)
            ? gtk_check_menu_item_new_with_label(items[i].label)
            : gtk_menu_item_new_with_label(items[i].label);
        if (!is_sub && items[i].checked) gtk_check_menu_item_set_active(GTK_CHECK_MENU_ITEM(mi), TRUE);
        if (items[i].disabled) gtk_widget_set_sensitive(mi, FALSE);
        if (is_sub) {
            subs[i] = gtk_menu_new();
            gtk_menu_item_set_submenu(GTK_MENU_ITEM(mi), subs[i]);
        } else {
            menu_pick_t *p = (menu_pick_t *)malloc(sizeof(menu_pick_t));
            p->cb = cb; p->ctx = ctx; p->cmd = items[i].cmd; p->app = a;
            g_signal_connect_data(mi, "activate", G_CALLBACK(on_popup_activate), p, free_menu_pick, 0);
        }
        gtk_menu_shell_append(GTK_MENU_SHELL(pm), mi);
    }
    free(subs);
    menu_pick_t *pd = (menu_pick_t *)malloc(sizeof(menu_pick_t));
    pd->cb = cb; pd->ctx = ctx; pd->cmd = 0; pd->app = a;
    g_signal_connect_data(root, "selection-done", G_CALLBACK(on_popup_done), pd, free_menu_pick, 0);
    gtk_widget_show_all(root);
    GdkEvent *ev = gtk_get_current_event();
    if (a && a->popup_from_kb && a->entry) {
        gtk_menu_popup_at_widget(GTK_MENU(root), a->entry, GDK_GRAVITY_SOUTH_WEST, GDK_GRAVITY_NORTH_WEST, ev);
    } else {
        gtk_menu_popup_at_pointer(GTK_MENU(root), ev);
    }
    if (ev) gdk_event_free(ev);
    if (a) a->popup_from_kb = 0;
}

static void cb_toggle_overwrite(GtkEntry *e, gpointer ud) {
    (void)ud;
    g_signal_stop_emission_by_name(e, "toggle-overwrite");
    gtk_entry_set_overwrite_mode(e, FALSE);
}

static void cb_preedit_changed(GtkEntry *e, const gchar *preedit, gpointer ud) {
    (void)e;
    tomoyo_app_t *a = (tomoyo_app_t *)ud;
    if (!a) return;
    int next = (preedit && preedit[0] != '\0') ? 1 : 0;
    if (next != a->has_preedit) {
        a->has_preedit = next;
        if (a->darea) gtk_widget_queue_draw(a->darea);
    }
}

static void set_atk_label(GtkWidget *w, const char *name, const char *desc) {
    if (!w) return;
    AtkObject *obj = gtk_widget_get_accessible(w);
    if (!obj) return;
    atk_object_set_name(obj, name);
    atk_object_set_description(obj, desc);
}

void tomoyo_linux_entry_init_guards(tomoyo_app_t *a) {
    if (!a || !a->entry) return;
    set_atk_label(a->window, "Tomoyo Launcher", "Tomoyo quick launcher popup window");
    set_atk_label(a->entry, "Tomoyo Search", "Search apps, files, calculations, web shortcuts, and workflows");
    gtk_entry_set_overwrite_mode(GTK_ENTRY(a->entry), FALSE);
    g_signal_connect(a->entry, "toggle-overwrite", G_CALLBACK(cb_toggle_overwrite), a);
    g_signal_connect(a->entry, "preedit-changed", G_CALLBACK(cb_preedit_changed), a);
}

int tomoyo_linux_entry_has_preedit(tomoyo_app_t *a) {
    return (a && a->has_preedit) ? 1 : 0;
}

void tomoyo_linux_ui_set_theme(
    tomoyo_app_t *a, uint32_t text_rgb, uint32_t bg_rgb, uint32_t accent_rgb,
    const char *font_css, int font_px
) {
    if (!a) return;
    const char *fam = (font_css && font_css[0]) ? font_css : "sans-serif";
    char css[1280];
    snprintf(css, sizeof(css),
        "window#tomoyo-shell { background-color: transparent; background-image: none; border: none; box-shadow: none; } "
        "entry#tomoyo-input { background: transparent; background-color: rgba(%u,%u,%u,0.01); "
        "color: #%06x; caret-color: #%06x; -GtkWidget-cursor-aspect-ratio: 0.07; "
        "border: none; box-shadow: none; outline: none; min-height: 0; padding: 0; "
        "font-family: %s; font-size: %dpx; } "
        "entry#tomoyo-input:focus { border: none; box-shadow: none; outline: none; } "
        "entry#tomoyo-input selection, entry#tomoyo-input selection:focus { "
        "background-color: rgba(%u,%u,%u,0.24); color: #%06x; }",
        (bg_rgb >> 16) & 0xff, (bg_rgb >> 8) & 0xff, bg_rgb & 0xff,
        text_rgb & 0xffffff, accent_rgb & 0xffffff, fam, font_px,
        (accent_rgb >> 16) & 0xff, (accent_rgb >> 8) & 0xff, accent_rgb & 0xff,
        text_rgb & 0xffffff);
    gtk_css_provider_load_from_data(a->css, css, -1, NULL);
}

extern int tomoyo_wl_clip_active(void);
extern uint8_t *tomoyo_wl_clip_read_primary(size_t *out_len);

char *tomoyo_linux_clipboard_get_primary_text(void) {
    if (tomoyo_wl_clip_active()) {
        size_t len = 0;
        uint8_t *raw = tomoyo_wl_clip_read_primary(&len);
        if (raw && len > 0) return (char *)raw;
        free(raw);
        return NULL;
    }
    GtkClipboard *cb = gtk_clipboard_get(GDK_SELECTION_PRIMARY);
    if (!cb) return NULL;
    gchar *txt = gtk_clipboard_wait_for_text(cb);
    if (!txt) return NULL;
    char *copy = strdup(txt);
    g_free(txt);
    return copy;
}
