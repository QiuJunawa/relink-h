//! The game window's boot screen before wgpu's first frame: the renderer's
//! device and pipelines take seconds to build, and winit's window sits white
//! until a frame is presented. The game's boot design (`ui_theme::draw_boot`:
//! pure black, the white wordmark, the console's last lines at the bottom
//! left, wrapping word-wise), painted with GDI and replaced by the wgpu frames
//! when the renderer starts drawing.
//!
//! When relink-h has just woven the executable, the first launch paints the
//! Relink module-loading front screen instead (`ui_theme::draw_relink_boot`):
//! pure black, `HORIZON` over `with RELINK.`, and the overall + current-mod
//! progress bars.

use std::sync::Once;

use windows_sys::Win32::Foundation::{COLORREF, HWND, RECT};
use windows_sys::Win32::Graphics::Gdi::{
    AddFontMemResourceEx, BitBlt, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, CreateCompatibleBitmap,
    CreateCompatibleDC, CreateFontW, CreateSolidBrush, DEFAULT_CHARSET, DT_CALCRECT, DT_CENTER,
    DT_LEFT, DT_NOCLIP, DT_RIGHT, DT_SINGLELINE, DT_VCENTER, DT_WORDBREAK, DeleteDC, DeleteObject,
    DrawTextW, FF_DONTCARE, FillRect, GetDC, OUT_DEFAULT_PRECIS, ReleaseDC, SRCCOPY, SelectObject,
    SetBkMode, SetTextColor, TRANSPARENT,
};
use windows_sys::Win32::UI::WindowsAndMessaging::GetClientRect;

/// The wordmark on the pure black.
const WORDMARK: COLORREF = 0x00ff_ffff;
/// The console's lines, `0x9BA1A6` in GDI's `0x00bbggrr`.
const CONSOLE: COLORREF = 0x00a6_a19b;
/// The progress bar's empty track, `0x24272B` in GDI's `0x00bbggrr`.
const TRACK: COLORREF = 0x002b_2724;

/// GDI's font table is global to the process: the bundled faces register once
/// across every paint.
static FACES: Once = Once::new();

/// What the Relink front screen shows besides the wordmark: the overall
/// resource-loading fraction and the current mod's bar (`0..=1`).
#[derive(Clone, Copy)]
pub struct RelinkBoot<'a> {
    pub overall: f32,
    pub mod_label: Option<&'a str>,
    pub mod_progress: f32,
}

fn unit(v: f32) -> f32 {
    if v.is_finite() { v.clamp(0.0, 1.0) } else { 0.0 }
}

/// Paints the client area of the window at `hwnd` black, the wordmark centred
/// and the console's last lines at the bottom left — the same look as the
/// game's `ui_theme::draw_boot`, which takes over when the renderer presents
/// its first frame. With `relink`, paints the Relink module-loading front
/// screen (`ui_theme::draw_relink_boot`) instead.
///
/// `semibold` and `mono` are the faces' TTF bytes (`Geist SemiBold`,
/// `Geist Mono`), which must outlive the process: `AddFontMemResourceEx`
/// keeps referencing them. Repainting is safe and cheap (a background thread
/// may call this as the console's lines arrive).
pub fn paint(
    hwnd: isize,
    semibold: &'static [u8],
    mono: &'static [u8],
    logs: &[String],
    relink: Option<RelinkBoot<'_>>,
) {
    let hwnd = hwnd as HWND;
    FACES.call_once(|| {
        for font in [semibold, mono] {
            let mut count = 0u32;
            // SAFETY: `font` is a `'static` slice valid for the process lifetime, and
            // `pNumFonts` (`&raw mut count`) points to writable `u32` storage.
            unsafe {
                AddFontMemResourceEx(
                    font.as_ptr().cast(),
                    font.len() as u32,
                    std::ptr::null(),
                    (&raw mut count).cast_const(),
                );
            }
        }
    });
    // SAFETY: `hwnd` is a valid window handle owned by the caller on Windows; all GDI
    // objects created below are selected out and deleted before releasing `window_dc`.
    unsafe {
        let window_dc = GetDC(hwnd);
        if window_dc.is_null() {
            return;
        }
        let mut rect = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        GetClientRect(hwnd, &mut rect);
        // Draw into a memory bitmap and copy it to the window in one blit:
        // clearing and drawing straight to the window's DC shows the blank
        // frame in between, so the screen flickers at every repaint.
        let mem = CreateCompatibleDC(window_dc);
        let bitmap = CreateCompatibleBitmap(window_dc, rect.right, rect.bottom);
        if mem.is_null() || bitmap.is_null() {
            if !bitmap.is_null() {
                let _ = DeleteObject(bitmap);
            }
            if !mem.is_null() {
                let _ = DeleteDC(mem);
            }
            let _ = ReleaseDC(hwnd, window_dc);
            return;
        }
        let old_bitmap = SelectObject(mem, bitmap);
        let hdc = mem;
        let (w, h) = (
            (rect.right - rect.left) as f32,
            (rect.bottom - rect.top) as f32,
        );
        // The pure black clear.
        let brush = CreateSolidBrush(0);
        FillRect(hdc, &rect, brush);
        let _ = DeleteObject(brush);
        // The type scale of the game's `Ui::new`: physical pixels per dp,
        // then the sizes in dp (the wordmark at `DISPLAY`, the console at
        // `MICRO` with 1.5 line heights).
        let density = (w / 1040.0).min(h / 700.0).clamp(1.0, 4.0);
        let face = |px: i32, weight: i32, name: &str| {
            let name: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
            CreateFontW(
                -px,
                0,
                0,
                0,
                weight,
                0,
                0,
                0,
                DEFAULT_CHARSET as u32,
                OUT_DEFAULT_PRECIS as u32,
                CLIP_DEFAULT_PRECIS as u32,
                CLEARTYPE_QUALITY as u32,
                FF_DONTCARE as u32,
                name.as_ptr(),
            )
        };
        SetBkMode(hdc, TRANSPARENT as i32);
        if let Some(relink) = relink {
            let w_dp = w / density;
            let h_dp = h / density;
            let (title_dp, small_dp) = (
                (w_dp / 15.0).clamp(40.0, 96.0),
                ((w_dp / 15.0).clamp(40.0, 96.0) * 0.25).clamp(11.0, 18.0),
            );
            let caption_dp = (small_dp * 0.78).clamp(10.0, 14.0);
            let caption_h_dp = caption_dp * 1.45;
            let cap_gap_dp = 4.0;
            let bar_h_dp = (h_dp / 110.0).clamp(5.0, 9.0);
            let row_gap_dp = (title_dp * 0.24).clamp(14.0, 24.0);
            let title_h_dp = title_dp * 1.45;
            let tag_gap_dp = small_dp * 0.55;
            let tag_h_dp = small_dp * 1.5;
            let logo_gap_dp = title_dp * 0.55;
            let row_h_dp = caption_h_dp + cap_gap_dp + bar_h_dp;
            let total_dp = title_h_dp + tag_gap_dp + tag_h_dp + logo_gap_dp
                + row_h_dp * 2.0
                + row_gap_dp;
            let top_dp = ((h_dp - total_dp) / 2.0).max(16.0);
            let col_w_dp = (w_dp * 0.42).clamp(220.0, 540.0);
            let col_x_dp = (w_dp - col_w_dp) / 2.0;
            let px = |dp: f32| dp * density;

            let mark = face((title_dp * density).round() as i32, 600, "Geist SemiBold");
            let old_mark = SelectObject(hdc, mark);
            SetTextColor(hdc, WORDMARK);
            let title: Vec<u16> = "HORIZON".encode_utf16().collect();
            let mut title_rect = RECT {
                left: 0,
                top: px(top_dp) as i32,
                right: w as i32,
                bottom: px(top_dp + title_h_dp) as i32,
            };
            DrawTextW(
                hdc,
                title.as_ptr(),
                title.len() as i32,
                &mut title_rect,
                DT_CENTER | DT_SINGLELINE | DT_NOCLIP | DT_VCENTER,
            );

            let tagline = face((small_dp * density).round() as i32, 400, "Geist Mono");
            let old_tagline = SelectObject(hdc, tagline);
            SetTextColor(hdc, CONSOLE);
            let tag_text: Vec<u16> = "with RELINK.".encode_utf16().collect();
            let tag_top_dp = top_dp + title_h_dp + tag_gap_dp;
            let mut tag_rect = RECT {
                left: 0,
                top: px(tag_top_dp) as i32,
                right: w as i32,
                bottom: px(tag_top_dp + tag_h_dp) as i32,
            };
            DrawTextW(
                hdc,
                tag_text.as_ptr(),
                tag_text.len() as i32,
                &mut tag_rect,
                DT_CENTER | DT_SINGLELINE | DT_NOCLIP | DT_VCENTER,
            );

            let caption_font = face((caption_dp * density).round() as i32, 400, "Geist Mono");
            let old_caption = SelectObject(hdc, caption_font);
            SetTextColor(hdc, CONSOLE);
            let mut y_dp = top_dp + title_h_dp + tag_gap_dp + tag_h_dp + logo_gap_dp;
            let rows = [
                (
                    "Overall".to_owned(),
                    unit(relink.overall),
                ),
                (
                    relink.mod_label.unwrap_or("Current mod").to_owned(),
                    unit(relink.mod_progress),
                ),
            ];
            for (label, progress) in rows {
                let label_w: Vec<u16> = label.encode_utf16().collect();
                let mut label_rect = RECT {
                    left: px(col_x_dp) as i32,
                    top: px(y_dp) as i32,
                    right: px(col_x_dp + col_w_dp) as i32,
                    bottom: px(y_dp + caption_h_dp) as i32,
                };
                DrawTextW(
                    hdc,
                    label_w.as_ptr(),
                    label_w.len() as i32,
                    &mut label_rect,
                    DT_LEFT | DT_SINGLELINE | DT_NOCLIP | DT_VCENTER,
                );
                let pct: Vec<u16> = format!("{:.0}%", progress * 100.0).encode_utf16().collect();
                let mut pct_rect = label_rect;
                DrawTextW(
                    hdc,
                    pct.as_ptr(),
                    pct.len() as i32,
                    &mut pct_rect,
                    DT_RIGHT | DT_SINGLELINE | DT_NOCLIP | DT_VCENTER,
                );
                let bar_top_dp = y_dp + caption_h_dp + cap_gap_dp;
                let bar_rect = RECT {
                    left: px(col_x_dp) as i32,
                    top: px(bar_top_dp) as i32,
                    right: px(col_x_dp + col_w_dp) as i32,
                    bottom: px(bar_top_dp + bar_h_dp) as i32,
                };
                let track_brush = CreateSolidBrush(TRACK);
                FillRect(hdc, &bar_rect, track_brush);
                let _ = DeleteObject(track_brush);
                let filled_w = px(col_w_dp * progress) as i32;
                if filled_w > 0 {
                    let fill_rect = RECT {
                        left: bar_rect.left,
                        top: bar_rect.top,
                        right: (bar_rect.left + filled_w).min(bar_rect.right),
                        bottom: bar_rect.bottom,
                    };
                    let fill_brush = CreateSolidBrush(WORDMARK);
                    FillRect(hdc, &fill_rect, fill_brush);
                    let _ = DeleteObject(fill_brush);
                }
                y_dp += row_h_dp + row_gap_dp;
            }
            let _ = old_tagline;
            let _ = old_caption;
            SelectObject(hdc, old_mark);
            let _ = DeleteObject(mark);
            let _ = DeleteObject(tagline);
            let _ = DeleteObject(caption_font);
        } else {
            let size = ((w / density / 16.0).clamp(40.0, 96.0) * density).round();
            let line = 11.0 * density * 1.5;
            let pad = 16.0 * density;
            // The wordmark with its tagline, centred.
            let small = (size * 0.25).clamp(11.0 * density, 18.0 * density);
            let block = size * 1.45 + small * 0.6 + small * 1.5;
            let top = (h - block) / 2.0;
            let mark = face(size as i32, 600, "Geist SemiBold");
            let old_mark = SelectObject(hdc, mark);
            SetTextColor(hdc, WORDMARK);
            let text: Vec<u16> = "Horizon".encode_utf16().collect();
            let mut mark_rect = RECT {
                left: 0,
                top: top as i32,
                right: w as i32,
                bottom: (top + size * 1.45) as i32,
            };
            DrawTextW(
                hdc,
                text.as_ptr(),
                text.len() as i32,
                &mut mark_rect,
                DT_CENTER | DT_SINGLELINE | DT_NOCLIP | DT_VCENTER,
            );
            let tagline = face(small as i32, 400, "Geist Mono");
            let old_tagline = SelectObject(hdc, tagline);
            SetTextColor(hdc, CONSOLE);
            let tagline_text: Vec<u16> =
                "Rust based minecraft client".encode_utf16().collect();
            let tagline_top = top + size * 1.45 + small * 0.6;
            let mut tagline_rect = RECT {
                left: 0,
                top: tagline_top as i32,
                right: w as i32,
                bottom: (tagline_top + small * 1.5) as i32,
            };
            DrawTextW(
                hdc,
                tagline_text.as_ptr(),
                tagline_text.len() as i32,
                &mut tagline_rect,
                DT_CENTER | DT_SINGLELINE | DT_NOCLIP | DT_VCENTER,
            );
            // The console's last lines at the bottom left, the newest at the
            // bottom: long lines wrap word-wise and the block grows upwards, as
            // the game's `draw_boot_log` draws it (capped at 24 sub-lines).
            let console = face(line as i32, 400, "Geist Mono");
            let old_console = SelectObject(hdc, console);
            SetTextColor(hdc, CONSOLE);
            let max_rows = (((h - pad) / line) as usize).clamp(1, 24);
            let mut y = h - pad;
            let mut drawn = 0;
            'lines: for text in logs.iter().rev() {
                if text.is_empty() {
                    continue;
                }
                let wide: Vec<u16> = text.encode_utf16().collect();
                // The wrapped height, measured without drawing (DT_CALCRECT);
                // every row is the face's cell height, `line`.
                let mut rect = RECT {
                    left: pad as i32,
                    top: 0,
                    right: (pad + w / 2.0) as i32,
                    bottom: 0,
                };
                DrawTextW(
                    hdc,
                    wide.as_ptr(),
                    wide.len() as i32,
                    &mut rect,
                    DT_LEFT | DT_WORDBREAK | DT_CALCRECT,
                );
                let height = rect.bottom.max(line as i32);
                let rows = ((height as f32 / line).ceil() as usize).max(1);
                // The block may only grow past the top before anything is drawn
                // (a newest line wider than the whole screen on a tiny window);
                // once something is there, older lines stop.
                if drawn + rows > max_rows && drawn > 0 {
                    break 'lines;
                }
                rect.top = ((y - height as f32).max(0.0)) as i32;
                rect.bottom = y as i32;
                DrawTextW(
                    hdc,
                    wide.as_ptr(),
                    wide.len() as i32,
                    &mut rect,
                    DT_LEFT | DT_WORDBREAK,
                );
                y -= height as f32;
                drawn += rows;
            }
            // The DC's own font back: old_tagline is `mark` and old_console is `tagline`, so restoring
            // them in turn left `tagline` selected, and DeleteObject refuses a selected font (one
            // leaked a paint).
            let _ = (old_tagline, old_console);
            SelectObject(hdc, old_mark);
            let _ = DeleteObject(mark);
            let _ = DeleteObject(tagline);
            let _ = DeleteObject(console);
        }
        // The finished frame reaches the window as one copy.
        BitBlt(
            window_dc,
            rect.left,
            rect.top,
            rect.right - rect.left,
            rect.bottom - rect.top,
            hdc,
            rect.left,
            rect.top,
            SRCCOPY,
        );
        SelectObject(hdc, old_bitmap);
        let _ = DeleteObject(bitmap);
        let _ = DeleteDC(hdc);
        let _ = ReleaseDC(hwnd, window_dc);
    }
}