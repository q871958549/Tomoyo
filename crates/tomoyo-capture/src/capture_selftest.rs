//! Headless leak & rendering self-test suite for `tomoyo-capture --self-test` (Windows & Linux).

#[cfg(windows)]
mod win {
    use crate::annotate::{Annotation, AnnotationStack, COLOR_PRESETS};
    use crate::annotate_render::render_annotations;
    use crate::export::{load_png_as_bgra, save_bgra_as_png};
    use crate::overlay_cursor::OverlayCursors;
    use crate::overlay_text::bake_text_annotations_into_bgra;
    use crate::pin_card::render_text_or_color_pin_card;
    use crate::screen::{capture_virtual_desktop, synthetic_dib_snapshot, ScreenRect};
    use crate::snap_detect::SnapContext;
    use tomoyo_core::current_process_stats;

    #[inline(never)]
    pub(crate) fn run_windows_self_test() {
        unsafe {
            let _ = windows::Win32::System::Console::AttachConsole(
                windows::Win32::System::Console::ATTACH_PARENT_PROCESS,
            );
        }
        drop(OverlayCursors::new());
        let before = current_process_stats();
        let (snap, cap_mode) = match capture_virtual_desktop() {
            Ok(s) => (s, "live-desktop"),
            Err(_) => (
                synthetic_dib_snapshot(320, 240).expect("synthetic GDI DIB fallback failed"),
                "headless-dib-fallback",
            ),
        };
        assert!(snap.width > 0 && snap.height > 0);
        let mut sctx = SnapContext::new(
            vec![ScreenRect { x: 0, y: 0, w: snap.width, h: snap.height }],
            vec![],
            snap.width,
            snap.height,
        );
        assert!(sctx.hover_at(&snap, snap.width / 2, snap.height / 2).is_some());
        let (cw, ch, mut crop) = snap
            .crop_bgra(ScreenRect { x: 0, y: 0, w: snap.width.min(160), h: snap.height.min(120) })
            .expect("crop failed");
        let mut stack = AnnotationStack::default();
        stack.push(Annotation::Rect {
            rect: ScreenRect { x: 4, y: 4, w: 40, h: 30 },
            color: COLOR_PRESETS[0],
            thickness: 3,
            filled: false,
        });
        let mut arrow = Annotation::arrow(10, 50, 70, 60, COLOR_PRESETS[2], 3);
        arrow.move_control(1, 40, 35);
        stack.push(arrow);
        stack.push(Annotation::Mosaic {
            rect: ScreenRect { x: 50, y: 10, w: 30, h: 30 },
            block: 10,
            blur: true,
        });
        stack.push(Annotation::StepNumber { cx: 90, cy: 25, number: 1, radius: 13, color: COLOR_PRESETS[3] });
        stack.push(Annotation::Text { x: 12, y: 80, text: "Tomoyo".into(), size: 16, color: COLOR_PRESETS[0], bold: false });
        render_annotations(&mut crop, cw as i32, ch as i32, 0, 0, stack.items());
        bake_text_annotations_into_bgra(&mut crop, cw as i32, ch as i32, 0, 0, stack.items());

        let tmp = std::env::temp_dir().join(format!("tomoyo_cap_test_{}.png", std::process::id()));
        save_bgra_as_png(&tmp, cw, ch, &crop).expect("PNG save failed");
        let (dw, dh, decoded) = load_png_as_bgra(&tmp).expect("PNG reload failed");
        assert_eq!((dw, dh), (cw, ch));
        assert_eq!(decoded.len(), crop.len());
        let _ = std::fs::remove_file(&tmp);
        for _ in 0..5 {
            drop(OverlayCursors::new());
        }
        let after = current_process_stats();
        let d_gdi = after.gdi_objects as i64 - before.gdi_objects as i64;
        let d_user = after.user_objects as i64 - before.user_objects as i64;
        assert_eq!(d_gdi, 0, "GDI leak in capture self-test: {d_gdi:+}");
        assert_eq!(d_user, 0, "USER leak in capture self-test: {d_user:+}");

        let text_card = render_text_or_color_pin_card("Tomoyo Pin Text Self-Test\n#2563EB", "light", 1.0)
            .expect("text pin card failed");
        assert!(text_card.width >= 240 && text_card.height >= 60);
        let color_card = render_text_or_color_pin_card("#10B981", "dark", 1.0)
            .expect("color pin card failed");
        assert_eq!((color_card.width, color_card.height), (290, 124));
        let pin_before = current_process_stats();
        for _ in 0..5 {
            let _ = render_text_or_color_pin_card("Tomoyo F3 贴图零泄露校验\nfn main() {}", "midnight", 1.0)
                .expect("repeated text pin card failed");
            let _ = render_text_or_color_pin_card("rgb(37, 99, 235)", "light", 1.0)
                .expect("repeated color pin card failed");
        }
        let pin_after = current_process_stats();
        let pin_dgdi = pin_after.gdi_objects as i64 - pin_before.gdi_objects as i64;
        let pin_duser = pin_after.user_objects as i64 - pin_before.user_objects as i64;
        assert_eq!(pin_dgdi, 0, "GDI leak in pin-card self-test: {pin_dgdi:+}");
        assert_eq!(pin_duser, 0, "USER leak in pin-card self-test: {pin_duser:+}");

        println!(
            "[OK] tomoyo-capture v{} self-test passed ({cap_mode} {}x{}, crop {}x{}, curved-arrow+blur+text+pin-card+PNG OK, GDI {d_gdi:+}/{pin_dgdi:+}, USER {d_user:+}/{pin_duser:+})",
            env!("CARGO_PKG_VERSION"),
            snap.width, snap.height, cw, ch
        );
    }
}

#[cfg(target_os = "linux")]
mod lin {
    use crate::annotate::{AnnotColor, Annotation, AnnotationStack};
    use crate::annotate_render::render_annotations;
    use crate::export::{load_png_as_bgra, save_bgra_as_png};
    use crate::linux_pin::render_text_or_color_pin_card;
    use crate::screen::{synthetic_dib_snapshot, ScreenRect};
    use tomoyo_core::current_process_stats;

    #[inline(never)]
    pub(crate) fn run_linux_self_test() {
        let before = current_process_stats();
        let snap = synthetic_dib_snapshot(320, 240).expect("synthetic snapshot failed");
        let mut sctx = crate::snap_detect::SnapContext::new(
            vec![ScreenRect { x: 10, y: 10, w: 300, h: 220 }], vec![], 320, 240,
        );
        assert!(sctx.hover_at(&snap, 50, 50).is_some());
        let rect = ScreenRect { x: 20, y: 20, w: 120, h: 90 };
        let (cw, ch, mut crop) = snap.crop_bgra(rect).expect("crop failed");
        let mut stack = AnnotationStack::default();
        stack.push(Annotation::Rect {
            rect: ScreenRect { x: 10, y: 10, w: 50, h: 40 },
            color: AnnotColor(0x3B, 0x82, 0xF6),
            thickness: 3,
            filled: false,
        });
        stack.push(Annotation::arrow(15, 15, 95, 70, AnnotColor(0xEF, 0x44, 0x44), 3));
        render_annotations(&mut crop, cw as i32, ch as i32, 0, 0, stack.items());

        let tmp = std::env::temp_dir().join(format!("tomoyo_cap_self_{}.png", std::process::id()));
        save_bgra_as_png(&tmp, cw, ch, &crop).expect("PNG save failed");
        let (dw, dh, decoded) = load_png_as_bgra(&tmp).expect("PNG reload failed");
        assert_eq!((dw, dh), (cw, ch));
        assert_eq!(decoded.len(), crop.len());
        let _ = std::fs::remove_file(&tmp);

        let text_card = render_text_or_color_pin_card("Tomoyo Pin Text Self-Test\n#2563EB", "light", 1.0)
            .expect("text pin card failed");
        assert!(text_card.width >= 240 && text_card.height >= 60);
        let color_card = render_text_or_color_pin_card("#10B981", "dark", 1.0)
            .expect("color pin card failed");
        assert_eq!((color_card.width, color_card.height), (290, 124));
        for _ in 0..5 {
            let _ = render_text_or_color_pin_card("Tomoyo F3 贴图零泄露校验\nfn main() {}", "midnight", 1.0)
                .expect("repeated text pin card failed");
            let _ = render_text_or_color_pin_card("rgb(37, 99, 235)", "light", 1.0)
                .expect("repeated color pin card failed");
        }
        let after = current_process_stats();
        let d_handles = after.handle_count as i64 - before.handle_count as i64;
        assert!(d_handles <= 2, "FD leak in Linux capture self-test: {d_handles:+}");
        println!(
            "[OK] tomoyo-capture v{} Linux self-test passed ({}x{}, crop {cw}x{ch}, snap+Pango+PNG OK, Handles {d_handles:+})",
            env!("CARGO_PKG_VERSION"), snap.width, snap.height
        );
    }
}

#[cfg(windows)]
pub(crate) use win::run_windows_self_test;
#[cfg(target_os = "linux")]
pub(crate) use lin::run_linux_self_test;
