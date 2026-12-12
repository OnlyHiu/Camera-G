//! T3：Windows 系统缩略图（IShellItemImageFactory）。
//!
//! 借用系统已装的 HEIF / RAW / 视频解码器，不往包里塞解码器。

use std::path::Path;

use windows::Win32::Foundation::SIZE;
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, DeleteDC, DeleteObject, GetDIBits, GetObjectW, BITMAP, BITMAPINFO,
    BITMAPINFOHEADER, HBITMAP, HGDIOBJ, BI_RGB, DIB_RGB_COLORS,
};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows::Win32::UI::Shell::{
    IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF, SIIGBF_BIGGERSIZEOK,
    SIIGBF_THUMBNAILONLY,
};
use windows::core::HSTRING;

pub fn system_thumbnail(path: &Path, width: u32) -> Option<Vec<u8>> {
    let os = path.as_os_str().to_os_string();
    let (tx, rx) = std::sync::mpsc::channel();

    std::thread::spawn(move || {
        let result = unsafe { render(&os, width) };
        let _ = tx.send(result);
    });

    // 系统缩略图处理器偶尔会卡住（缺解码器、网络盘、损坏文件）。
    // 只等 3 秒，超时就当没有——绝不让一个文件拖住整条缩略图队列。
    rx.recv_timeout(std::time::Duration::from_secs(3))
        .ok()
        .flatten()
}

unsafe fn render(os: &std::ffi::OsStr, width: u32) -> Option<Vec<u8>> {
    // 每个线程都要自己初始化 COM；MTA 已被别的组件占用时也能继续用
    let hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    let should_uninit = hr.is_ok();

    let result = (|| -> Option<Vec<u8>> {
        let hpath = HSTRING::from(os);
        let item: IShellItemImageFactory = SHCreateItemFromParsingName(&hpath, None).ok()?;
        let flags = SIIGBF(SIIGBF_THUMBNAILONLY.0 | SIIGBF_BIGGERSIZEOK.0);
        let size = SIZE {
            cx: width as i32,
            cy: width as i32,
        };
        let bitmap = item.GetImage(size, flags).ok()?;
        let jpeg = bitmap_to_jpeg(bitmap, width);
        let _ = DeleteObject(HGDIOBJ(bitmap.0));
        jpeg
    })();

    if should_uninit {
        CoUninitialize();
    }
    result
}

unsafe fn bitmap_to_jpeg(bitmap: HBITMAP, width: u32) -> Option<Vec<u8>> {
    let mut bm: BITMAP = std::mem::zeroed();
    let got = GetObjectW(
        HGDIOBJ(bitmap.0),
        std::mem::size_of::<BITMAP>() as i32,
        Some(&mut bm as *mut BITMAP as *mut std::ffi::c_void),
    );
    if got == 0 || bm.bmWidth <= 0 || bm.bmHeight <= 0 {
        return None;
    }

    let w = bm.bmWidth as u32;
    let h = bm.bmHeight as u32;
    if w > 8192 || h > 8192 {
        return None;
    }

    let mut info: BITMAPINFO = std::mem::zeroed();
    info.bmiHeader = BITMAPINFOHEADER {
        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: bm.bmWidth,
        biHeight: -bm.bmHeight, // 负高度 = 自上而下
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB.0,
        ..std::mem::zeroed()
    };

    let mut buf = vec![0u8; (w as usize) * (h as usize) * 4];
    let hdc = CreateCompatibleDC(None);
    let lines = GetDIBits(
        hdc,
        bitmap,
        0,
        h,
        Some(buf.as_mut_ptr() as *mut std::ffi::c_void),
        &mut info,
        DIB_RGB_COLORS,
    );
    let _ = DeleteDC(hdc);
    if lines == 0 {
        return None;
    }

    // BGRA → RGB
    let mut rgb = vec![0u8; (w as usize) * (h as usize) * 3];
    for i in 0..(w as usize) * (h as usize) {
        rgb[i * 3] = buf[i * 4 + 2];
        rgb[i * 3 + 1] = buf[i * 4 + 1];
        rgb[i * 3 + 2] = buf[i * 4];
    }

    let img = image::RgbImage::from_raw(w, h, rgb)?;
    super::decode::resize_encode(image::DynamicImage::ImageRgb8(img), width).ok()
}
