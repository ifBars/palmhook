//! Pictures companion mods ask to show over the title's, per owner and
//! layer, with a generation that changes on every update. A runtime's
//! presenter reads them ([`any`] is one atomic load) and reports the
//! presented size with [`set_display_size`].

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

/// Layers per owner.
pub const LAYERS: u32 = 4;
/// Largest picture accepted, each way.
pub const MAX_SIDE: u32 = 4096;

/// A premultiplied RGBA8 picture placed at `x, y` on the presented one.
#[derive(Debug)]
pub struct Picture {
    pub owner: u32,
    pub layer: u32,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    /// Rows packed, `width * 4` bytes each.
    pub pixels: Vec<u8>,
    /// The generation that made it; a presenter uploads a picture once.
    pub generation: u64,
}

static PICTURES: Mutex<Vec<Arc<Picture>>> = Mutex::new(Vec::new());
static GENERATION: AtomicU64 = AtomicU64::new(0);
/// How many pictures are shown, so an idle present needs no lock.
static SHOWN: AtomicU64 = AtomicU64::new(0);
/// The presented picture's size, `width << 32 | height`; 0 before the first present.
static DISPLAY: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, PartialEq, Eq)]
pub enum Refused {
    Layer,
    Size,
    Pixels,
}

/// Show `pixels` (rows `stride` bytes apart) for `owner` on `layer`,
/// replacing what that layer showed. `None` hides the layer.
///
/// # Safety
/// For `Some`, `pixels` points at `height` rows of `stride` bytes.
pub unsafe fn submit(
    owner: u32,
    layer: u32,
    picture: Option<(*const u8, u32, u32, u32)>,
    x: i32,
    y: i32,
) -> Result<(), Refused> {
    if layer >= LAYERS {
        return Err(Refused::Layer);
    }
    let generation = GENERATION.load(Ordering::Acquire) + 1;
    let next = match picture {
        None => None,
        Some((pixels, width, height, stride)) => {
            if width == 0 || height == 0 || width > MAX_SIDE || height > MAX_SIDE {
                return Err(Refused::Size);
            }
            let row = width as usize * 4;
            if pixels.is_null() || (stride as usize) < row {
                return Err(Refused::Pixels);
            }
            let mut packed = Vec::with_capacity(row * height as usize);
            for r in 0..height as usize {
                // SAFETY: the caller's rows, `stride` apart, `row` bytes used.
                let src =
                    unsafe { std::slice::from_raw_parts(pixels.add(r * stride as usize), row) };
                packed.extend_from_slice(src);
            }
            Some(Arc::new(Picture {
                owner,
                layer,
                x,
                y,
                width,
                height,
                pixels: packed,
                generation,
            }))
        }
    };
    let mut all = PICTURES.lock().unwrap_or_else(|e| e.into_inner());
    all.retain(|p| (p.owner, p.layer) != (owner, layer));
    if let Some(p) = next {
        all.push(p);
        all.sort_by_key(|p| (p.owner, p.layer));
    }
    SHOWN.store(all.len() as u64, Ordering::Release);
    GENERATION.fetch_add(1, Ordering::AcqRel);
    Ok(())
}

/// Whether any picture is shown: one atomic load.
pub fn any() -> bool {
    SHOWN.load(Ordering::Acquire) != 0
}

/// Changes on every submit.
pub fn generation() -> u64 {
    GENERATION.load(Ordering::Acquire)
}

/// Every picture to show, in drawing order.
pub fn current() -> Vec<Arc<Picture>> {
    PICTURES.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

pub fn clear_owner(owner: u32) {
    let mut all = PICTURES.lock().unwrap_or_else(|e| e.into_inner());
    let before = all.len();
    all.retain(|p| p.owner != owner);
    if all.len() != before {
        SHOWN.store(all.len() as u64, Ordering::Release);
        GENERATION.fetch_add(1, Ordering::AcqRel);
    }
}

pub fn set_display_size(width: u32, height: u32) {
    DISPLAY.store(
        u64::from(width) << 32 | u64::from(height),
        Ordering::Relaxed,
    );
}

pub fn display_size() -> Option<(u32, u32)> {
    let v = DISPLAY.load(Ordering::Relaxed);
    (v != 0).then_some(((v >> 32) as u32, v as u32))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layers_replace_hide_and_sort() {
        let red = [255u8, 0, 0, 255, 0, 0, 0, 0];
        let before = generation();
        // A 1x2 picture with a 4-byte stride, then a 2x1 one.
        unsafe { submit(5, 1, Some((red.as_ptr(), 1, 2, 4)), 10, 20) }.unwrap();
        unsafe { submit(5, 0, Some((red.as_ptr(), 2, 1, 8)), 0, 0) }.unwrap();
        assert!(generation() >= before + 2);
        assert!(any());
        let all = current();
        let mine: Vec<_> = all.iter().filter(|p| p.owner == 5).collect();
        assert_eq!(mine.iter().map(|p| p.layer).collect::<Vec<_>>(), vec![0, 1]);
        assert_eq!(mine[1].pixels, vec![255, 0, 0, 255, 0, 0, 0, 0]);
        unsafe { submit(5, 0, None, 0, 0) }.unwrap();
        assert_eq!(current().iter().filter(|p| p.owner == 5).count(), 1);
        assert_eq!(unsafe { submit(5, 9, None, 0, 0) }, Err(Refused::Layer));
        assert_eq!(
            unsafe { submit(5, 0, Some((red.as_ptr(), 4, 1, 4)), 0, 0) },
            Err(Refused::Pixels),
            "stride shorter than a row"
        );
        assert_eq!(
            unsafe { submit(5, 0, Some((red.as_ptr(), MAX_SIDE + 1, 1, 4)), 0, 0) },
            Err(Refused::Size)
        );
        clear_owner(5);
        assert!(current().iter().all(|p| p.owner != 5));
    }
}
