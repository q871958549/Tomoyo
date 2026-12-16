#ifndef TOMOYO_WL_CLIP_INTERNAL_H
#define TOMOYO_WL_CLIP_INTERNAL_H

#include <wayland-client.h>
#include <pthread.h>
#include <stdint.h>
#include <stddef.h>

typedef void (*wl_clip_notify_cb)(void);

typedef struct {
    struct wl_proxy *off;
    char mimes[12][96];
    int cnt;
} wl_pending_t;

typedef struct {
    pthread_mutex_t mu;
    pthread_cond_t cv;
    struct wl_display *dpy;
    struct wl_registry *reg;
    struct wl_proxy *mgr;
    struct wl_proxy *seat;
    struct wl_proxy *dev;
    int is_ext;
    _Atomic int ready;
    _Atomic int stop;
    int pipe_wr;
    int pipe_rd;
    pthread_t thr;
    int started;
    wl_clip_notify_cb on_change;

    wl_pending_t pend[4];
    int pend_next;

    struct wl_proxy *cur_off;
    char cur_mimes[12][96];
    int cur_cnt;

    struct wl_proxy *prim_off;
    char prim_mimes[12][96];
    int prim_cnt;

    struct wl_proxy *our_src;
    uint8_t *our_data;
    size_t our_len;
    int suppress_next;

    int cmd_kind;
    char cmd_m1[96];
    char cmd_m2[96];
    const uint8_t *cmd_buf;
    size_t cmd_len;
    int cmd_fd;
    int cmd_done;
    int cmd_ok;
} wl_clip_t;

extern wl_clip_t g_wl;
void tomoyo_wl_clip_wake(void);

#endif
