#include "wl_clip_internal.h"
#include <errno.h>
#include <poll.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <unistd.h>

static long monotonic_ms(void) {
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return (long)(ts.tv_sec * 1000L + ts.tv_nsec / 1000000L);
}

int tomoyo_wl_clip_active(void) { return g_wl.ready; }

int tomoyo_wl_clip_has_mime(const char *mime) {
    if (!g_wl.ready || !mime) return 0;
    pthread_mutex_lock(&g_wl.mu);
    int found = 0;
    for (int i = 0; i < g_wl.cur_cnt; i++) {
        if (strcmp(g_wl.cur_mimes[i], mime) == 0) { found = 1; break; }
    }
    pthread_mutex_unlock(&g_wl.mu);
    return found;
}

int tomoyo_wl_clip_set(const char *m1, const char *m2, const uint8_t *data, size_t len) {
    if (!g_wl.ready || !m1 || !data) return 0;
    pthread_mutex_lock(&g_wl.mu);
    if (!g_wl.ready) { pthread_mutex_unlock(&g_wl.mu); return 0; }
    g_wl.cmd_ok = 0;
    snprintf(g_wl.cmd_m1, 96, "%s", m1);
    snprintf(g_wl.cmd_m2, 96, "%s", m2 ? m2 : "");
    g_wl.cmd_buf = data; g_wl.cmd_len = len; g_wl.cmd_done = 0; g_wl.cmd_kind = 1;
    tomoyo_wl_clip_wake();
    while (!g_wl.cmd_done && g_wl.ready) pthread_cond_wait(&g_wl.cv, &g_wl.mu);
    int ok = g_wl.cmd_done && g_wl.cmd_ok && g_wl.ready;
    g_wl.cmd_buf = NULL;
    pthread_mutex_unlock(&g_wl.mu);
    return ok;
}

static uint8_t *read_fd_bounded(int fd, size_t max_bytes, size_t *out_len) {
    if (fd < 0) return NULL;
    size_t cap = 4096, len = 0;
    uint8_t *buf = (uint8_t *)malloc(cap + 1);
    if (!buf) { close(fd); return NULL; }
    struct pollfd pfd = { .fd = fd, .events = POLLIN };
    long deadline = monotonic_ms() + 2500L;
    while (len < max_bytes) {
        long rem = deadline - monotonic_ms();
        if (rem <= 0) break;
        int wait_ms = (rem > 1000L) ? 1000 : (int)rem;
        int pr = poll(&pfd, 1, wait_ms);
        if (pr < 0 && errno == EINTR) continue;
        if (pr <= 0) break;
        if (len + 4096 > cap) {
            cap *= 2;
            uint8_t *nb = (uint8_t *)realloc(buf, cap + 1);
            if (!nb) break;
            buf = nb;
        }
        ssize_t n = read(fd, buf + len, cap - len);
        if (n < 0 && errno == EINTR) continue;
        if (n <= 0) break;
        len += (size_t)n;
    }
    close(fd); buf[len] = '\0';
    if (out_len) *out_len = len;
    return buf;
}

static uint8_t *wl_issue_read(int kind, const char *mime, size_t max_bytes, size_t *out_len) {
    snprintf(g_wl.cmd_m1, 96, "%s", mime);
    g_wl.cmd_fd = -1; g_wl.cmd_done = 0; g_wl.cmd_kind = kind;
    tomoyo_wl_clip_wake();
    while (!g_wl.cmd_done && g_wl.ready) pthread_cond_wait(&g_wl.cv, &g_wl.mu);
    int fd = g_wl.cmd_fd;
    pthread_mutex_unlock(&g_wl.mu);
    return read_fd_bounded(fd, max_bytes, out_len);
}

uint8_t *tomoyo_wl_clip_read(const char *mime, size_t *out_len) {
    if (out_len) *out_len = 0;
    if (!g_wl.ready || !mime) return NULL;
    pthread_mutex_lock(&g_wl.mu);
    if (g_wl.our_src && g_wl.our_data && g_wl.our_len > 0) {
        int match = 0;
        for (int i = 0; i < g_wl.cur_cnt; i++) {
            if (strcmp(g_wl.cur_mimes[i], mime) == 0) { match = 1; break; }
        }
        if (match) {
            uint8_t *copy = (uint8_t *)malloc(g_wl.our_len + 1);
            if (copy) {
                memcpy(copy, g_wl.our_data, g_wl.our_len);
                copy[g_wl.our_len] = '\0';
                if (out_len) *out_len = g_wl.our_len;
            }
            pthread_mutex_unlock(&g_wl.mu);
            return copy;
        }
    }
    return wl_issue_read(2, mime, 32u * 1024u * 1024u, out_len);
}

uint8_t *tomoyo_wl_clip_read_primary(size_t *out_len) {
    if (out_len) *out_len = 0;
    if (!g_wl.ready) return NULL;
    static const char *mimes[] = { "text/plain;charset=utf-8", "UTF8_STRING", "text/plain", "STRING" };
    pthread_mutex_lock(&g_wl.mu);
    const char *picked = NULL;
    for (int m = 0; m < 4 && !picked; m++) {
        for (int i = 0; i < g_wl.prim_cnt; i++) {
            if (strcmp(g_wl.prim_mimes[i], mimes[m]) == 0) { picked = mimes[m]; break; }
        }
    }
    if (!picked || !g_wl.prim_off) { pthread_mutex_unlock(&g_wl.mu); return NULL; }
    return wl_issue_read(3, picked, 256u * 1024u, out_len);
}
