#include "portal_hk_internal.h"
#include <stdlib.h>
#include <unistd.h>

int tomoyo_portal_hk_list(void *phk) {
    portal_hk_t *p = (portal_hk_t *)phk;
    if (!p || !p->bus || !p->session_handle) return 0;
    p->seq++;
    gchar *tok = g_strdup_printf("tomoyo_list_%lu_%u", (unsigned long)getpid(), p->seq);
    tomoyo_portal_hk_subscribe_slot(p, &p->list_req_sub_id, tok, tomoyo_portal_hk_on_list_resp);
    GVariantBuilder opts;
    g_variant_builder_init(&opts, G_VARIANT_TYPE("a{sv}"));
    g_variant_builder_add(&opts, "{sv}", "handle_token", g_variant_new_string(tok));
    g_free(tok);

    g_dbus_connection_call(
        p->bus, "org.freedesktop.portal.Desktop", "/org/freedesktop/portal/desktop",
        "org.freedesktop.portal.GlobalShortcuts", "ListShortcuts",
        g_variant_new("(oa{sv})", p->session_handle, &opts),
        G_VARIANT_TYPE("(o)"), G_DBUS_CALL_FLAGS_NONE, 2000, NULL, NULL, NULL
    );
    return 1;
}

int tomoyo_portal_hk_configure(void *phk) {
    portal_hk_t *p = (portal_hk_t *)phk;
    if (!p || !p->bus || !p->session_handle) return 0;
    GVariantBuilder opts;
    g_variant_builder_init(&opts, G_VARIANT_TYPE("a{sv}"));
    GError *err = NULL;
    GVariant *res = g_dbus_connection_call_sync(
        p->bus, "org.freedesktop.portal.Desktop", "/org/freedesktop/portal/desktop",
        "org.freedesktop.portal.GlobalShortcuts", "ConfigureShortcuts",
        g_variant_new("(osa{sv})", p->session_handle, "", &opts),
        NULL, G_DBUS_CALL_FLAGS_NONE, 1500, NULL, &err
    );
    if (res) {
        g_variant_unref(res);
        return 1;
    }
    if (err) g_error_free(err);
    return 0;
}

void tomoyo_portal_hk_destroy(void *phk) {
    portal_hk_t *p = (portal_hk_t *)phk;
    if (!p) return;
    if (p->bus && p->sub_id) g_dbus_connection_signal_unsubscribe(p->bus, p->sub_id);
    if (p->bus && p->changed_sub_id) g_dbus_connection_signal_unsubscribe(p->bus, p->changed_sub_id);
    if (p->bus && p->bind_req_sub_id) g_dbus_connection_signal_unsubscribe(p->bus, p->bind_req_sub_id);
    if (p->bus && p->list_req_sub_id) g_dbus_connection_signal_unsubscribe(p->bus, p->list_req_sub_id);
    if (p->bus && p->session_handle) {
        GVariant *r = g_dbus_connection_call_sync(
            p->bus, "org.freedesktop.portal.Desktop", p->session_handle,
            "org.freedesktop.portal.Session", "Close", NULL, NULL,
            G_DBUS_CALL_FLAGS_NONE, 200, NULL, NULL
        );
        if (r) g_variant_unref(r);
    }
    g_free(p->session_handle);
    if (p->bus) g_object_unref(p->bus);
    free(p);
}
