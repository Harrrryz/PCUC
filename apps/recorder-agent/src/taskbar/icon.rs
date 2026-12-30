//! 把数字画成任务栏图标。

/// 透明背景上的文字，每个像素是 0xAARRGGBB，从上到下排列。
#[cfg(windows)]
pub fn draw_text(text: &str, size: i32, color: u32) -> anyhow::Result<Vec<u32>> {
    use anyhow::ensure;
    use windows::{
        core::w,
        Win32::{
            Foundation::{COLORREF, RECT},
            Graphics::Gdi::{
                CreateCompatibleDC, CreateDIBSection, CreateFontW, CreateSolidBrush, DeleteDC, DeleteObject, FillRect,
                GdiFlush, SelectObject, SetBkMode, SetTextColor, TextOutW, ANTIALIASED_QUALITY, BITMAPINFO,
                BITMAPINFOHEADER, DIB_RGB_COLORS, FW_SEMIBOLD, TRANSPARENT,
            },
        },
    };

    /// 数字的高度大约是字号的七成，字号比图标大一些才能填满。
    const FONT_SCALE: f64 = 1.35;
    const MIN_FONT_HEIGHT: i32 = 6;
    /// 三位数用正常字宽会很矮，压窄一些更清楚。
    const NARROW_SCALE: f64 = 1.1;

    let letters = text.encode_utf16().collect::<Vec<_>>();
    let canvas = size * 3;
    let is_narrow = letters.len() > 2;
    let create_font = |height: i32| unsafe {
        // 宽度为 0 表示按字体本来的比例。
        let width = if is_narrow { (height * 3 / 10).max(1) } else { 0 };
        CreateFontW(-height, width, 0, 0, FW_SEMIBOLD.0 as i32, 0, 0, 0, 0, 0, 0, ANTIALIASED_QUALITY.0 as u32, 0, w!("Segoe UI"))
    };
    unsafe {
        let context = CreateCompatibleDC(None);
        ensure!(!context.is_invalid(), "CreateCompatibleDC failed");
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: canvas,
                biHeight: -canvas,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        let bitmap = match CreateDIBSection(context, &info, DIB_RGB_COLORS, &mut bits, None, 0) {
            Ok(bitmap) => bitmap,
            Err(error) => {
                let _ = DeleteDC(context);
                return Err(error.into());
            }
        };
        let old_bitmap = SelectObject(context, bitmap);

        SetBkMode(context, TRANSPARENT);
        SetTextColor(context, COLORREF(0x00FF_FFFF));
        let background = CreateSolidBrush(COLORREF(0));
        let mut height = (f64::from(size) * if is_narrow { NARROW_SCALE } else { FONT_SCALE }) as i32;
        // 小字号的实际宽度和按比例算的差得多，画出来放不下就再小一号。
        let icon = loop {
            FillRect(context, &RECT { left: 0, top: 0, right: canvas, bottom: canvas }, background);
            let font = create_font(height);
            let old_font = SelectObject(context, font);
            let _ = TextOutW(context, size / 2, size / 2, &letters);
            let _ = GdiFlush();
            SelectObject(context, old_font);
            let _ = DeleteObject(font);
            // SAFETY: 位图是 canvas × canvas 个 32 位像素，还没有释放。
            let pixels = std::slice::from_raw_parts(bits.cast::<u32>(), (canvas * canvas) as usize);
            match center(pixels, canvas as usize, size as usize, color) {
                Some(icon) => break icon,
                None if height > MIN_FONT_HEIGHT => height -= 1,
                None => break vec![0; (size * size) as usize],
            }
        };
        let _ = DeleteObject(background);
        SelectObject(context, old_bitmap);
        let _ = DeleteObject(bitmap);
        let _ = DeleteDC(context);
        Ok(icon)
    }
}

/// 字体上下留白不对称，按实际画出来的范围居中；白字的亮度就是不透明度。放不下时返回空。
#[cfg(windows)]
fn center(pixels: &[u32], canvas: usize, size: usize, color: u32) -> Option<Vec<u32>> {
    let alpha = |x: usize, y: usize| pixels[y * canvas + x] & 0xFF;
    let drawn = (0..canvas * canvas).map(|index| (index % canvas, index / canvas)).filter(|&(x, y)| alpha(x, y) > 0);
    let (mut left, mut top, mut right, mut bottom) = (canvas, canvas, 0, 0);
    for (x, y) in drawn {
        (left, top, right, bottom) = (left.min(x), top.min(y), right.max(x + 1), bottom.max(y + 1));
    }
    let mut icon = vec![0; size * size];
    if right == 0 {
        return Some(icon);
    }
    let (width, height) = (right - left, bottom - top);
    if width > size || height > size {
        return None;
    }
    let (offset_x, offset_y) = ((size - width) / 2, (size - height) / 2);
    for y in 0..height {
        for x in 0..width {
            icon[(y + offset_y) * size + x + offset_x] = alpha(left + x, top + y) << 24 | color & 0x00FF_FFFF;
        }
    }
    Some(icon)
}
