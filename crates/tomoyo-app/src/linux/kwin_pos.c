#include <gdk/gdkwayland.h>
#include <gio/gio.h>
#include <gtk/gtk.h>
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

typedef void (*tomoyo_pos_report_cb)(void *ctx, int x, int y, int w, int h);

typedef struct {
    GDBusConnection *bus;
    guint reg_id;
    char script_path[512];
    tomoyo_pos_report_cb cb;
    void *ctx;
} kwin_pos_t;

static const char *KWIN_OBJ_PATH = "/dev/tomoyo/WindowPos";
static const char *KWIN_IFACE = "dev.tomoyo.WindowPos";
static const char *KWIN_SCRIPT_NAME = "tomoyo_pos_bridge";
static const char *INTROSPECT_XML =
    "<node>"
    "  <interface name='dev.tomoyo.WindowPos'>"
    "    <method name='Report'>"
    "      <arg type='s' name='payload' direction='in'/>"
    "    </method>"
    "  </interface>"
    "</node>";

static pthread_mutex_t g_fg_mu = PTHREAD_MUTEX_INITIALIZER;
static int g_fg_known = 0, g_fg_fullscreen = 0, g_fg_w = 0, g_fg_h = 0, g_pointer_zone = 0;
static char g_fg_app[128] = {0}, g_fg_title[160] = {0};

typedef void (*tomoyo_zone_timer_cb)(void *ctx, int zone);
static guint g_zone_timer_id = 0;
static tomoyo_zone_timer_cb g_zone_timer_cb = NULL;
static void *g_zone_timer_ctx = NULL;
static int g_zone_timer_val = 0;

static gboolean on_zone_timer_fire(gpointer ud) {
    (void)ud;
    g_zone_timer_id = 0;
    tomoyo_zone_timer_cb cb = g_zone_timer_cb;
    void *ctx = g_zone_timer_ctx;
    int val = g_zone_timer_val;
    if (cb) cb(ctx, val);
    return G_SOURCE_REMOVE;
}

void tomoyo_kwin_zone_timer_cancel(void) {
    if (g_zone_timer_id) {
        g_source_remove(g_zone_timer_id);
        g_zone_timer_id = 0;
    }
}

void tomoyo_kwin_zone_timer_arm(unsigned int delay_ms, int zone, tomoyo_zone_timer_cb cb, void *ctx) {
    tomoyo_kwin_zone_timer_cancel();
    g_zone_timer_cb = cb;
    g_zone_timer_ctx = ctx;
    g_zone_timer_val = zone;
    g_zone_timer_id = g_timeout_add(delay_ms, on_zone_timer_fire, NULL);
}

static void on_dbus_call(
    GDBusConnection *c, const gchar *sender, const gchar *path, const gchar *iface,
    const gchar *method, GVariant *params, GDBusMethodInvocation *inv, gpointer ud
) {
    (void)c; (void)sender; (void)path; (void)iface;
    kwin_pos_t *kp = (kwin_pos_t *)ud;
    if (kp && strcmp(method, "Report") == 0) {
        const gchar *payload = NULL;
        g_variant_get(params, "(&s)", &payload);
        if (payload && (!strncmp(payload, "fg:", 3) || !strncmp(payload, "fu:", 3))) {
            int fg_fs = 0, fg_w = 0, fg_h = 0, consumed = 0;
            const char *rest = payload + 3;
            if (sscanf(rest, "%d:%d:%d:%n", &fg_fs, &fg_w, &fg_h, &consumed) == 3 && consumed > 0) {
                rest += consumed;
            } else {
                fg_fs = (payload[3] == '1') ? 1 : 0;
                rest = (payload[4] == ':') ? payload + 5 : "";
            }
            const char *tab = strchr(rest, '\t');
            pthread_mutex_lock(&g_fg_mu);
            g_fg_known = 1; g_fg_fullscreen = fg_fs ? 1 : 0;
            g_fg_w = fg_w; g_fg_h = fg_h; g_pointer_zone = 0;
            if (tab) {
                size_t al = (size_t)(tab - rest);
                if (al >= sizeof(g_fg_app)) al = sizeof(g_fg_app) - 1;
                memcpy(g_fg_app, rest, al); g_fg_app[al] = '\0';
                snprintf(g_fg_title, sizeof(g_fg_title), "%s", tab + 1);
            } else {
                snprintf(g_fg_app, sizeof(g_fg_app), "%s", rest);
                g_fg_title[0] = '\0';
            }
            pthread_mutex_unlock(&g_fg_mu);
            // A caption update may change lobby/session classification, but is
            // not a new activation and must not discard a manual host switch.
            if (kp->cb) kp->cb(kp->ctx, (-2147483647 - 1), fg_fs, payload[1] == 'u', 0);
        } else if (payload && strncmp(payload, "zone:", 5) == 0) {
            int z = atoi(payload + 5);
            pthread_mutex_lock(&g_fg_mu); g_pointer_zone = z; pthread_mutex_unlock(&g_fg_mu);
            if (kp->cb) kp->cb(kp->ctx, (-2147483647 - 1) + 1, z, 0, 0);
        } else if (payload && kp->cb) {
            int x = 0, y = 0, w = 0, h = 0;
            if (sscanf(payload, "%d,%d,%d,%d", &x, &y, &w, &h) == 4) {
                kp->cb(kp->ctx, x, y, w, h);
            }
        }
    }
    g_dbus_method_invocation_return_value(inv, NULL);
}

static const GDBusInterfaceVTable KWIN_VTABLE = { on_dbus_call, NULL, NULL, {0} };
static int g_script_epoch = 0;

static void unload_kwin_script(GDBusConnection *bus) {
    GVariant *r = g_dbus_connection_call_sync(
        bus, "org.kde.KWin", "/Scripting", "org.kde.kwin.Scripting",
        "unloadScript", g_variant_new("(s)", KWIN_SCRIPT_NAME),
        G_VARIANT_TYPE("(b)"), G_DBUS_CALL_FLAGS_NONE, 250, NULL, NULL);
    if (r) g_variant_unref(r);
}

static int load_and_run_kwin_script(kwin_pos_t *kp, int has_pos, int init_x, int init_y) {
    if (!kp || !kp->bus || !kp->script_path[0]) return 0;
    const gchar *uname = g_dbus_connection_get_unique_name(kp->bus);
    if (!uname || !uname[0]) return 0;

    char xs[32], ys[32];
    if (has_pos) {
        snprintf(xs, sizeof(xs), "%d", init_x);
        snprintf(ys, sizeof(ys), "%d", init_y);
    } else {
        snprintf(xs, sizeof(xs), "null");
        snprintf(ys, sizeof(ys), "null");
    }

    FILE *f = fopen(kp->script_path, "w");
    if (!f) return 0;
    int epoch = ++g_script_epoch;
    fprintf(f,
        "var BUS = \"%s\";\n"
        "var OBJ_PATH = \"%s\", IFACE = \"%s\";\n"
        "var EPOCH = %d;\n"
        "var targetX = %s, targetY = %s;\n"
        "function isTomoyoApp(w) {\n"
        "  if (!w || w.modal || w.popupWindow || w.dock || w.desktopWindow || w.transient) return false;\n"
        "  var rc = String(w.resourceClass || \"\").toLowerCase();\n"
        "  var rn = String(w.resourceName || \"\").toLowerCase();\n"
        "  var df = String(w.desktopFileName || \"\").toLowerCase();\n"
        "  return rc === \"tomoyo\" || rn === \"tomoyo\" || df === \"tomoyo\";\n"
        "}\n"
        "function isTomoyo(w) {\n"
        "  return isTomoyoApp(w) && String(w.caption || \"\") === \"Tomoyo\";\n"
        "}\n"
        "function isSuperPanel(w) {\n"
        "  return isTomoyoApp(w) && String(w.caption || \"\") === \"Tomoyo Super Panel\";\n"
        "}\n"
        "function placeSuperPanel(w) {\n"
        "  w.keepAbove = true; w.skipTaskbar = true; w.skipPager = true;\n"
        "  var spApplying = false;\n"
        "  function clampOrPlace() {\n"
        "    if (spApplying) return;\n"
        "    var g = w.frameGeometry;\n"
        "    if (!g || g.width <= 0 || g.height <= 0) return;\n"
        "    var ca = workspace.clientArea(KWin.PlacementArea, workspace.activeScreen, workspace.currentDesktop);\n"
        "    if (!ca || ca.width <= 0) return;\n"
        "    var gw = g.width, gh = g.height;\n"
        "    var sx = Math.round(g.x), sy = Math.round(g.y);\n"
        "    var first = !w._tomoyoSpPlaced;\n"
        "    if (first) {\n"
        "      var cp = workspace.cursorPos;\n"
        "      if (!cp) return;\n"
        "      sx = Math.round(cp.x + 10); sy = Math.round(cp.y + 10);\n"
        "      if (sx + gw > ca.x + ca.width - 8) sx = Math.round(cp.x - gw - 10);\n"
        "      if (sy + gh > ca.y + ca.height - 8) sy = Math.round(cp.y - gh - 10);\n"
        "      w._tomoyoSpPlaced = true;\n"
        "    } else {\n"
        "      if (sx + gw > ca.x + ca.width - 8) sx = Math.round(ca.x + ca.width - gw - 8);\n"
        "      if (sy + gh > ca.y + ca.height - 8) sy = Math.round(ca.y + ca.height - gh - 8);\n"
        "    }\n"
        "    if (sx < ca.x + 8) sx = ca.x + 8;\n"
        "    if (sy < ca.y + 8) sy = ca.y + 8;\n"
        "    spApplying = true;\n"
        "    try {\n"
        "      if (first || Math.abs(g.x - sx) > 1 || Math.abs(g.y - sy) > 1) {\n"
        "        w.frameGeometry = Object.assign({}, g, { x: sx, y: sy, width: gw, height: gh });\n"
        "      }\n"
        "      if (first) workspace.activeWindow = w;\n"
        "    } finally { spApplying = false; }\n"
        "  }\n"
        "  if (!w._tomoyoSpHooked) {\n"
        "    w._tomoyoSpHooked = true;\n"
        "    w.frameGeometryChanged.connect(clampOrPlace);\n"
        "  }\n"
        "  workspace.activeWindow = w;\n"
        "  clampOrPlace();\n"
        "}\n"
        "function applyPos(w) {\n"
        "  var g = w.frameGeometry;\n"
        "  if (!g || g.width <= 0 || g.height <= 0) return false;\n"
        "  var gw = g.width, gh = g.height;\n"
        "  var cx, cy;\n"
        "  if (targetX !== null && targetY !== null) {\n"
        "    var vs = workspace.virtualScreenGeometry;\n"
        "    cx = Math.round(targetX); cy = Math.round(targetY);\n"
        "    if (vs && vs.width > gw) {\n"
        "      if (cx < vs.x) cx = vs.x;\n"
        "      if (cx > vs.x + vs.width - gw) cx = Math.round(vs.x + vs.width - gw);\n"
        "    }\n"
        "    if (vs && vs.height > gh) {\n"
        "      if (cy < vs.y) cy = vs.y;\n"
        "      if (cy > vs.y + vs.height - gh) cy = Math.round(vs.y + vs.height - gh);\n"
        "    }\n"
        "  } else {\n"
        "    var ca = workspace.clientArea(KWin.PlacementArea, workspace.activeScreen, workspace.currentDesktop);\n"
        "    if (!ca || ca.width <= 0) return false;\n"
        "    cx = Math.round(ca.x + (ca.width - gw) / 2);\n"
        "    cy = Math.round(ca.y + Math.max(40, Math.round(ca.height / 5)));\n"
        "  }\n"
        "  if (Math.abs(g.x - cx) > 1 || Math.abs(g.y - cy) > 1) {\n"
        "    w.frameGeometry = Object.assign({}, g, { x: cx, y: cy, width: gw, height: gh });\n"
        "  }\n"
        "  return true;\n"
        "}\n"
        "function track(w) {\n"
        "  if (!isTomoyoApp(w)) return;\n"
        "  if (isSuperPanel(w)) { placeSuperPanel(w); return; }\n"
        "  if (!isTomoyo(w)) {\n"
        "    if (!w._tomoyoCapWait) {\n"
        "      w._tomoyoCapWait = true;\n"
        "      w.captionChanged.connect(function() { if (isTomoyo(w) || isSuperPanel(w)) track(w); });\n"
        "    }\n"
        "    return;\n"
        "  }\n"
        "  w.keepAbove = true; w.skipTaskbar = true; w.skipPager = true;\n"
        "  if (w._tomoyoEpoch === EPOCH) return;\n"
        "  w._tomoyoEpoch = EPOCH;\n"
        "  var born = Date.now();\n"
        "  var userInteracting = false;\n"
        "  var applying = false;\n"
        "  function enforce() {\n"
        "    if (applying || userInteracting || w.move || w.resize) return;\n"
        "    applying = true;\n"
        "    try { applyPos(w); } finally { applying = false; }\n"
        "  }\n"
        "  enforce();\n"
        "  w.interactiveMoveResizeStarted.connect(function() {\n"
        "    userInteracting = true;\n"
        "    born = 0;\n"
        "  });\n"
        "  w.frameGeometryChanged.connect(function() {\n"
        "    if (!userInteracting && !w.move && !w.resize && born > 0 && (Date.now() - born) < 400) enforce();\n"
        "  });\n"
        "  w.interactiveMoveResizeFinished.connect(function() {\n"
        "    userInteracting = false;\n"
        "    born = 0;\n"
        "    var g = w.frameGeometry; if (!g) return;\n"
        "    targetX = Math.round(g.x); targetY = Math.round(g.y);\n"
        "    callDBus(BUS, OBJ_PATH, IFACE, \"Report\", \"\" + targetX + \",\" + targetY + \",\" + Math.round(g.width) + \",\" + Math.round(g.height));\n"
        "  });\n"
        "}\n"
        "var fgWin = null, docks = [], lastZone = -1;\n"
        "function refreshDocks() {\n"
        "  docks = [];\n"
        "  workspace.windowList().forEach(function(dw) {\n"
        "    if (dw && dw.dock && !dw.desktopWindow && !dw.minimized && dw.frameGeometry) {\n"
        "      var g = dw.frameGeometry;\n"
        "      if (g.width > 0 && g.height > 0) docks.push({ x: g.x, y: g.y, r: g.x + g.width, b: g.y + g.height });\n"
        "    }\n"
        "  });\n"
        "}\n"
        "function checkCursorZone() {\n"
        "  if (!fgWin || fgWin.fullScreen) { lastZone = -1; return; }\n"
        "  var p = workspace.cursorPos; if (!p) return;\n"
        "  var z = 2;\n"
        "  for (var i = 0; i < docks.length; i++) {\n"
        "    var d = docks[i];\n"
        "    if (p.x >= d.x && p.x < d.r && p.y >= d.y && p.y < d.b) { z = 1; break; }\n"
        "  }\n"
        "  if (z !== 1 && fgWin.frameGeometry) {\n"
        "    var fg = fgWin.frameGeometry, pad = fgWin.fullScreen ? 0 : 32;\n"
        "    if (p.x >= fg.x && p.x < fg.x + fg.width && p.y >= fg.y + pad && p.y < fg.y + fg.height) z = 0;\n"
        "  }\n"
        "  if (z !== lastZone) { lastZone = z; callDBus(BUS, OBJ_PATH, IFACE, \"Report\", \"zone:\" + z); }\n"
        "}\n"
        "function reportFg(w, refresh) {\n"
        "  refreshDocks(); lastZone = -1;\n"
        "  if (!w || w.desktopWindow || w.dock || isTomoyoApp(w)) {\n"
        "    fgWin = null; callDBus(BUS, OBJ_PATH, IFACE, \"Report\", \"fg:0:0:0:\\t\"); return;\n"
        "  }\n"
        "  fgWin = w;\n"
        "  var app = String(w.resourceClass || w.resourceName || w.desktopFileName || \"\").toLowerCase();\n"
        "  var g = w.frameGeometry, gw = g ? Math.round(g.width) : 0, gh = g ? Math.round(g.height) : 0;\n"
        "  var cap = String(w.caption || \"\").replace(/[\\t\\r\\n]+/g, \" \").slice(0, 140);\n"
        "  var fs = w.fullScreen ? \"1\" : \"0\";\n"
        "  callDBus(BUS, OBJ_PATH, IFACE, \"Report\", (refresh ? \"fu:\" : \"fg:\") + fs + \":\" + gw + \":\" + gh + \":\" + app + \"\\t\" + cap);\n"
        "}\n"
        "function watchFg(w) {\n"
        "  if (!w || w._tomoyoFgHooked) return;\n"
        "  w._tomoyoFgHooked = true;\n"
        "  if (w.fullScreenChanged) w.fullScreenChanged.connect(function() { if (workspace.activeWindow === w) reportFg(w, true); });\n"
        "  if (w.captionChanged) w.captionChanged.connect(function() { if (workspace.activeWindow === w) reportFg(w, true); });\n"
        "}\n"
        "workspace.windowActivated.connect(function(w) { watchFg(w); reportFg(w); });\n"
        "if (workspace.cursorPosChanged) workspace.cursorPosChanged.connect(checkCursorZone);\n"
        "workspace.windowAdded.connect(function(w) { refreshDocks(); track(w); });\n"
        "if (workspace.windowRemoved) workspace.windowRemoved.connect(refreshDocks);\n"
        "refreshDocks();\n"
        "if (workspace.activeWindow) { watchFg(workspace.activeWindow); reportFg(workspace.activeWindow); }\n"
        "workspace.windowList().forEach(track);\n",
        uname, KWIN_OBJ_PATH, KWIN_IFACE, epoch, xs, ys);
    fclose(f);
    chmod(kp->script_path, 0600);

    unload_kwin_script(kp->bus);
    GError *err = NULL;
    GVariant *lr = g_dbus_connection_call_sync(
        kp->bus, "org.kde.KWin", "/Scripting", "org.kde.kwin.Scripting",
        "loadScript", g_variant_new("(ss)", kp->script_path, KWIN_SCRIPT_NAME),
        G_VARIANT_TYPE("(i)"), G_DBUS_CALL_FLAGS_NONE, 300, NULL, &err);
    if (!lr) { if (err) g_error_free(err); return 0; }
    gint32 sid = -1;
    g_variant_get(lr, "(i)", &sid);
    g_variant_unref(lr);
    if (sid < 0) return 0;

    char obj[64];
    snprintf(obj, sizeof(obj), "/Scripting/Script%d", (int)sid);
    GVariant *rr = g_dbus_connection_call_sync(
        kp->bus, "org.kde.KWin", obj, "org.kde.kwin.Script",
        "run", NULL, NULL, G_DBUS_CALL_FLAGS_NONE, 300, NULL, NULL);
    if (rr) { g_variant_unref(rr); return 1; }
    return 0;
}

void *tomoyo_kwin_pos_start(int has_pos, int init_x, int init_y, tomoyo_pos_report_cb cb, void *ctx) {
    GdkDisplay *gd = gdk_display_get_default();
    if (!gd || !GDK_IS_WAYLAND_DISPLAY(gd)) return NULL;
    GError *err = NULL;
    GDBusConnection *bus = g_bus_get_sync(G_BUS_TYPE_SESSION, NULL, &err);
    if (!bus) { if (err) g_error_free(err); return NULL; }
    GDBusNodeInfo *node = g_dbus_node_info_new_for_xml(INTROSPECT_XML, NULL);
    if (!node || !node->interfaces || !node->interfaces[0]) {
        if (node) g_dbus_node_info_unref(node);
        g_object_unref(bus);
        return NULL;
    }
    kwin_pos_t *kp = (kwin_pos_t *)calloc(1, sizeof(kwin_pos_t));
    if (!kp) { g_dbus_node_info_unref(node); g_object_unref(bus); return NULL; }
    kp->bus = bus;
    kp->cb = cb;
    kp->ctx = ctx;
    const char *rdir = g_get_user_runtime_dir();
    snprintf(kp->script_path, sizeof(kp->script_path), "%s/tomoyo-kwin-pos.js", (rdir && rdir[0]) ? rdir : "/tmp");

    kp->reg_id = g_dbus_connection_register_object(
        bus, KWIN_OBJ_PATH, node->interfaces[0], &KWIN_VTABLE, kp, NULL, NULL);
    g_dbus_node_info_unref(node);
    if (!kp->reg_id) {
        g_object_unref(bus);
        free(kp);
        return NULL;
    }
    load_and_run_kwin_script(kp, has_pos, init_x, init_y);
    return kp;
}

void tomoyo_kwin_pos_update_target(void *handle, int has_pos, int x, int y) {
    kwin_pos_t *kp = (kwin_pos_t *)handle;
    if (kp) load_and_run_kwin_script(kp, has_pos, x, y);
}

void tomoyo_kwin_pos_stop(void *handle) {
    tomoyo_kwin_zone_timer_cancel();
    kwin_pos_t *kp = (kwin_pos_t *)handle;
    if (!kp) return;
    if (kp->bus) {
        unload_kwin_script(kp->bus);
        if (kp->reg_id) g_dbus_connection_unregister_object(kp->bus, kp->reg_id);
        g_object_unref(kp->bus);
    }
    if (kp->script_path[0]) unlink(kp->script_path);
    free(kp);
}

int tomoyo_kwin_get_fg_info(
    int *out_fs, char *app_out, size_t app_len, char *title_out, size_t title_len,
    int *out_w, int *out_h, int *out_zone
) {
    pthread_mutex_lock(&g_fg_mu);
    int known = g_fg_known;
    if (out_fs) *out_fs = g_fg_fullscreen;
    if (out_w) *out_w = g_fg_w;
    if (out_h) *out_h = g_fg_h;
    if (out_zone) *out_zone = g_pointer_zone;
    if (app_out && app_len > 0) snprintf(app_out, app_len, "%s", g_fg_app);
    if (title_out && title_len > 0) snprintf(title_out, title_len, "%s", g_fg_title);
    pthread_mutex_unlock(&g_fg_mu);
    return known;
}

int tomoyo_kwin_get_fg_state(int *out_fs, char *app_out, size_t app_len) {
    return tomoyo_kwin_get_fg_info(out_fs, app_out, app_len, NULL, 0, NULL, NULL, NULL);
}
