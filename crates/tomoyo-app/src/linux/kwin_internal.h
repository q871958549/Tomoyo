#ifndef TOMOYO_KWIN_INTERNAL_H
#define TOMOYO_KWIN_INTERNAL_H

#include <gio/gio.h>
#include <stddef.h>

typedef void (*tomoyo_pos_report_cb)(void *ctx, int x, int y, int w, int h);
typedef void (*tomoyo_zone_timer_cb)(void *ctx, int zone);

typedef struct {
    GDBusConnection *bus;
    guint reg_id;
    char script_path[512];
    tomoyo_pos_report_cb cb;
    void *ctx;
} kwin_pos_t;

void tomoyo_kwin_zone_timer_cancel(void);
void tomoyo_kwin_zone_timer_arm(unsigned int delay_ms, int zone, tomoyo_zone_timer_cb cb, void *ctx);
void tomoyo_kwin_handle_report_payload(kwin_pos_t *kp, const char *payload);

#endif
