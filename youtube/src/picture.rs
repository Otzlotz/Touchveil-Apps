//! The picture that goes to Touchveil (RGBA), put together from Electron's BGRA bitmaps.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

pub struct Picture {
    width: usize,
    height: usize,
    pixels: Vec<u8>,
}

impl Picture {
    /// Black.
    pub fn new(width: u32, height: u32) -> Self {
        let (width, height) = (width as usize, height as usize);
        Self {
            width,
            height,
            pixels: [0, 0, 0, 255].repeat(width * height),
        }
    }

    pub fn pixels(&self) -> &[u8] {
        &self.pixels
    }

    pub fn stride(&self) -> usize {
        self.width * 4
    }

    pub fn fill(&mut self, r: Rect, [red, green, blue]: [u8; 3]) {
        let (x0, x1) = span(r.x, r.w, self.width);
        let (y0, y1) = span(r.y, r.h, self.height);
        for y in y0..y1 {
            let row = y * self.width * 4;
            for px in self.pixels[row + x0 * 4..row + x1 * 4].chunks_exact_mut(4) {
                px.copy_from_slice(&[red, green, blue, 255]);
            }
        }
    }

    /// Copies `dirty` of a BGRA bitmap of `size` whose top left corner lies at `at`; cut
    /// off at the picture's edges.
    pub fn draw_bgra(
        &mut self,
        bitmap: &[u8],
        size: (u32, u32),
        at: (u32, u32),
        dirty: Rect,
    ) -> Result<(), String> {
        let (bw, bh) = (size.0 as usize, size.1 as usize);
        if bitmap.len() < bw * bh * 4 {
            return Err(format!(
                "bitmap: {} bytes, {bw}x{bh} needs {}",
                bitmap.len(),
                bw * bh * 4
            ));
        }
        let (left, top) = (at.0 as usize, at.1 as usize);
        let (x0, x1) = span(dirty.x, dirty.w, bw.min(self.width.saturating_sub(left)));
        let (y0, y1) = span(dirty.y, dirty.h, bh.min(self.height.saturating_sub(top)));
        for y in y0..y1 {
            let src = &bitmap[(y * bw + x0) * 4..(y * bw + x1) * 4];
            let start = (y + top) * self.width + left;
            let dst = &mut self.pixels[(start + x0) * 4..(start + x1) * 4];
            for (d, s) in dst.chunks_exact_mut(4).zip(src.chunks_exact(4)) {
                d.copy_from_slice(&[s[2], s[1], s[0], 255]);
            }
        }
        Ok(())
    }
}

/// `start..start + len`, cut off at `end`.
fn span(start: u32, len: u32, end: usize) -> (usize, usize) {
    let start = (start as usize).min(end);
    (start, (start + len as usize).min(end))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(p: &Picture, x: usize, y: usize) -> [u8; 4] {
        let i = (y * p.width + x) * 4;
        p.pixels[i..i + 4].try_into().unwrap()
    }

    const ALL: Rect = Rect {
        x: 0,
        y: 0,
        w: 9,
        h: 9,
    };

    #[test]
    fn bgra_becomes_opaque_rgba_at_its_place() {
        let mut p = Picture::new(4, 2);
        let bitmap = [[1u8, 2, 3, 0]; 4].concat(); // 2x2
        p.draw_bgra(&bitmap, (2, 2), (1, 0), ALL).unwrap();
        assert_eq!(at(&p, 0, 0), [0, 0, 0, 255]);
        assert_eq!(at(&p, 1, 0), [3, 2, 1, 255]);
        assert_eq!(at(&p, 2, 1), [3, 2, 1, 255]);
        assert_eq!(at(&p, 3, 1), [0, 0, 0, 255]);
    }

    #[test]
    fn only_the_dirty_part_changes() {
        let mut p = Picture::new(2, 2);
        let dirty = Rect {
            x: 1,
            y: 1,
            w: 1,
            h: 1,
        };
        p.draw_bgra(&[9u8; 16], (2, 2), (0, 0), dirty).unwrap();
        assert_eq!(at(&p, 0, 0), [0, 0, 0, 255]);
        assert_eq!(at(&p, 1, 1), [9, 9, 9, 255]);
    }

    #[test]
    fn what_does_not_fit_is_cut_off() {
        let mut p = Picture::new(2, 2);
        p.draw_bgra(&[7u8; 4 * 9], (3, 3), (1, 1), ALL).unwrap();
        assert_eq!(at(&p, 1, 1), [7, 7, 7, 255]);
        p.draw_bgra(&[8u8; 4], (1, 1), (5, 5), ALL).unwrap();
        p.fill(ALL, [1, 2, 3]);
        assert_eq!(at(&p, 1, 1), [1, 2, 3, 255]);
        assert!(p.draw_bgra(&[0u8; 4], (2, 2), (0, 0), ALL).is_err());
    }
}
