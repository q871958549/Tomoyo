#ifndef TOMOYO_PORTAL_HK_INTERNAL_H
#define TOMOYO_PORTAL_HK_INTERNAL_H

#include <gio/gio.h>
#include <glib.h>

typedef void (*portal_fire_cb)(void *ctx, const char *shortcut_id);
typedef void (*portal_changed_cb)(void *ctx, const char *pairs_utf8);

typedef struct {
    GDBusConnection *bus;
    guint sub_id;
    guint changed_sub_id;
    guint bind_req_sub_id;
    guint list_req_sub_id;
    gchar *session_handle;
    portal_fire_cb cb;
    portal_changed_cb changed_cb;
    void *ctx;
    guint seq;
} portal_hk_t;

void tomoyo_portal_hk_subscribe_slot(
    portal_hk_t *p, guint *slot, const gchar *tok, GDBusSignalCallback cb
);
void tomoyo_portal_hk_on_list_resp(
    GDBusConnection *c, const gchar *s, const gchar *path, const gchar *iface, const gchar *sig,
    GVariant *params, gpointer ud
);

#endif
