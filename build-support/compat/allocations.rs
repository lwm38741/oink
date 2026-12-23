use oink_foundation::{DeviceId, input::KeyCode as K, input_transform as stock, lite_transform as lite};
use std::{
    alloc::{GlobalAlloc, Layout, System},
    hint::black_box,
    sync::atomic::{AtomicUsize, Ordering::Relaxed},
};
struct Count;
static ALLOC: AtomicUsize = AtomicUsize::new(0);
static SIZE: AtomicUsize = AtomicUsize::new(0);
unsafe impl GlobalAlloc for Count {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOC.fetch_add(1, Relaxed);
        SIZE.fetch_add(layout.size(), Relaxed);
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
}
#[global_allocator]
static TRACK: Count = Count;
fn count(test: impl Fn() -> K) -> (usize, usize) {
    let n = ALLOC.load(Relaxed);
    let b = SIZE.load(Relaxed);
    for _ in 0..100_000 {
        assert_eq!(black_box(test()), K::RIGHT_CTRL);
    }
    (ALLOC.load(Relaxed) - n, SIZE.load(Relaxed) - b)
}
fn main() {
    let id = DeviceId([7; 32]);
    let mut new = lite::InputTransform::local_initial("macos");
    for saved in [false, true] {
        if saved {
            new.windows.keyboard.saved_custom = Some(lite::SavedCustomKeymap {
                table: new.windows.keyboard.table.clone(),
                ..Default::default()
            });
        }
        let old: stock::InputTransform = serde_json::from_value(serde_json::to_value(&new).unwrap()).unwrap();
        let orig = count(|| {
            black_box(&old)
                .resolve(id, "windows")
                .keyboard
                .map(black_box(K::RIGHT_GUI))
        });
        let updated = count(|| {
            black_box(&new)
                .resolve_ref(id, "windows")
                .keyboard
                .map(black_box(K::RIGHT_GUI))
        });
        println!(
            "100000 lookups for identical 8-entry map, saved_custom={saved}, (allocations, bytes) old={orig:?}, updated={updated:?}"
        );
    }
}
