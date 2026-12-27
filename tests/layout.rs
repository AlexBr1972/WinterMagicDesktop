use winter_magic_desktop::layout::{Layout, Rect};

#[test]
fn left_and_upper_monitors_expand_the_virtual_desktop() {
    let main = Rect::new(0, 0, 1920, 1080).unwrap();
    let other = Rect::new(-1280, -200, 0, 824).unwrap();
    let layout = Layout::new(vec![main, other]).unwrap();
    assert_eq!(layout.bounds().origin(), (-1280, -200));
    assert_eq!(layout.bounds().size(), (3200, 1280));
    assert_eq!(other.local_pixel(-1, 0), Some((1279, 200)));
    assert_eq!(other.local_pixel(0, 0), None);
    assert_eq!(main.local_pixel(0, 0), Some((0, 0)));
    assert_eq!(main.local_pixel(10, 1080), None);
    assert!(
        layout
            .monitors()
            .iter()
            .all(|r| r.local_pixel(-100, 900).is_none())
    );
}

#[test]
fn empty_layout_and_invalid_rectangles_are_rejected() {
    assert!(Layout::new(vec![]).is_none());
    assert!(Rect::new(5, 0, 5, 100).is_none());
    assert!(Rect::new(0, 0, 1, -1).is_none());
}

#[test]
fn signed_coordinate_range_does_not_overflow() {
    let rect = Rect::new(i32::MIN, -1, i32::MAX, 1).unwrap();
    assert_eq!(rect.size(), (u32::MAX, 2));
    assert_eq!(rect.local_pixel(i32::MAX - 1, 0), Some((u32::MAX - 1, 1)));
}
