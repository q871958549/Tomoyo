#include <gio/gio.h>
#include <X11/Xlib.h>
#include <X11/Xatom.h>
#include <X11/keysym.h>
#include <X11/extensions/XTest.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

char *tomoyo_linux_active_app_name(void) {
    Display *dpy = XOpenDisplay(NULL);
    if (!dpy) return NULL;
    Window root = DefaultRootWindow(dpy);
    Atom a_act = XInternAtom(dpy, "_NET_ACTIVE_WINDOW", True);
    Atom a_pid = XInternAtom(dpy, "_NET_WM_PID", True);
    char *res = NULL;
    if (a_act != None && a_pid != None) {
        Atom rt; int rf; unsigned long n, ba; unsigned char *prop = NULL;
        if (XGetWindowProperty(dpy, root, a_act, 0, 1, False, XA_WINDOW, &rt, &rf, &n, &ba, &prop) == Success && prop && n >= 1) {
            Window aw = *(Window *)prop;
            XFree(prop); prop = NULL;
            if (aw && XGetWindowProperty(dpy, aw, a_pid, 0, 1, False, XA_CARDINAL, &rt, &rf, &n, &ba, &prop) == Success && prop && n >= 1) {
                unsigned long pid = *(unsigned long *)prop;
                char pbuf[64]; snprintf(pbuf, sizeof(pbuf), "/proc/%lu/comm", pid);
                FILE *f = fopen(pbuf, "r");
                if (f) {
                    char line[128] = {0};
                    if (fgets(line, sizeof(line), f)) {
                        size_t L = strlen(line);
                        if (L > 0 && line[L - 1] == '\n') line[L - 1] = '\0';
                        res = strdup(line);
                    }
                    fclose(f);
                }
            }
            if (prop) XFree(prop);
        }
    }
    XCloseDisplay(dpy);
    return res;
}

int tomoyo_linux_x11_fg_fullscreen(void) {
    Display *dpy = XOpenDisplay(NULL);
    if (!dpy) return 0;
    Atom a_act = XInternAtom(dpy, "_NET_ACTIVE_WINDOW", True), a_st = XInternAtom(dpy, "_NET_WM_STATE", True), a_fs = XInternAtom(dpy, "_NET_WM_STATE_FULLSCREEN", True);
    int fs = 0; Atom rt; int rf; unsigned long n, ba; unsigned char *prop = NULL;
    if (a_act != None && a_st != None && a_fs != None
        && XGetWindowProperty(dpy, DefaultRootWindow(dpy), a_act, 0, 1, False, XA_WINDOW, &rt, &rf, &n, &ba, &prop) == Success && prop && n >= 1) {
        Window aw = *(Window *)prop; XFree(prop); prop = NULL;
        if (aw && XGetWindowProperty(dpy, aw, a_st, 0, 16, False, XA_ATOM, &rt, &rf, &n, &ba, &prop) == Success && prop) {
            for (unsigned long i = 0; i < n; i++) if (((Atom *)prop)[i] == a_fs) { fs = 1; break; }
        }
    }
    if (prop) XFree(prop);
    XCloseDisplay(dpy);
    return fs;
}

void tomoyo_linux_send_ctrl_chord(char key) {
    Display *dpy = XOpenDisplay(NULL);
    if (!dpy) return;
    KeyCode ctrl = XKeysymToKeycode(dpy, XK_Control_L);
    KeyCode kc = XKeysymToKeycode(dpy, (KeySym)(unsigned char)key);
    if (ctrl && kc) {
        XTestFakeKeyEvent(dpy, ctrl, True, 0);
        XTestFakeKeyEvent(dpy, kc, True, 0);
        XTestFakeKeyEvent(dpy, kc, False, 0);
        XTestFakeKeyEvent(dpy, ctrl, False, 0);
        XFlush(dpy);
    }
    XCloseDisplay(dpy);
}

typedef void (*kga_fire_cb)(void *ctx, const char *action_id);
typedef struct { GDBusConnection *bus; guint sub_id; kga_fire_cb cb; void *ctx; } kga_ctx_t;

static void on_kga_signal(GDBusConnection *c, const gchar *sender, const gchar *path, const gchar *iface, const gchar *sig, GVariant *params, gpointer ud) {
    (void)c; (void)sender; (void)path; (void)iface; (void)sig;
    kga_ctx_t *k = (kga_ctx_t *)ud;
    const gchar *comp = NULL, *act = NULL;
    gint64 ts = 0;
    g_variant_get(params, "(&s&sx)", &comp, &act, &ts);
    if (k && k->cb && comp && act && strcmp(comp, "tomoyo") == 0) k->cb(k->ctx, act);
}

void *tomoyo_kga_connect(kga_fire_cb cb, void *ctx) {
    GError *err = NULL;
    GDBusConnection *bus = g_bus_get_sync(G_BUS_TYPE_SESSION, NULL, &err);
    if (!bus) { if (err) g_error_free(err); return NULL; }
    kga_ctx_t *k = (kga_ctx_t *)calloc(1, sizeof(kga_ctx_t));
    k->bus = bus; k->cb = cb; k->ctx = ctx;
    k->sub_id = g_dbus_connection_signal_subscribe(
        bus, "org.kde.kglobalaccel", "org.kde.kglobalaccel.Component", "globalShortcutPressed",
        "/component/tomoyo", "tomoyo", G_DBUS_SIGNAL_FLAGS_NONE, on_kga_signal, k, NULL
    );
    return k;
}

static int kga_query_action(
    GDBusConnection *bus, int qt_key,
    char *comp_out, size_t clen, char *act_out, size_t alen,
    char *app_out, size_t aplen, char *fr_out, size_t flen
) {
    if (comp_out && clen) comp_out[0] = '\0';
    if (act_out && alen) act_out[0] = '\0';
    if (app_out && aplen) app_out[0] = '\0';
    if (fr_out && flen) fr_out[0] = '\0';
    GError *err = NULL;
    GVariant *ov = g_dbus_connection_call_sync(
        bus, "org.kde.kglobalaccel", "/kglobalaccel", "org.kde.KGlobalAccel",
        "action", g_variant_new("(i)", qt_key), G_VARIANT_TYPE("(as)"),
        G_DBUS_CALL_FLAGS_NONE, 250, NULL, &err
    );
    if (!ov) { if (err) g_error_free(err); return -1; }
    GVariantIter *it = NULL; g_variant_get(ov, "(as)", &it);
    const gchar *parts[4] = {0}; int idx = 0; const gchar *s = NULL;
    while (idx < 4 && g_variant_iter_next(it, "&s", &s)) parts[idx++] = s;
    int owned = (idx >= 1 && parts[0] && parts[0][0]);
    if (owned) {
        if (comp_out && clen) snprintf(comp_out, clen, "%s", parts[0]);
        if (act_out && alen && idx >= 2 && parts[1]) snprintf(act_out, alen, "%s", parts[1]);
        if (app_out && aplen && idx >= 3 && parts[2]) snprintf(app_out, aplen, "%s", parts[2]);
        if (fr_out && flen && idx >= 4 && parts[3]) snprintf(fr_out, flen, "%s", parts[3]);
    }
    g_variant_iter_free(it); g_variant_unref(ov);
    return owned ? 1 : 0;
}

static int kga_strip_foreign_key(
    GDBusConnection *bus, const char *comp, const char *act, const char *app, const char *fr, int qt_key
) {
    GVariantBuilder oa; g_variant_builder_init(&oa, G_VARIANT_TYPE("as"));
    g_variant_builder_add(&oa, "s", comp);
    g_variant_builder_add(&oa, "s", act[0] ? act : comp);
    g_variant_builder_add(&oa, "s", app[0] ? app : comp);
    g_variant_builder_add(&oa, "s", fr[0] ? fr : comp);
    GVariant *cur = g_dbus_connection_call_sync(
        bus, "org.kde.kglobalaccel", "/kglobalaccel", "org.kde.KGlobalAccel",
        "shortcut", g_variant_new("(as)", &oa), G_VARIANT_TYPE("(ai)"),
        G_DBUS_CALL_FLAGS_NONE, 250, NULL, NULL
    );
    if (!cur) return 0;
    GVariantIter *it = NULL; gint32 k = 0;
    GVariantBuilder oa2, nk;
    g_variant_builder_init(&oa2, G_VARIANT_TYPE("as"));
    g_variant_builder_add(&oa2, "s", comp);
    g_variant_builder_add(&oa2, "s", act[0] ? act : comp);
    g_variant_builder_add(&oa2, "s", app[0] ? app : comp);
    g_variant_builder_add(&oa2, "s", fr[0] ? fr : comp);
    g_variant_builder_init(&nk, G_VARIANT_TYPE("ai"));
    g_variant_get(cur, "(ai)", &it);
    while (g_variant_iter_next(it, "i", &k)) {
        if (k != qt_key) g_variant_builder_add(&nk, "i", k);
    }
    g_variant_iter_free(it); g_variant_unref(cur);
    GVariant *r = g_dbus_connection_call_sync(
        bus, "org.kde.kglobalaccel", "/kglobalaccel", "org.kde.KGlobalAccel",
        "setForeignShortcut", g_variant_new("(asai)", &oa2, &nk),
        NULL, G_DBUS_CALL_FLAGS_NONE, 300, NULL, NULL
    );
    if (r) { g_variant_unref(r); return 1; }
    return 0;
}

void tomoyo_kga_unblock_global(void *hk) {
    kga_ctx_t *k = (kga_ctx_t *)hk;
    if (!k || !k->bus) return;
    GVariant *r = g_dbus_connection_call_sync(k->bus, "org.kde.kglobalaccel", "/kglobalaccel", "org.kde.KGlobalAccel", "blockGlobalShortcuts", g_variant_new("(b)", FALSE), NULL, G_DBUS_CALL_FLAGS_NONE, 200, NULL, NULL);
    if (r) g_variant_unref(r);
}

void tomoyo_kga_purge_all(void *hk) {
    kga_ctx_t *k = (kga_ctx_t *)hk;
    if (!k || !k->bus) return;
    GVariantBuilder q; g_variant_builder_init(&q, G_VARIANT_TYPE("as"));
    g_variant_builder_add(&q, "s", "tomoyo");
    for (int i = 0; i < 3; i++) g_variant_builder_add(&q, "s", "");
    GVariant *res = g_dbus_connection_call_sync(k->bus, "org.kde.kglobalaccel", "/kglobalaccel", "org.kde.KGlobalAccel", "allActionsForComponent", g_variant_new("(as)", &q), G_VARIANT_TYPE("(aas)"), G_DBUS_CALL_FLAGS_NONE, 300, NULL, NULL);
    if (!res) return;
    GVariantIter *outer = NULL, *inner = NULL;
    g_variant_get(res, "(aas)", &outer);
    while (g_variant_iter_next(outer, "as", &inner)) {
        const gchar *parts[4] = {0}; int idx = 0; const gchar *s = NULL;
        while (idx < 4 && g_variant_iter_next(inner, "&s", &s)) parts[idx++] = s;
        if (idx >= 2 && parts[0] && strcmp(parts[0], "tomoyo") == 0 && parts[1] && parts[1][0]) {
            GVariantBuilder ia; g_variant_builder_init(&ia, G_VARIANT_TYPE("as"));
            for (int i = 0; i < idx; i++) g_variant_builder_add(&ia, "s", parts[i]);
            GVariant *ri = g_dbus_connection_call_sync(k->bus, "org.kde.kglobalaccel", "/kglobalaccel", "org.kde.KGlobalAccel", "setInactive", g_variant_new("(as)", &ia), NULL, G_DBUS_CALL_FLAGS_NONE, 150, NULL, NULL);
            if (ri) g_variant_unref(ri);
            GVariant *ru = g_dbus_connection_call_sync(k->bus, "org.kde.kglobalaccel", "/kglobalaccel", "org.kde.KGlobalAccel", "unregister", g_variant_new("(ss)", "tomoyo", parts[1]), G_VARIANT_TYPE("(b)"), G_DBUS_CALL_FLAGS_NONE, 150, NULL, NULL);
            if (ru) g_variant_unref(ru);
        }
        g_variant_iter_free(inner);
    }
    g_variant_iter_free(outer); g_variant_unref(res);
}

int tomoyo_kga_register(void *hk, const char *act_id, const char *friendly, int qt_key, int allow_override, char *owner_out, size_t olen) {
    if (owner_out && olen > 0) owner_out[0] = '\0';
    kga_ctx_t *k = (kga_ctx_t *)hk;
    if (!k || !k->bus) return -1;
    char oc[128], oa[128], oapp[128], ofr[128];
    int qrc = kga_query_action(k->bus, qt_key, oc, sizeof(oc), oa, sizeof(oa), oapp, sizeof(oapp), ofr, sizeof(ofr));
    if (qrc < 0) return -1;
    int stolen = 0;
    if (qrc == 1 && strcmp(oc, "tomoyo") == 0 && oa[0] && strcmp(oa, act_id) != 0) {
        GVariant *ru = g_dbus_connection_call_sync(k->bus, "org.kde.kglobalaccel", "/kglobalaccel", "org.kde.KGlobalAccel", "unregister", g_variant_new("(ss)", "tomoyo", oa), G_VARIANT_TYPE("(b)"), G_DBUS_CALL_FLAGS_NONE, 200, NULL, NULL);
        if (ru) g_variant_unref(ru);
    } else if (qrc == 1 && strcmp(oc, "tomoyo") != 0) {
        if (owner_out && olen > 0) snprintf(owner_out, olen, "%s (%s)", oapp[0] ? oapp : oc, oc);
        if (!allow_override) return 0;
        stolen = kga_strip_foreign_key(k->bus, oc, oa, oapp, ofr, qt_key);
    }
    const gchar *aid[5] = { "tomoyo", act_id, "Tomoyo", friendly, NULL };
    GVariantBuilder b1; g_variant_builder_init(&b1, G_VARIANT_TYPE("as"));
    for (int i = 0; i < 4; i++) g_variant_builder_add(&b1, "s", aid[i]);
    GVariant *r1 = g_dbus_connection_call_sync(k->bus, "org.kde.kglobalaccel", "/kglobalaccel", "org.kde.KGlobalAccel", "doRegister", g_variant_new("(as)", &b1), NULL, G_DBUS_CALL_FLAGS_NONE, 250, NULL, NULL);
    if (r1) g_variant_unref(r1);
    GVariantBuilder b2, b3; g_variant_builder_init(&b2, G_VARIANT_TYPE("as")); g_variant_builder_init(&b3, G_VARIANT_TYPE("ai"));
    for (int i = 0; i < 4; i++) g_variant_builder_add(&b2, "s", aid[i]);
    g_variant_builder_add(&b3, "i", qt_key);
    GVariant *r2 = g_dbus_connection_call_sync(k->bus, "org.kde.kglobalaccel", "/kglobalaccel", "org.kde.KGlobalAccel", "setShortcut", g_variant_new("(asaiu)", &b2, &b3, 6u), G_VARIANT_TYPE("(ai)"), G_DBUS_CALL_FLAGS_NONE, 250, NULL, NULL);
    if (r2) g_variant_unref(r2);
    char vc[128], va[128], vapp[128], vfr[128];
    if (kga_query_action(k->bus, qt_key, vc, sizeof(vc), va, sizeof(va), vapp, sizeof(vapp), vfr, sizeof(vfr)) == 1
        && strcmp(vc, "tomoyo") == 0 && strcmp(va, act_id) == 0) {
        return stolen ? 2 : 1;
    }
    if (vc[0] && owner_out && olen > 0) snprintf(owner_out, olen, "%s (%s)", vapp[0] ? vapp : vc, vc);
    return 0;
}

void tomoyo_kga_unregister(void *hk, const char *act_id) {
    kga_ctx_t *k = (kga_ctx_t *)hk;
    if (!k || !k->bus || !act_id) return;
    GVariant *r = g_dbus_connection_call_sync(k->bus, "org.kde.kglobalaccel", "/kglobalaccel", "org.kde.KGlobalAccel", "unregister", g_variant_new("(ss)", "tomoyo", act_id), G_VARIANT_TYPE("(b)"), G_DBUS_CALL_FLAGS_NONE, 200, NULL, NULL);
    if (r) g_variant_unref(r);
}

void tomoyo_kga_destroy(void *hk) {
    kga_ctx_t *k = (kga_ctx_t *)hk;
    if (!k) return;
    if (k->bus && k->sub_id) g_dbus_connection_signal_unsubscribe(k->bus, k->sub_id);
    if (k->bus) g_object_unref(k->bus);
    free(k);
}
