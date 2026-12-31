#define _GNU_SOURCE
#include <gtk/gtk.h>
#include <cairo.h>
#include <pango/pangocairo.h>
#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

#define FONT_CACHE_SLOTS 8
typedef struct {
    char key[64];
    PangoFontDescription *desc;
} font_cache_slot_t;

static font_cache_slot_t g_font_cache[FONT_CACHE_SLOTS];
static int g_font_cache_next = 0;

/* GTK UI-thread static PangoFontDescription cache avoiding 200Hz string parsing. */
static const PangoFontDescription *resolve_cached_font_desc(
    const char *font_desc, PangoFontDescription **owned_fallback
) {
    *owned_fallback = NULL;
    const char *key = (font_desc && font_desc[0]) ? font_desc : "sans-serif 12px";
    size_t len = strlen(key);
    if (len >= sizeof(g_font_cache[0].key)) {
        *owned_fallback = pango_font_description_from_string(key);
        return *owned_fallback;
    }
    for (int i = 0; i < FONT_CACHE_SLOTS; i++) {
        if (g_font_cache[i].desc && strcmp(g_font_cache[i].key, key) == 0) {
            return g_font_cache[i].desc;
        }
    }
    PangoFontDescription *parsed = pango_font_description_from_string(key);
    if (!parsed) return NULL;
    font_cache_slot_t *slot = &g_font_cache[g_font_cache_next];
    g_font_cache_next = (g_font_cache_next + 1) % FONT_CACHE_SLOTS;
    if (slot->desc) pango_font_description_free(slot->desc);
    memcpy(slot->key, key, len + 1);
    slot->desc = parsed;
    return parsed;
}

int tomoyo_cap_local_timestamp(int with_ms, char *out, size_t cap) {
    if (!out || cap < 20) return 0;
    struct timespec ts;
    if (clock_gettime(CLOCK_REALTIME, &ts) != 0) return 0;
    struct tm tm_val;
    if (!localtime_r(&ts.tv_sec, &tm_val)) return 0;
    int n = with_ms
        ? snprintf(out, cap, "%04d%02d%02d_%02d%02d%02d_%03ld",
                   tm_val.tm_year + 1900, tm_val.tm_mon + 1, tm_val.tm_mday,
                   tm_val.tm_hour, tm_val.tm_min, tm_val.tm_sec, ts.tv_nsec / 1000000L)
        : snprintf(out, cap, "%04d%02d%02d_%02d%02d%02d",
                   tm_val.tm_year + 1900, tm_val.tm_mon + 1, tm_val.tm_mday,
                   tm_val.tm_hour, tm_val.tm_min, tm_val.tm_sec);
    return (n > 0 && (size_t)n < cap) ? n : 0;
}

void tomoyo_cap_cairo_blit_bgra(void *cr_v, const uint8_t *bgra, int w, int h, int dw, int dh) {
    cairo_t *cr = (cairo_t *)cr_v;
    if (!cr || !bgra || w <= 0 || h <= 0 || dw <= 0 || dh <= 0) return;
    cairo_surface_t *s = cairo_image_surface_create_for_data((unsigned char *)bgra, CAIRO_FORMAT_ARGB32, w, h, w * 4);
    cairo_save(cr);
    cairo_set_operator(cr, CAIRO_OPERATOR_SOURCE);
    if (dw != w || dh != h) cairo_scale(cr, (double)dw / (double)w, (double)dh / (double)h);
    cairo_set_source_surface(cr, s, 0, 0);
    cairo_paint(cr);
    cairo_restore(cr);
    cairo_surface_destroy(s);
}

void tomoyo_cap_pango_draw(
    void *cr_v, const char *font_desc, uint32_t rgb, int align, int wrap,
    const char *text, double x, double y, double w, double h
) {
    cairo_t *cr = (cairo_t *)cr_v;
    if (!cr || !text || !text[0] || w <= 2.0 || h <= 2.0) return;
    PangoLayout *ly = pango_cairo_create_layout(cr);
    PangoFontDescription *tmp_desc = NULL;
    const PangoFontDescription *desc = resolve_cached_font_desc(font_desc, &tmp_desc);
    pango_layout_set_font_description(ly, desc);
    pango_layout_set_text(ly, text, -1);
    pango_layout_set_width(ly, (int)(w * PANGO_SCALE));
    pango_layout_set_alignment(ly, align == 2 ? PANGO_ALIGN_RIGHT : (align == 1 ? PANGO_ALIGN_CENTER : PANGO_ALIGN_LEFT));
    if (!wrap) pango_layout_set_ellipsize(ly, PANGO_ELLIPSIZE_END);
    else { pango_layout_set_wrap(ly, PANGO_WRAP_WORD_CHAR); pango_layout_set_height(ly, (int)(h * PANGO_SCALE)); }
    int pw = 0, ph = 0; pango_layout_get_pixel_size(ly, &pw, &ph);
    double dy = wrap ? y : (y + (h - (double)ph) * 0.5);
    cairo_save(cr);
    cairo_set_source_rgb(cr, ((rgb >> 16) & 0xff) / 255.0, ((rgb >> 8) & 0xff) / 255.0, (rgb & 0xff) / 255.0);
    cairo_move_to(cr, x, dy);
    pango_cairo_show_layout(cr, ly);
    cairo_restore(cr);
    if (tmp_desc) pango_font_description_free(tmp_desc);
    g_object_unref(ly);
}

typedef struct {
    int32_t x0, y0, x1, y1;
    int32_t byte_start, byte_len;
    int32_t line_idx;
    int32_t char_count;
    float *char_xs;
} tomoyo_cap_text_box_t;

void tomoyo_cap_free_text_boxes(tomoyo_cap_text_box_t *boxes, int count) {
    if (!boxes) return;
    for (int i = 0; i < count; i++) free(boxes[i].char_xs);
    free(boxes);
}

static void extract_layout_line_boxes(
    PangoLayout *ly, const char *text, int pad_x, int pad_y, int max_y,
    tomoyo_cap_text_box_t **out_boxes, int *out_count
) {
    if (!out_boxes || !out_count) return;
    *out_boxes = NULL; *out_count = 0;
    int cap = 8, n = 0;
    tomoyo_cap_text_box_t *arr = (tomoyo_cap_text_box_t *)calloc((size_t)cap, sizeof(*arr));
    if (!arr) return;
    PangoLayoutIter *it = pango_layout_get_iter(ly);
    int line_idx = 0;
    do {
        PangoLayoutLine *ln = pango_layout_iter_get_line_readonly(it);
        if (!ln || ln->length <= 0) { line_idx++; continue; }
        PangoRectangle logical;
        pango_layout_iter_get_line_extents(it, NULL, &logical);
        int y0 = pad_y + (int)floor((double)logical.y / PANGO_SCALE);
        int y1 = pad_y + (int)ceil((double)(logical.y + logical.height) / PANGO_SCALE);
        if (y0 >= max_y) break;
        int start = ln->start_index, end = ln->start_index + ln->length;
        while (end > start && (text[end - 1] == '\n' || text[end - 1] == '\r')) end--;
        if (end <= start) { line_idx++; continue; }
        const char *p = text + start, *pe = text + end;
        int cc = 0;
        for (const char *q = p; q < pe; q = g_utf8_next_char(q)) cc++;
        if (cc <= 0) { line_idx++; continue; }
        float *xs = (float *)calloc((size_t)cc * 2, sizeof(float));
        if (!xs) break;
        double min_x = 1e9, max_x = -1e9;
        int ci = 0;
        for (const char *q = p; q < pe && ci < cc; q = g_utf8_next_char(q), ci++) {
            PangoRectangle pos;
            pango_layout_index_to_pos(ly, (int)(q - text), &pos);
            double lx = (pos.width < 0 ? pos.x + pos.width : pos.x) / (double)PANGO_SCALE;
            double w = fabs((double)pos.width / PANGO_SCALE);
            if (w < 0.5) w = 0.5;
            double rx = lx + w;
            if (lx < min_x) min_x = lx;
            if (rx > max_x) max_x = rx;
            xs[ci * 2] = (float)lx; xs[ci * 2 + 1] = (float)rx;
        }
        if (min_x > max_x) { free(xs); line_idx++; continue; }
        double span = max_x - min_x; if (span < 1.0) span = 1.0;
        for (int i = 0; i < ci; i++) {
            xs[i * 2] = (float)((xs[i * 2] - min_x) / span);
            xs[i * 2 + 1] = (float)((xs[i * 2 + 1] - min_x) / span);
        }
        if (n == cap) {
            cap *= 2;
            tomoyo_cap_text_box_t *tmp = (tomoyo_cap_text_box_t *)realloc(arr, (size_t)cap * sizeof(*arr));
            if (!tmp) { free(xs); break; }
            arr = tmp;
        }
        arr[n].x0 = pad_x + (int)floor(min_x); arr[n].y0 = y0;
        arr[n].x1 = pad_x + (int)ceil(max_x); arr[n].y1 = y1;
        arr[n].byte_start = start; arr[n].byte_len = end - start;
        arr[n].line_idx = line_idx++; arr[n].char_count = ci; arr[n].char_xs = xs;
        n++;
    } while (pango_layout_iter_next_line(it));
    pango_layout_iter_free(it);
    if (n == 0) { free(arr); arr = NULL; }
    *out_boxes = arr; *out_count = n;
}

uint8_t *tomoyo_cap_render_text_card_ex(
    const char *text, const char *meta, int swatch_rgb, uint32_t bg, uint32_t fg, uint32_t muted,
    uint32_t border, uint32_t accent, double scale, int *ow, int *oh, size_t *olen,
    tomoyo_cap_text_box_t **out_boxes, int *out_count
) {
    if (out_boxes) *out_boxes = NULL;
    if (out_count) *out_count = 0;
    char fstr[96], mstr[96];
    snprintf(fstr, sizeof(fstr), "sans-serif %dpx", (int)(13.5 * scale));
    snprintf(mstr, sizeof(mstr), "sans-serif %dpx", (int)(11.0 * scale));
    int acc_h = (int)(3.0 * scale + 0.5); if (acc_h < 2) acc_h = 2;
    if (swatch_rgb >= 0) {
        int cw = (int)(290.0 * scale + 0.5), ch = (int)(124.0 * scale + 0.5);
        cairo_surface_t *surf = cairo_image_surface_create(CAIRO_FORMAT_ARGB32, cw, ch);
        cairo_t *cr = cairo_create(surf);
        cairo_set_source_rgb(cr, ((bg >> 16) & 0xff) / 255.0, ((bg >> 8) & 0xff) / 255.0, (bg & 0xff) / 255.0);
        cairo_paint(cr);
        cairo_set_source_rgb(cr, ((border >> 16) & 0xff) / 255.0, ((border >> 8) & 0xff) / 255.0, (border & 0xff) / 255.0);
        cairo_rectangle(cr, 0.5, 0.5, cw - 1.0, ch - 1.0); cairo_stroke(cr);
        cairo_set_source_rgb(cr, ((accent >> 16) & 0xff) / 255.0, ((accent >> 8) & 0xff) / 255.0, (accent & 0xff) / 255.0);
        cairo_rectangle(cr, 0.0, 0.0, (double)cw, (double)acc_h); cairo_fill(cr);
        cairo_set_source_rgb(cr, ((swatch_rgb >> 16) & 0xff) / 255.0, ((swatch_rgb >> 8) & 0xff) / 255.0, (swatch_rgb & 0xff) / 255.0);
        cairo_rectangle(cr, 16.0 * scale, 16.0 * scale, 72.0 * scale, 72.0 * scale); cairo_fill(cr);
        tomoyo_cap_pango_draw(cr, fstr, fg, 0, 0, text, 102.0 * scale, 24.0 * scale, cw - 116.0 * scale, 28.0 * scale);
        tomoyo_cap_pango_draw(cr, mstr, muted, 0, 0, meta, 102.0 * scale, 56.0 * scale, cw - 116.0 * scale, 24.0 * scale);
        if (out_boxes && out_count) {
            tomoyo_cap_text_box_t *arr = (tomoyo_cap_text_box_t *)calloc(2, sizeof(*arr));
            if (arr) {
                arr[0].x0 = (int)(102.0 * scale); arr[0].y0 = (int)(24.0 * scale);
                arr[0].x1 = cw - (int)(14.0 * scale); arr[0].y1 = (int)(52.0 * scale);
                arr[0].byte_start = 0; arr[0].byte_len = (int)strlen(text); arr[0].line_idx = 0;
                arr[1].x0 = (int)(102.0 * scale); arr[1].y0 = (int)(56.0 * scale);
                arr[1].x1 = cw - (int)(14.0 * scale); arr[1].y1 = (int)(80.0 * scale);
                arr[1].byte_start = -1; arr[1].byte_len = (int)strlen(meta); arr[1].line_idx = 1;
                *out_boxes = arr; *out_count = 2;
            }
        }
        cairo_surface_flush(surf);
        size_t sz = (size_t)cw * (size_t)ch * 4;
        uint8_t *out = (uint8_t *)malloc(sz);
        if (out) { memcpy(out, cairo_image_surface_get_data(surf), sz); *ow = cw; *oh = ch; *olen = sz; }
        cairo_destroy(cr); cairo_surface_destroy(surf);
        return out;
    }
    int max_tw = (int)(440.0 * scale), pad_x = (int)(20.0 * scale), pad_y = (int)(16.0 * scale);
    int foot_h = (int)(26.0 * scale);
    cairo_surface_t *tmp = cairo_image_surface_create(CAIRO_FORMAT_ARGB32, 16, 16);
    cairo_t *tcr = cairo_create(tmp);
    PangoLayout *ly = pango_cairo_create_layout(tcr);
    PangoFontDescription *tmp_desc = NULL;
    const PangoFontDescription *desc = resolve_cached_font_desc(fstr, &tmp_desc);
    pango_layout_set_font_description(ly, desc);
    pango_layout_set_text(ly, text, -1);
    pango_layout_set_width(ly, max_tw * PANGO_SCALE);
    pango_layout_set_wrap(ly, PANGO_WRAP_WORD_CHAR);
    int tw = 0, th = 0; pango_layout_get_pixel_size(ly, &tw, &th);
    if (tmp_desc) pango_font_description_free(tmp_desc);
    cairo_destroy(tcr); cairo_surface_destroy(tmp);

    int cw = (tw + pad_x * 2); if (cw < (int)(240 * scale)) cw = (int)(240 * scale);
    int ch = th + pad_y * 2 + foot_h; if (ch < (int)(64 * scale)) ch = (int)(64 * scale);
    if (ch > (int)(720 * scale)) ch = (int)(720 * scale);
    cairo_surface_t *surf = cairo_image_surface_create(CAIRO_FORMAT_ARGB32, cw, ch);
    cairo_t *cr = cairo_create(surf);
    cairo_set_source_rgb(cr, ((bg >> 16) & 0xff) / 255.0, ((bg >> 8) & 0xff) / 255.0, (bg & 0xff) / 255.0);
    cairo_paint(cr);
    cairo_set_source_rgb(cr, ((border >> 16) & 0xff) / 255.0, ((border >> 8) & 0xff) / 255.0, (border & 0xff) / 255.0);
    cairo_rectangle(cr, 0.5, 0.5, cw - 1.0, ch - 1.0); cairo_stroke(cr);
    cairo_set_source_rgb(cr, ((accent >> 16) & 0xff) / 255.0, ((accent >> 8) & 0xff) / 255.0, (accent & 0xff) / 255.0);
    cairo_rectangle(cr, 0.0, 0.0, (double)cw, (double)acc_h); cairo_fill(cr);
    cairo_save(cr);
    cairo_rectangle(cr, pad_x, pad_y, cw - pad_x * 2.0, ch - pad_y - foot_h);
    cairo_clip(cr);
    cairo_set_source_rgb(cr, ((fg >> 16) & 0xff) / 255.0, ((fg >> 8) & 0xff) / 255.0, (fg & 0xff) / 255.0);
    cairo_move_to(cr, pad_x, pad_y);
    pango_cairo_show_layout(cr, ly);
    cairo_restore(cr);
    extract_layout_line_boxes(ly, text, pad_x, pad_y, ch - foot_h, out_boxes, out_count);
    g_object_unref(ly);
    tomoyo_cap_pango_draw(cr, mstr, muted, 0, 0, meta, pad_x, ch - (int)(24.0 * scale), cw - pad_x * 2.0, 20.0 * scale);
    cairo_surface_flush(surf);
    size_t sz = (size_t)cw * (size_t)ch * 4;
    uint8_t *out = (uint8_t *)malloc(sz);
    if (out) { memcpy(out, cairo_image_surface_get_data(surf), sz); *ow = cw; *oh = ch; *olen = sz; }
    cairo_destroy(cr); cairo_surface_destroy(surf);
    return out;
}

uint8_t *tomoyo_cap_render_text_card(
    const char *text, const char *meta, int swatch_rgb, uint32_t bg, uint32_t fg, uint32_t muted,
    uint32_t border, double scale, int *ow, int *oh, size_t *olen
) {
    return tomoyo_cap_render_text_card_ex(text, meta, swatch_rgb, bg, fg, muted, border, 0x2563EB, scale, ow, oh, olen, NULL, NULL);
}

void tomoyo_cap_bake_pango_text(
    uint8_t *bgra, int w, int h, const char *font_desc, uint32_t rgb, const char *text, double x, double y
) {
    if (!bgra || w <= 0 || h <= 0 || !text || !text[0]) return;
    cairo_surface_t *s = cairo_image_surface_create_for_data(bgra, CAIRO_FORMAT_ARGB32, w, h, w * 4);
    cairo_t *cr = cairo_create(s);
    tomoyo_cap_pango_draw(cr, font_desc, rgb, 0, 0, text, x, y, (double)w - x, 64.0);
    cairo_surface_flush(s);
    cairo_destroy(cr);
    cairo_surface_destroy(s);
}

char *tomoyo_cap_prompt_text(const char *title) {
    if (!gtk_init_check(NULL, NULL)) return NULL;
    GtkWidget *d = gtk_dialog_new_with_buttons(title ? title : "输入文字", NULL, GTK_DIALOG_MODAL, "确定", GTK_RESPONSE_ACCEPT, "取消", GTK_RESPONSE_CANCEL, NULL);
    GtkWidget *ent = gtk_entry_new();
    gtk_entry_set_activates_default(GTK_ENTRY(ent), TRUE);
    gtk_box_pack_start(GTK_BOX(gtk_dialog_get_content_area(GTK_DIALOG(d))), ent, TRUE, TRUE, 8);
    gtk_dialog_set_default_response(GTK_DIALOG(d), GTK_RESPONSE_ACCEPT);
    gtk_widget_show_all(d);
    char *out = (gtk_dialog_run(GTK_DIALOG(d)) == GTK_RESPONSE_ACCEPT) ? strdup(gtk_entry_get_text(GTK_ENTRY(ent))) : NULL;
    gtk_widget_destroy(d);
    return out;
}

int tomoyo_cap_active_monitor_info(int *ox, int *oy, int *ow, int *oh, int *oscale) {
    if (!gtk_init_check(NULL, NULL)) return 0;
    GdkDisplay *d = gdk_display_get_default();
    GdkMonitor *mon = NULL;
    GdkSeat *seat = d ? gdk_display_get_default_seat(d) : NULL;
    GdkDevice *ptr = seat ? gdk_seat_get_pointer(seat) : NULL;
    if (d && ptr) {
        int px = 0, py = 0;
        gdk_device_get_position(ptr, NULL, &px, &py);
        mon = gdk_display_get_monitor_at_point(d, px, py);
    }
    if (!mon && d) mon = gdk_display_get_primary_monitor(d);
    if (!mon && d) mon = gdk_display_get_monitor(d, 0);
    if (!mon) return 0;
    GdkRectangle wa = { 0, 0, 1920, 1080 };
    gdk_monitor_get_workarea(mon, &wa);
    int sf = gdk_monitor_get_scale_factor(mon);
    if (ox) *ox = wa.x;
    if (oy) *oy = wa.y;
    if (ow) *ow = wa.width;
    if (oh) *oh = wa.height;
    if (oscale) *oscale = (sf >= 1 && sf <= 3) ? sf : 1;
    return 1;
}

void tomoyo_cap_cairo_draw_toast(void *cr_v, const char *text, int win_w, int win_h) {
    cairo_t *cr = (cairo_t *)cr_v;
    if (!cr || !text || !text[0] || win_w < 48 || win_h < 28) return;
    PangoLayout *ly = pango_cairo_create_layout(cr);
    PangoFontDescription *tmp_desc = NULL;
    const PangoFontDescription *desc = resolve_cached_font_desc("sans-serif 12px", &tmp_desc);
    pango_layout_set_font_description(ly, desc);
    pango_layout_set_text(ly, text, -1);
    pango_layout_set_ellipsize(ly, PANGO_ELLIPSIZE_END);
    int max_w = win_w - 32;
    if (max_w < 24) max_w = 24;
    pango_layout_set_width(ly, max_w * PANGO_SCALE);
    int tw = 0, th = 0;
    pango_layout_get_pixel_size(ly, &tw, &th);
    double pw = (double)tw + 22.0;
    double ph = (double)th + 10.0;
    if (pw > (double)(win_w - 12)) pw = (double)(win_w - 12);
    double x = ((double)win_w - pw) * 0.5;
    double y = (win_h >= 76) ? ((double)win_h - ph - 12.0) : (((double)win_h - ph) * 0.5);
    double r = 8.0;
    double pi = 3.14159265358979323846;
    cairo_save(cr);
    cairo_new_sub_path(cr);
    cairo_arc(cr, x + pw - r, y + r, r, -pi * 0.5, 0.0);
    cairo_arc(cr, x + pw - r, y + ph - r, r, 0.0, pi * 0.5);
    cairo_arc(cr, x + r, y + ph - r, r, pi * 0.5, pi);
    cairo_arc(cr, x + r, y + r, r, pi, pi * 1.5);
    cairo_close_path(cr);
    cairo_set_source_rgba(cr, 0.06, 0.09, 0.16, 0.88);
    cairo_fill_preserve(cr);
    cairo_set_source_rgba(cr, 0.39, 0.45, 0.55, 0.55);
    cairo_set_line_width(cr, 1.0);
    cairo_stroke(cr);
    cairo_set_source_rgb(cr, 0.97, 0.98, 0.99);
    cairo_move_to(cr, x + (pw - (double)tw) * 0.5, y + (ph - (double)th) * 0.5);
    pango_cairo_show_layout(cr, ly);
    cairo_restore(cr);
    if (tmp_desc) pango_font_description_free(tmp_desc);
    g_object_unref(ly);
}
