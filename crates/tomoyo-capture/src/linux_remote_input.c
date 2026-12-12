#define _GNU_SOURCE
#include <gio/gio.h>
#include <gio/gunixfdlist.h>
#include <X11/Xlib.h>
#include <X11/extensions/XTest.h>
#include <X11/keysym.h>
#include <pthread.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

/* Negative results from portal_start are distinct from owned PipeWire fds.
   Keep these in sync with SourceError::from_portal in linux_portal.rs. */
enum { PORTAL_CANCELLED = -2, PORTAL_INCOMPLETE = -3, PORTAL_TIMEOUT = -4 };
typedef struct { GMainLoop *loop; const char *path; uint32_t code; GVariant *results; } portal_wait_t;

static pthread_mutex_t g_rd_mu = PTHREAD_MUTEX_INITIALIZER;
static unsigned int g_portal_seq = 0;
static GDBusConnection *g_portal_bus = NULL;
static char *g_rd_sess = NULL;
static char *g_sc_sess = NULL;
static uint32_t g_rd_stream = 0;

static GDBusConnection *portal_bus(void) {
    pthread_mutex_lock(&g_rd_mu);
    if (!g_portal_bus) g_portal_bus = g_bus_get_sync(G_BUS_TYPE_SESSION, NULL, NULL);
    GDBusConnection *bus = g_portal_bus;
    pthread_mutex_unlock(&g_rd_mu);
    return bus;
}

static gboolean on_portal_timeout(gpointer ud) {
    g_main_loop_quit(ud);
    return G_SOURCE_CONTINUE; /* removed by portal_step after the loop */
}

static void on_portal_resp(
    GDBusConnection *c, const gchar *s, const gchar *p, const gchar *i,
    const gchar *sig, GVariant *params, gpointer ud
) {
    (void)c; (void)s; (void)i; (void)sig;
    portal_wait_t *w = (portal_wait_t *)ud;
    if (!p || !w->path || strcmp(p, w->path) != 0) return;
    guint32 rc = 2;
    GVariant *dict = NULL;
    g_variant_get(params, "(u@a{sv})", &rc, &dict);
    w->code = rc;
    if (w->results) g_variant_unref(w->results);
    w->results = dict;
    if (w->loop && g_main_loop_is_running(w->loop)) g_main_loop_quit(w->loop);
}

static int portal_step(
    GDBusConnection *bus, const char *iface, const char *method, GVariant *args,
    int timeout_ms, GVariant **out_dict, char **out_err
) {
    portal_wait_t pw = { .loop = g_main_loop_new(NULL, FALSE) };
    guint sub = g_dbus_connection_signal_subscribe(
        bus, "org.freedesktop.portal.Desktop", "org.freedesktop.portal.Request", "Response",
        NULL, NULL, G_DBUS_SIGNAL_FLAGS_NONE, on_portal_resp, &pw, NULL);
    GError *err = NULL;
    GVariant *reply = g_dbus_connection_call_sync(
        bus, "org.freedesktop.portal.Desktop", "/org/freedesktop/portal/desktop",
        iface, method, args, G_VARIANT_TYPE("(o)"), G_DBUS_CALL_FLAGS_NONE, 4000, NULL, &err);
    if (!reply) {
        g_dbus_connection_signal_unsubscribe(bus, sub);
        g_main_loop_unref(pw.loop);
        int status = -1;
        if (g_error_matches(err, G_IO_ERROR, G_IO_ERROR_TIMED_OUT) ||
            g_error_matches(err, G_DBUS_ERROR, G_DBUS_ERROR_TIMED_OUT) ||
            g_error_matches(err, G_DBUS_ERROR, G_DBUS_ERROR_TIMEOUT))
            status = PORTAL_TIMEOUT;
        else if (g_error_matches(err, G_DBUS_ERROR, G_DBUS_ERROR_NO_REPLY))
            status = PORTAL_INCOMPLETE;
        else if (out_err) *out_err = strdup(err ? err->message : "Portal call failed");
        g_clear_error(&err);
        return status;
    }
    /* Subscribe before the call. Dispatch only the returned request path. */
    g_variant_get(reply, "(&o)", &pw.path);
    guint tid = g_timeout_add((guint)timeout_ms, on_portal_timeout, pw.loop);
    g_main_loop_run(pw.loop);
    g_source_remove(tid);
    g_dbus_connection_signal_unsubscribe(bus, sub);
    g_main_loop_unref(pw.loop);
    if (!pw.results) {
        g_dbus_connection_call(bus, "org.freedesktop.portal.Desktop", pw.path,
            "org.freedesktop.portal.Request", "Close", NULL, NULL, G_DBUS_CALL_FLAGS_NONE,
            400, NULL, NULL, NULL);
        g_variant_unref(reply);
        return PORTAL_TIMEOUT;
    }
    g_variant_unref(reply);
    if (pw.code != 0) {
        g_variant_unref(pw.results);
        /* Response 2 also occurs if the backend disappears during selection. */
        return pw.code == 1 ? PORTAL_CANCELLED : PORTAL_INCOMPLETE;
    }
    *out_dict = pw.results;
    return 0;
}

static void portal_close_session_path(GDBusConnection *bus, const char *sess) {
    if (!bus || !sess) return;
    GVariant *r = g_dbus_connection_call_sync(
        bus, "org.freedesktop.portal.Desktop", sess,
        "org.freedesktop.portal.Session", "Close",
        NULL, NULL, G_DBUS_CALL_FLAGS_NONE, 400, NULL, NULL);
    if (r) g_variant_unref(r);
}

void tomoyo_cap_portal_rd_close(void) {
    pthread_mutex_lock(&g_rd_mu);
    GDBusConnection *bus = g_portal_bus;
    char *sess = g_rd_sess;
    g_rd_sess = NULL;
    g_rd_stream = 0;
    pthread_mutex_unlock(&g_rd_mu);
    portal_close_session_path(bus, sess);
    free(sess);
}

static int portal_open_pw_remote(GDBusConnection *bus, const char *sess, char **out_err) {
    GVariantBuilder b5; g_variant_builder_init(&b5, G_VARIANT_TYPE("a{sv}"));
    GUnixFDList *fd_list = NULL; GError *err = NULL;
    GVariant *r5 = g_dbus_connection_call_with_unix_fd_list_sync(
        bus, "org.freedesktop.portal.Desktop", "/org/freedesktop/portal/desktop",
        "org.freedesktop.portal.ScreenCast", "OpenPipeWireRemote",
        g_variant_new("(oa{sv})", sess, &b5), G_VARIANT_TYPE("(h)"),
        G_DBUS_CALL_FLAGS_NONE, 4000, NULL, &fd_list, NULL, &err);
    if (!r5) {
        if (out_err) *out_err = strdup(err ? err->message : "OpenPipeWireRemote 失败");
        if (err) g_error_free(err);
        return -1;
    }
    gint32 idx = 0; g_variant_get(r5, "(h)", &idx); g_variant_unref(r5);
    int fd = fd_list ? g_unix_fd_list_get(fd_list, idx, &err) : -1;
    if (fd_list) g_object_unref(fd_list);
    if (fd < 0 && out_err) *out_err = strdup(err ? err->message : "获取 PipeWire FD 失败");
    if (err) g_error_free(err);
    return fd;
}

void tomoyo_cap_portal_close_session(void) {
    portal_close_session_path(g_portal_bus, g_sc_sess);
    g_clear_pointer(&g_sc_sess, free);
}

/* Matches linux_portal.rs. Both Start replies use a(ua{sv}) for streams.
   Keep the compositor origin separate from the video dimensions. */
typedef struct {
    uint32_t node, source_type;
    int32_t x, y, w, h;
} portal_stream_t;

int tomoyo_cap_portal_start(
    int remote, int cursor_mode, const char *restore_tok, portal_stream_t *out, char **out_tok, char **out_err
) {
    const char *iface = remote ? "org.freedesktop.portal.RemoteDesktop" : "org.freedesktop.portal.ScreenCast";
    if (remote) tomoyo_cap_portal_rd_close();
    else tomoyo_cap_portal_close_session();
    GDBusConnection *bus = portal_bus();
    if (!bus) { if (out_err) *out_err = strdup("无法连接 Session D-Bus"); return -1; }
    int pid = (int)getpid();
    unsigned int seq = __atomic_add_fetch(&g_portal_seq, 1u, __ATOMIC_RELAXED);
    char r1[48], s1[48], r2[48], r3[48], r4[48];
    snprintf(r1, sizeof(r1), "trd1_%d_%u", pid, seq); snprintf(s1, sizeof(s1), "trds_%d_%u", pid, seq);
    snprintf(r2, sizeof(r2), "trd2_%d_%u", pid, seq); snprintf(r3, sizeof(r3), "trd3_%d_%u", pid, seq);
    snprintf(r4, sizeof(r4), "trd4_%d_%u", pid, seq);

    GVariantBuilder b1; g_variant_builder_init(&b1, G_VARIANT_TYPE("a{sv}"));
    g_variant_builder_add(&b1, "{sv}", "handle_token", g_variant_new_string(r1));
    g_variant_builder_add(&b1, "{sv}", "session_handle_token", g_variant_new_string(s1));
    GVariant *d1 = NULL;
    int status = portal_step(bus, iface, "CreateSession",
                g_variant_new("(a{sv})", &b1), 5000, &d1, out_err);
    if (status != 0) return status;
    const gchar *sp = NULL;
    if (d1) g_variant_lookup(d1, "session_handle", "&s", &sp);
    char *sess = sp ? strdup(sp) : NULL;
    if (d1) g_variant_unref(d1);
    if (!sess) { if (out_err) *out_err = strdup("共享会话创建失败"); return -1; }

    // Persistence belongs to SelectDevices for RemoteDesktop, SelectSources otherwise.
    if (remote) {
        GVariantBuilder b2; g_variant_builder_init(&b2, G_VARIANT_TYPE("a{sv}"));
        g_variant_builder_add(&b2, "{sv}", "handle_token", g_variant_new_string(r2));
        g_variant_builder_add(&b2, "{sv}", "types", g_variant_new_uint32(3u));
        g_variant_builder_add(&b2, "{sv}", "persist_mode", g_variant_new_uint32(2u));
        if (restore_tok && restore_tok[0]) g_variant_builder_add(&b2, "{sv}", "restore_token", g_variant_new_string(restore_tok));
        GVariant *d2 = NULL;
        status = portal_step(bus, "org.freedesktop.portal.RemoteDesktop", "SelectDevices",
                    g_variant_new("(oa{sv})", sess, &b2), 5000, &d2, out_err);
        if (status != 0) goto fail;
        if (d2) g_variant_unref(d2);
    }

    GVariantBuilder b3; g_variant_builder_init(&b3, G_VARIANT_TYPE("a{sv}"));
    g_variant_builder_add(&b3, "{sv}", "handle_token", g_variant_new_string(r3));
    g_variant_builder_add(&b3, "{sv}", "types", g_variant_new_uint32(1u));
    g_variant_builder_add(&b3, "{sv}", "multiple", g_variant_new_boolean(FALSE));
    g_variant_builder_add(&b3, "{sv}", "cursor_mode", g_variant_new_uint32(cursor_mode ? 2u : 1u));
    if (!remote) {
        g_variant_builder_add(&b3, "{sv}", "persist_mode", g_variant_new_uint32(2u));
        if (restore_tok && restore_tok[0]) g_variant_builder_add(&b3, "{sv}", "restore_token", g_variant_new_string(restore_tok));
    }
    GVariant *d3 = NULL;
    status = portal_step(bus, "org.freedesktop.portal.ScreenCast", "SelectSources",
                g_variant_new("(oa{sv})", sess, &b3), 5000, &d3, out_err);
    if (status != 0) goto fail;
    if (d3) g_variant_unref(d3);

    GVariantBuilder b4; g_variant_builder_init(&b4, G_VARIANT_TYPE("a{sv}"));
    g_variant_builder_add(&b4, "{sv}", "handle_token", g_variant_new_string(r4));
    GVariant *d4 = NULL;
    status = portal_step(bus, iface, "Start",
                g_variant_new("(osa{sv})", sess, "", &b4), 120000, &d4, out_err);
    if (status != 0) goto fail;
    uint32_t devs = 0;
    if (d4) {
        g_variant_lookup(d4, "devices", "u", &devs);
        const gchar *rtok = NULL;
        if (g_variant_lookup(d4, "restore_token", "&s", &rtok) && rtok && out_tok) *out_tok = strdup(rtok);
        GVariant *streams = g_variant_lookup_value(d4, "streams", G_VARIANT_TYPE("a(ua{sv})"));
        if (streams && g_variant_n_children(streams) > 0) {
            GVariant *props = NULL;
            g_variant_get_child(streams, 0, "(u@a{sv})", &out->node, &props);
            if (props) {
                g_variant_lookup(props, "source_type", "u", &out->source_type);
                g_variant_lookup(props, "position", "(ii)", &out->x, &out->y);
                g_variant_lookup(props, "size", "(ii)", &out->w, &out->h);
                g_variant_unref(props);
            }
        }
        if (streams) g_variant_unref(streams);
        g_variant_unref(d4);
    }
    if (!out->node) { if (out_err) *out_err = strdup("未返回视频流"); goto fail; }
    if (remote && !(devs & 2u)) { if (out_err) *out_err = strdup("未授予指针控制权限"); goto fail; }
    int fd = portal_open_pw_remote(bus, sess, out_err);
    if (fd < 0) goto fail;
    if (remote) {
        pthread_mutex_lock(&g_rd_mu);
        g_rd_sess = sess;
        g_rd_stream = out->node;
        pthread_mutex_unlock(&g_rd_mu);
    } else {
        g_sc_sess = sess;
    }
    return fd;
fail:
    portal_close_session_path(bus, sess);
    free(sess);
    return status < 0 ? status : -1;
}

static int rd_call(GDBusConnection *bus, const char *method, GVariant *params) {
    if (!bus) { if (params) g_variant_unref(params); return 0; }
    GError *err = NULL;
    GVariant *r = g_dbus_connection_call_sync(
        bus, "org.freedesktop.portal.Desktop", "/org/freedesktop/portal/desktop",
        "org.freedesktop.portal.RemoteDesktop", method, params, NULL,
        G_DBUS_CALL_FLAGS_NONE, 300, NULL, &err);
    if (!r) {
        g_warning("RemoteDesktop %s failed: %s", method, err ? err->message : "no reply");
        g_clear_error(&err);
        return 0;
    }
    g_variant_unref(r);
    return 1;
}

static GVariant *empty_opts(void) {
    GVariantBuilder b; g_variant_builder_init(&b, G_VARIANT_TYPE("a{sv}"));
    return g_variant_builder_end(&b);
}

int tomoyo_cap_rd_scroll_wheel(double x, double y, int horiz, int steps, int shift_mode) {
    char sess[256];
    uint32_t stream = 0;
    GDBusConnection *bus = NULL;
    pthread_mutex_lock(&g_rd_mu);
    if (g_portal_bus && g_rd_sess && g_rd_stream != 0 && strlen(g_rd_sess) < sizeof(sess)) {
        bus = g_portal_bus; strcpy(sess, g_rd_sess); stream = g_rd_stream;
    }
    pthread_mutex_unlock(&g_rd_mu);
    if (!bus || stream == 0) return 0;

    if (!rd_call(bus, "NotifyPointerMotionAbsolute",
        g_variant_new("(o@a{sv}udd)", sess, empty_opts(), stream, x, y))) return 0;
    usleep(16000);
    int n = steps < 1 ? 1 : (steps > 4 ? 4 : steps);
    if (!horiz || !shift_mode)
        return rd_call(bus, "NotifyPointerAxisDiscrete",
            g_variant_new("(o@a{sv}ui)", sess, empty_opts(), horiz ? 1u : 0u, n));

    int ok = rd_call(bus, "NotifyKeyboardKeycode", g_variant_new("(o@a{sv}iu)", sess, empty_opts(), 42, 1u));
    for (int i = 0; ok && i < n; i++) {
        ok = rd_call(bus, "NotifyPointerAxisDiscrete", g_variant_new("(o@a{sv}ui)", sess, empty_opts(), 0u, 1));
        if (i + 1 < n) usleep(14000);
    }
    usleep(8000);
    /* Always release Shift, including after a timeout or failed scroll. */
    return rd_call(bus, "NotifyKeyboardKeycode", g_variant_new("(o@a{sv}iu)", sess, empty_opts(), 42, 0u)) && ok;
}

int tomoyo_cap_rd_scroll_key(int horiz) {
    char sess[256];
    GDBusConnection *bus = NULL;
    pthread_mutex_lock(&g_rd_mu);
    if (g_portal_bus && g_rd_sess && strlen(g_rd_sess) < sizeof(sess)) {
        bus = g_portal_bus; strcpy(sess, g_rd_sess);
    }
    pthread_mutex_unlock(&g_rd_mu);
    if (!bus) return 0;

    int kc = horiz ? 106 : 108; /* KEY_RIGHT : KEY_DOWN */
    for (int i = 0; i < 4; i++) {
        int down = rd_call(bus, "NotifyKeyboardKeycode", g_variant_new("(o@a{sv}iu)", sess, empty_opts(), kc, 1u));
        if (!rd_call(bus, "NotifyKeyboardKeycode", g_variant_new("(o@a{sv}iu)", sess, empty_opts(), kc, 0u)) || !down) return 0;
        if (i < 3) usleep(12000);
    }
    return 1;
}

int tomoyo_cap_x11_cursor_pos(int *ox, int *oy) {
    Display *dpy = XOpenDisplay(NULL);
    if (!dpy) return 0;
    Window rw = None, cw = None;
    int rx = 0, ry = 0, wx = 0, wy = 0; unsigned int mask = 0;
    Bool ok = XQueryPointer(dpy, DefaultRootWindow(dpy), &rw, &cw, &rx, &ry, &wx, &wy, &mask);
    XCloseDisplay(dpy);
    if (ok && ox && oy) { *ox = rx; *oy = ry; }
    return ok ? 1 : 0;
}

int tomoyo_cap_x11_scroll_wheel(int x, int y, int horiz, int steps, int shift_mode) {
    Display *dpy = XOpenDisplay(NULL);
    if (!dpy) return 0;
    XWarpPointer(dpy, None, DefaultRootWindow(dpy), 0, 0, 0, 0, x, y);
    XFlush(dpy);
    usleep(16000);
    int n = steps < 1 ? 1 : (steps > 4 ? 4 : steps);
    KeyCode sk = (horiz && shift_mode) ? XKeysymToKeycode(dpy, XK_Shift_L) : 0;
    if (sk) XTestFakeKeyEvent(dpy, sk, True, CurrentTime);
    unsigned int btn = (horiz && !shift_mode) ? 7u : 5u;
    for (int i = 0; i < n; i++) {
        XTestFakeButtonEvent(dpy, btn, True, CurrentTime);
        XTestFakeButtonEvent(dpy, btn, False, CurrentTime);
        XFlush(dpy);
        if (i + 1 < n) usleep(14000);
    }
    if (sk) { usleep(8000); XTestFakeKeyEvent(dpy, sk, False, CurrentTime); XFlush(dpy); }
    XCloseDisplay(dpy);
    return 1;
}

int tomoyo_cap_x11_scroll_key(int horiz) {
    Display *dpy = XOpenDisplay(NULL);
    if (!dpy) return 0;
    KeyCode kc = XKeysymToKeycode(dpy, horiz ? XK_Right : XK_Down);
    if (kc) {
        for (int i = 0; i < 4; i++) {
            XTestFakeKeyEvent(dpy, kc, True, CurrentTime);
            XTestFakeKeyEvent(dpy, kc, False, CurrentTime);
            XFlush(dpy);
            if (i < 3) usleep(12000);
        }
    }
    XCloseDisplay(dpy);
    return kc ? 1 : 0;
}
