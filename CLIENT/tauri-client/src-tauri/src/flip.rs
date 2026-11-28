use std::sync::atomic::{AtomicBool, Ordering};

static FLIP_H: AtomicBool = AtomicBool::new(false);
static FLIP_V: AtomicBool = AtomicBool::new(false);

pub fn current() -> (bool, bool) {
    (FLIP_H.load(Ordering::Relaxed), FLIP_V.load(Ordering::Relaxed))
}

#[tauri::command]
pub fn set_flip(horizontal: bool, vertical: bool) {
    FLIP_H.store(horizontal, Ordering::Relaxed);
    FLIP_V.store(vertical, Ordering::Relaxed);
}

/// Flips a packed 3-bytes-per-pixel frame (BGR or RGB) in place.
pub fn flip_in_place(buf: &mut [u8], width: usize, height: usize) {
    let (h, v) = current();
    let stride = width * 3;
    if buf.len() != stride * height || (!h && !v) {
        return;
    }
    if h {
        for row in buf.chunks_exact_mut(stride) {
            for x in 0..width / 2 {
                let (a, b) = (x * 3, (width - 1 - x) * 3);
                for c in 0..3 {
                    row.swap(a + c, b + c);
                }
            }
        }
    }
    if v {
        for y in 0..height / 2 {
            let (top, bottom) = buf.split_at_mut((height - 1 - y) * stride);
            top[y * stride..(y + 1) * stride].swap_with_slice(&mut bottom[..stride]);
        }
    }
}
