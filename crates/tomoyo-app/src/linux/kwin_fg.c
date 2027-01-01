#include "kwin_internal.h"
#include <gtk/gtk.h>
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static pthread_mutex_t g_fg_mu = PTHREAD_MUTEX_INITIALIZER;
static int g_fg_known = 0, g_fg_fullscreen = 0, g_fg_w = 0, g_fg_h = 0, g_pointer_zone = 0;
static char g_fg_app[128] = {0}, g_fg_title[160] = {0};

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

void tomoyo_kwin_handle_report_payload(kwin_pos_t *kp, const char *payload) {
    if (!payload || !kp) return;
    if (!strncmp(payload, "fg:", 3) || !strncmp(payload, "fu:", 3)) {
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
    } else if (strncmp(payload, "zone:", 5) == 0) {
        int z = atoi(payload + 5);
        pthread_mutex_lock(&g_fg_mu); g_pointer_zone = z; pthread_mutex_unlock(&g_fg_mu);
        if (kp->cb) kp->cb(kp->ctx, (-2147483647 - 1) + 1, z, 0, 0);
    } else if (kp->cb) {
        int x = 0, y = 0, w = 0, h = 0;
        if (sscanf(payload, "%d,%d,%d,%d", &x, &y, &w, &h) == 4) {
            kp->cb(kp->ctx, x, y, w, h);
        }
    }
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
