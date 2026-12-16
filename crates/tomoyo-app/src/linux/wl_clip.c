#include "wl_clip_internal.h"
#include <errno.h>
#include <poll.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

static const struct wl_interface ext_mgr_iface, ext_dev_iface, ext_src_iface, ext_off_iface;
static const struct wl_interface wlr_mgr_iface, wlr_dev_iface, wlr_src_iface, wlr_off_iface;

static const struct wl_interface *ext_mgr_create[] = { &ext_src_iface };
static const struct wl_interface *ext_mgr_dev[] = { &ext_dev_iface, &wl_seat_interface };
static const struct wl_message ext_mgr_reqs[] = { { "create_data_source", "n", ext_mgr_create }, { "get_data_device", "no", ext_mgr_dev }, { "destroy", "", NULL } };
static const struct wl_interface ext_mgr_iface = { "ext_data_control_manager_v1", 1, 3, ext_mgr_reqs, 0, NULL };
static const struct wl_interface *ext_dev_sel[] = { &ext_src_iface }, *ext_dev_off[] = { &ext_off_iface };
static const struct wl_message ext_dev_reqs[] = { { "set_selection", "?o", ext_dev_sel }, { "destroy", "", NULL }, { "set_primary_selection", "?o", ext_dev_sel } };
static const struct wl_message ext_dev_evts[] = { { "data_offer", "n", ext_dev_off }, { "selection", "?o", ext_dev_off }, { "finished", "", NULL }, { "primary_selection", "?o", ext_dev_off } };
static const struct wl_interface ext_dev_iface = { "ext_data_control_device_v1", 1, 3, ext_dev_reqs, 4, ext_dev_evts };

static const struct wl_interface *null_types[] = { NULL, NULL };
static const struct wl_message src_reqs[] = { { "offer", "s", null_types }, { "destroy", "", NULL } };
static const struct wl_message src_evts[] = { { "send", "sh", null_types }, { "cancelled", "", NULL } };
static const struct wl_interface ext_src_iface = { "ext_data_control_source_v1", 1, 2, src_reqs, 2, src_evts };
static const struct wl_message off_reqs[] = { { "receive", "sh", null_types }, { "destroy", "", NULL } };
static const struct wl_message off_evts[] = { { "offer", "s", null_types } };
static const struct wl_interface ext_off_iface = { "ext_data_control_offer_v1", 1, 2, off_reqs, 1, off_evts };

static const struct wl_interface *wlr_mgr_create[] = { &wlr_src_iface }, *wlr_mgr_dev[] = { &wlr_dev_iface, &wl_seat_interface };
static const struct wl_message wlr_mgr_reqs[] = { { "create_data_source", "n", wlr_mgr_create }, { "get_data_device", "no", wlr_mgr_dev }, { "destroy", "", NULL } };
static const struct wl_interface wlr_mgr_iface = { "zwlr_data_control_manager_v1", 2, 3, wlr_mgr_reqs, 0, NULL };
static const struct wl_interface *wlr_dev_sel[] = { &wlr_src_iface }, *wlr_dev_off[] = { &wlr_off_iface };
static const struct wl_message wlr_dev_reqs[] = { { "set_selection", "?o", wlr_dev_sel }, { "destroy", "", NULL }, { "set_primary_selection", "?o", wlr_dev_sel } };
static const struct wl_message wlr_dev_evts[] = { { "data_offer", "n", wlr_dev_off }, { "selection", "?o", wlr_dev_off }, { "finished", "", NULL }, { "primary_selection", "?o", wlr_dev_off } };
static const struct wl_interface wlr_dev_iface = { "zwlr_data_control_device_v1", 2, 3, wlr_dev_reqs, 4, wlr_dev_evts };
static const struct wl_interface wlr_src_iface = { "zwlr_data_control_source_v1", 1, 2, src_reqs, 2, src_evts };
static const struct wl_interface wlr_off_iface = { "zwlr_data_control_offer_v1", 1, 2, off_reqs, 1, off_evts };

wl_clip_t g_wl = {
    .mu = PTHREAD_MUTEX_INITIALIZER,
    .cv = PTHREAD_COND_INITIALIZER,
    .pipe_wr = -1,
    .pipe_rd = -1,
};

void tomoyo_wl_clip_wake(void) {
    char b = 1;
    if (g_wl.pipe_wr >= 0) { ssize_t r = write(g_wl.pipe_wr, &b, 1); (void)r; }
}

static const char *WANTED_MIMES[] = {
    "text/plain;charset=utf-8", "UTF8_STRING", "text/plain", "STRING",
    "text/uri-list", "image/png", "image/jpeg", "image/webp", "image/bmp",
    "x-kde-passwordManagerHint",
};
static int is_wanted_mime(const char *m) {
    if (!m) return 0;
    int n = (int)(sizeof(WANTED_MIMES) / sizeof(WANTED_MIMES[0]));
    for (int i = 0; i < n; i++) if (strcmp(m, WANTED_MIMES[i]) == 0) return 1;
    return 0;
}

static void on_off_offer(void *ud, void *off, const char *mime) {
    (void)ud;
    if (!is_wanted_mime(mime)) return;
    for (int s = 0; s < 4; s++) {
        if (g_wl.pend[s].off != off) continue;
        for (int i = 0; i < g_wl.pend[s].cnt; i++) if (strcmp(g_wl.pend[s].mimes[i], mime) == 0) return;
        if (g_wl.pend[s].cnt < 12) snprintf(g_wl.pend[s].mimes[g_wl.pend[s].cnt++], 96, "%s", mime);
        return;
    }
}
static void (*off_cbs[])(void) = { (void (*)(void))on_off_offer };

static void on_src_send(void *ud, void *src, const char *mime, int fd) {
    (void)ud; (void)mime;
    pthread_mutex_lock(&g_wl.mu);
    uint8_t *copy = NULL;
    size_t len = 0;
    if (src == g_wl.our_src && g_wl.our_data && g_wl.our_len > 0) {
        copy = (uint8_t *)malloc(g_wl.our_len);
        if (copy) { memcpy(copy, g_wl.our_data, g_wl.our_len); len = g_wl.our_len; }
    }
    pthread_mutex_unlock(&g_wl.mu);
    if (copy) {
        size_t pos = 0;
        while (pos < len) {
            ssize_t n = write(fd, copy + pos, len - pos);
            if (n < 0 && errno == EINTR) continue;
            if (n <= 0) break;
            pos += (size_t)n;
        }
        free(copy);
    }
    close(fd);
}
static void on_src_cancel(void *ud, void *src) {
    (void)ud;
    pthread_mutex_lock(&g_wl.mu);
    if (src == g_wl.our_src) {
        wl_proxy_destroy((struct wl_proxy *)src);
        g_wl.our_src = NULL;
        free(g_wl.our_data);
        g_wl.our_data = NULL;
        g_wl.our_len = 0;
    } else {
        wl_proxy_destroy((struct wl_proxy *)src);
    }
    pthread_mutex_unlock(&g_wl.mu);
}
static void (*src_cbs[])(void) = { (void (*)(void))on_src_send, (void (*)(void))on_src_cancel };

static int take_pending_offer(void *id, char dst[8][96], int *dst_cnt, struct wl_proxy **dst_off) {
    for (int i = 0; i < 4; i++) {
        if (id && g_wl.pend[i].off == id) {
            *dst_off = g_wl.pend[i].off;
            *dst_cnt = g_wl.pend[i].cnt;
            memcpy(dst, g_wl.pend[i].mimes, (size_t)g_wl.pend[i].cnt * 96);
            g_wl.pend[i].off = NULL;
            g_wl.pend[i].cnt = 0;
            return 1;
        }
    }
    return 0;
}

static void on_dev_data_offer(void *ud, void *dev, void *id) {
    (void)ud; (void)dev;
    int slot = -1;
    for (int i = 0; i < 4; i++) {
        if (!g_wl.pend[i].off) { slot = i; break; }
    }
    if (slot < 0) {
        slot = g_wl.pend_next++ & 3;
        if (g_wl.pend[slot].off) wl_proxy_destroy(g_wl.pend[slot].off);
    }
    g_wl.pend[slot].off = (struct wl_proxy *)id;
    g_wl.pend[slot].cnt = 0;
    if (g_wl.pend[slot].off) wl_proxy_add_listener(g_wl.pend[slot].off, off_cbs, NULL);
}
static void on_dev_selection(void *ud, void *dev, void *id) {
    (void)ud; (void)dev;
    pthread_mutex_lock(&g_wl.mu);
    if (g_wl.cur_off) { wl_proxy_destroy(g_wl.cur_off); g_wl.cur_off = NULL; }
    g_wl.cur_cnt = 0;
    take_pending_offer(id, g_wl.cur_mimes, &g_wl.cur_cnt, &g_wl.cur_off);
    int sup = g_wl.suppress_next;
    g_wl.suppress_next = 0;
    int has_sel = (g_wl.cur_off != NULL);
    wl_clip_notify_cb cb = g_wl.on_change;
    pthread_mutex_unlock(&g_wl.mu);
    if (!sup && has_sel && cb) cb();
}
static void clipboard_offline(void) {
    pthread_mutex_lock(&g_wl.mu);
    g_wl.ready = 0;
    g_wl.stop = 1;
    g_wl.cmd_kind = 0;
    pthread_cond_broadcast(&g_wl.cv);
    pthread_mutex_unlock(&g_wl.mu);
    tomoyo_wl_clip_wake();
}

static void on_dev_finished(void *ud, void *dev) { (void)ud; (void)dev; clipboard_offline(); }
static void on_dev_primary(void *ud, void *dev, void *id) {
    (void)ud; (void)dev;
    pthread_mutex_lock(&g_wl.mu);
    if (g_wl.prim_off) { wl_proxy_destroy(g_wl.prim_off); g_wl.prim_off = NULL; }
    g_wl.prim_cnt = 0;
    take_pending_offer(id, g_wl.prim_mimes, &g_wl.prim_cnt, &g_wl.prim_off);
    pthread_mutex_unlock(&g_wl.mu);
}
static void (*dev_cbs[])(void) = {
    (void (*)(void))on_dev_data_offer, (void (*)(void))on_dev_selection,
    (void (*)(void))on_dev_finished, (void (*)(void))on_dev_primary,
};

static void on_reg_global(void *ud, struct wl_registry *reg, uint32_t name, const char *iface, uint32_t ver) {
    (void)ud;
    if (strcmp(iface, "ext_data_control_manager_v1") == 0) {
        if (g_wl.mgr) wl_proxy_destroy(g_wl.mgr);
        g_wl.mgr = (struct wl_proxy *)wl_registry_bind(reg, name, &ext_mgr_iface, 1);
        g_wl.is_ext = 1;
    } else if (strcmp(iface, "zwlr_data_control_manager_v1") == 0 && !g_wl.mgr) {
        g_wl.mgr = (struct wl_proxy *)wl_registry_bind(reg, name, &wlr_mgr_iface, ver < 2 ? ver : 2);
        g_wl.is_ext = 0;
    } else if (strcmp(iface, "wl_seat") == 0 && !g_wl.seat) {
        g_wl.seat = (struct wl_proxy *)wl_registry_bind(reg, name, &wl_seat_interface, 1);
    }
}
static void on_reg_remove(void *ud, struct wl_registry *r, uint32_t n) { (void)ud; (void)r; (void)n; }
static const struct wl_registry_listener reg_cbs = { on_reg_global, on_reg_remove };

static void process_pending_cmd(void) {
    pthread_mutex_lock(&g_wl.mu);
    int kind = g_wl.cmd_kind;
    if (kind == 1 && g_wl.ready && g_wl.mgr && g_wl.dev) {
        uint8_t *data = (uint8_t *)malloc(g_wl.cmd_len > 0 ? g_wl.cmd_len : 1);
        const struct wl_interface *si = g_wl.is_ext ? &ext_src_iface : &wlr_src_iface;
        struct wl_proxy *src = data ? wl_proxy_marshal_constructor(g_wl.mgr, 0, si, NULL) : NULL;
        if (!src || wl_proxy_add_listener(src, src_cbs, NULL) != 0) {
            if (src) wl_proxy_destroy(src);
            free(data);
        } else {
            if (g_wl.cmd_len > 0) memcpy(data, g_wl.cmd_buf, g_wl.cmd_len);
            if (g_wl.our_src) wl_proxy_destroy(g_wl.our_src);
            free(g_wl.our_data);
            g_wl.our_data = data;
            g_wl.our_len = g_wl.cmd_len;
            g_wl.our_src = src;
            if (g_wl.cmd_m1[0]) wl_proxy_marshal(g_wl.our_src, 0, g_wl.cmd_m1);
            if (g_wl.cmd_m2[0]) wl_proxy_marshal(g_wl.our_src, 0, g_wl.cmd_m2);
            g_wl.cur_cnt = 0;
            if (g_wl.cmd_m1[0]) snprintf(g_wl.cur_mimes[g_wl.cur_cnt++], 96, "%s", g_wl.cmd_m1);
            if (g_wl.cmd_m2[0]) snprintf(g_wl.cur_mimes[g_wl.cur_cnt++], 96, "%s", g_wl.cmd_m2);
            g_wl.suppress_next = 1;
            wl_proxy_marshal(g_wl.dev, 0, g_wl.our_src);
            g_wl.cmd_ok = wl_display_flush(g_wl.dpy) >= 0;
        }
    } else if (kind == 2 || kind == 3) {
        g_wl.cmd_fd = -1;
        struct wl_proxy *off = (kind == 3) ? g_wl.prim_off : g_wl.cur_off;
        if (off) {
            int fds[2];
            if (pipe(fds) == 0) {
                wl_proxy_marshal(off, 0, g_wl.cmd_m1, fds[1]);
                wl_display_flush(g_wl.dpy);
                close(fds[1]);
                g_wl.cmd_fd = fds[0];
            }
        }
    }
    if (kind != 0) {
        g_wl.cmd_kind = 0;
        g_wl.cmd_done = 1;
        pthread_cond_broadcast(&g_wl.cv);
    }
    pthread_mutex_unlock(&g_wl.mu);
}

static void *wl_thread_main(void *arg) {
    (void)arg;
    struct pollfd pfds[2] = {
        { .fd = wl_display_get_fd(g_wl.dpy), .events = POLLIN },
        { .fd = g_wl.pipe_rd, .events = POLLIN },
    };
    while (!g_wl.stop) {
        while (wl_display_prepare_read(g_wl.dpy) != 0) {
            if (wl_display_dispatch_pending(g_wl.dpy) < 0) goto disconnected;
            process_pending_cmd();
            if (g_wl.stop) { wl_display_cancel_read(g_wl.dpy); return NULL; }
        }
        wl_display_flush(g_wl.dpy);
        int rc = poll(pfds, 2, -1);
        if (rc > 0 && (pfds[0].revents & POLLIN)) {
            if (wl_display_read_events(g_wl.dpy) < 0) break;
        } else {
            wl_display_cancel_read(g_wl.dpy);
            if (rc < 0 && errno == EINTR) continue;
            if (rc < 0 || (pfds[0].revents & (POLLHUP | POLLERR | POLLNVAL))) break;
        }
        if (rc > 0 && (pfds[1].revents & POLLIN)) {
            char tmp[32]; ssize_t r = read(g_wl.pipe_rd, tmp, sizeof(tmp)); (void)r;
        }
        if (wl_display_dispatch_pending(g_wl.dpy) < 0) break;
        process_pending_cmd();
    }
disconnected:
    clipboard_offline();
    return NULL;
}

void tomoyo_wl_clip_stop(void);

int tomoyo_wl_clip_start(wl_clip_notify_cb on_change) {
    if (g_wl.started && g_wl.ready) return 1;
    if (g_wl.started && !g_wl.ready) tomoyo_wl_clip_stop();
    if (!getenv("WAYLAND_DISPLAY")) return 0;
    struct wl_display *dpy = wl_display_connect(NULL);
    if (!dpy) return 0;
    int pfds[2];
    if (pipe(pfds) != 0) { wl_display_disconnect(dpy); return 0; }
    g_wl.dpy = dpy; g_wl.pipe_rd = pfds[0]; g_wl.pipe_wr = pfds[1];
    g_wl.on_change = on_change; g_wl.stop = 0;
    g_wl.reg = wl_display_get_registry(dpy);
    wl_registry_add_listener(g_wl.reg, &reg_cbs, NULL);
    wl_display_roundtrip(dpy);
    if (g_wl.mgr && g_wl.seat) {
        const struct wl_interface *di = g_wl.is_ext ? &ext_dev_iface : &wlr_dev_iface;
        g_wl.dev = wl_proxy_marshal_constructor(g_wl.mgr, 1, di, NULL, g_wl.seat);
        if (g_wl.dev) {
            wl_proxy_add_listener(g_wl.dev, dev_cbs, NULL);
            wl_display_roundtrip(dpy);
            g_wl.ready = 1;
            g_wl.started = 1;
            if (pthread_create(&g_wl.thr, NULL, wl_thread_main, NULL) == 0) return 1;
            g_wl.ready = 0;
            g_wl.started = 0;
        }
    }
    if (g_wl.dev) { wl_proxy_destroy(g_wl.dev); g_wl.dev = NULL; }
    if (g_wl.mgr) { wl_proxy_destroy(g_wl.mgr); g_wl.mgr = NULL; }
    if (g_wl.seat) { wl_proxy_destroy(g_wl.seat); g_wl.seat = NULL; }
    if (g_wl.reg) { wl_registry_destroy(g_wl.reg); g_wl.reg = NULL; }
    close(g_wl.pipe_rd); close(g_wl.pipe_wr); g_wl.pipe_rd = g_wl.pipe_wr = -1;
    wl_display_disconnect(dpy); g_wl.dpy = NULL;
    return 0;
}

void tomoyo_wl_clip_stop(void) {
    if (!g_wl.started) return;
    g_wl.stop = 1; clipboard_offline();
    pthread_join(g_wl.thr, NULL);
    g_wl.started = 0;
    if (g_wl.our_src) { wl_proxy_destroy(g_wl.our_src); g_wl.our_src = NULL; }
    if (g_wl.cur_off) { wl_proxy_destroy(g_wl.cur_off); g_wl.cur_off = NULL; }
    if (g_wl.prim_off) { wl_proxy_destroy(g_wl.prim_off); g_wl.prim_off = NULL; }
    g_wl.cur_cnt = 0; g_wl.prim_cnt = 0; g_wl.pend_next = 0; g_wl.is_ext = 0;
    for (int i = 0; i < 4; i++) {
        if (g_wl.pend[i].off) { wl_proxy_destroy(g_wl.pend[i].off); g_wl.pend[i].off = NULL; }
        g_wl.pend[i].cnt = 0;
    }
    if (g_wl.dev) { wl_proxy_marshal(g_wl.dev, 1); wl_proxy_destroy(g_wl.dev); g_wl.dev = NULL; }
    if (g_wl.mgr) { wl_proxy_marshal(g_wl.mgr, 2); wl_proxy_destroy(g_wl.mgr); g_wl.mgr = NULL; }
    if (g_wl.seat) { wl_proxy_destroy(g_wl.seat); g_wl.seat = NULL; }
    if (g_wl.reg) { wl_registry_destroy(g_wl.reg); g_wl.reg = NULL; }
    free(g_wl.our_data); g_wl.our_data = NULL; g_wl.our_len = 0;
    if (g_wl.pipe_rd >= 0) close(g_wl.pipe_rd);
    if (g_wl.pipe_wr >= 0) close(g_wl.pipe_wr);
    g_wl.pipe_rd = g_wl.pipe_wr = -1;
    if (g_wl.dpy) { wl_display_disconnect(g_wl.dpy); g_wl.dpy = NULL; }
}
