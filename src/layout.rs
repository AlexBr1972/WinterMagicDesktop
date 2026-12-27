//! Physical pixels in the Windows virtual desktop. The primary display starts
//! at (0, 0); other displays may have negative coordinates or gaps between them.

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Rect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

impl Rect {
    pub fn new(left: i32, top: i32, right: i32, bottom: i32) -> Option<Self> {
        (left < right && top < bottom).then_some(Self {
            left,
            top,
            right,
            bottom,
        })
    }

    pub fn origin(self) -> (i32, i32) {
        (self.left, self.top)
    }

    pub fn size(self) -> (u32, u32) {
        (
            self.left.abs_diff(self.right),
            self.top.abs_diff(self.bottom),
        )
    }

    /// Like Win32 RECT, the right and bottom edges are exclusive.
    pub fn local_pixel(self, x: i32, y: i32) -> Option<(u32, u32)> {
        ((self.left..self.right).contains(&x) && (self.top..self.bottom).contains(&y))
            .then(|| (self.left.abs_diff(x), self.top.abs_diff(y)))
    }

    fn union(self, other: Self) -> Self {
        Self {
            left: self.left.min(other.left),
            top: self.top.min(other.top),
            right: self.right.max(other.right),
            bottom: self.bottom.max(other.bottom),
        }
    }
}

#[derive(Debug)]
pub struct Layout {
    monitors: Vec<Rect>,
    bounds: Rect,
}

impl Layout {
    pub fn new(monitors: Vec<Rect>) -> Option<Self> {
        let bounds = monitors.iter().copied().reduce(Rect::union)?;
        Some(Self { monitors, bounds })
    }

    pub fn monitors(&self) -> &[Rect] {
        &self.monitors
    }

    /// Includes empty space between monitors. Use individual rects for hit testing.
    pub fn bounds(&self) -> Rect {
        self.bounds
    }
}
