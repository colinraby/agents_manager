//! Draws the menu bar item: one dot per agent and a red count of agents
//! waiting on feedback. The caller groups the dots by state, so the lit ones
//! sit together on the right. The point is to read the team without opening
//! anything.
//!
//! A red dot is waiting on feedback and a blue one is working. A dot half
//! filled with the same blue has finished and waits for review: the agent's
//! half is done, the person's is not. An empty ring is dormant.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dot {
    Waiting,
    Working,
    /// Finished, and the result waits for the person's review.
    Review,
    /// Finished and reviewed: dormant.
    NotWorking,
    Open,
}

/// Pixels per point. The menu bar shows the image 18 points tall.
const SCALE: f32 = 3.0;
const HEIGHT_PT: f32 = 18.0;
const DOT_PT: f32 = 7.5;
const GAP_PT: f32 = 3.0;
const PAD_PT: f32 = 2.0;
const CELL_PT: f32 = 1.35;
/// Past this many desks the item shows three counts instead of a dot each.
pub const MAX_DOTS: usize = 12;

type Rgb = [u8; 3];

struct Palette {
    waiting: Rgb,
    working: Rgb,
    idle: Rgb,
    open: Rgb,
}

fn palette(dark: bool) -> Palette {
    if dark {
        Palette { waiting: [0xe0, 0x57, 0x4b], working: [0x9f, 0xb7, 0xda], idle: [0xa9, 0xa1, 0x90], open: [0x6b, 0x65, 0x57] }
    } else {
        Palette { waiting: [0xa3, 0x24, 0x1c], working: [0x1f, 0x35, 0x57], idle: [0x5f, 0x59, 0x4c], open: [0xa8, 0x9f, 0x8a] }
    }
}

const DIGITS: [[u8; 7]; 10] = [
    [0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110],
    [0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
    [0b01110, 0b10001, 0b00001, 0b00010, 0b00100, 0b01000, 0b11111],
    [0b11110, 0b00001, 0b00001, 0b01110, 0b00001, 0b00001, 0b11110],
    [0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010],
    [0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110],
    [0b00110, 0b01000, 0b10000, 0b11110, 0b10001, 0b10001, 0b01110],
    [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000],
    [0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110],
    [0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00010, 0b01100],
];

struct Canvas {
    pixels: Vec<u8>,
    width: u32,
    height: u32,
}

impl Canvas {
    fn new(width_pt: f32) -> Self {
        let width = (width_pt * SCALE).ceil().max(1.0) as u32;
        let height = (HEIGHT_PT * SCALE) as u32;
        Canvas { pixels: vec![0; (width * height * 4) as usize], width, height }
    }

    fn blend(&mut self, x: i32, y: i32, color: Rgb, alpha: f32) {
        if x < 0 || y < 0 || x >= self.width as i32 || y >= self.height as i32 || alpha <= 0.0 {
            return;
        }
        let i = ((y as u32 * self.width + x as u32) * 4) as usize;
        let existing = self.pixels[i + 3] as f32 / 255.0;
        let out = alpha + existing * (1.0 - alpha);
        for c in 0..3 {
            let mixed = (color[c] as f32 * alpha + self.pixels[i + c] as f32 * existing * (1.0 - alpha)) / out;
            self.pixels[i + c] = mixed.round() as u8;
        }
        self.pixels[i + 3] = (out * 255.0).round() as u8;
    }

    /// A filled disc, or a ring when `inner_pt` is above zero. Edges are
    /// smoothed by sampling each pixel nine times.
    fn disc(&mut self, cx_pt: f32, r_pt: f32, inner_pt: f32, color: Rgb) {
        self.shape(cx_pt, r_pt, inner_pt, false, color);
    }

    /// A ring whose left half is filled in when `half` is true.
    fn shape(&mut self, cx_pt: f32, r_pt: f32, inner_pt: f32, half: bool, color: Rgb) {
        let (cx, cy) = (cx_pt * SCALE, HEIGHT_PT * SCALE / 2.0);
        let (outer, inner) = (r_pt * SCALE, inner_pt * SCALE);
        let reach = outer.ceil() as i32 + 1;
        for y in (cy as i32 - reach)..=(cy as i32 + reach) {
            for x in (cx as i32 - reach)..=(cx as i32 + reach) {
                let mut hits = 0;
                for sy in 0..3 {
                    for sx in 0..3 {
                        let px = x as f32 + (sx as f32 + 0.5) / 3.0 - cx;
                        let py = y as f32 + (sy as f32 + 0.5) / 3.0 - cy;
                        let d = (px * px + py * py).sqrt();
                        if d <= outer && (d >= inner || (half && px <= 0.0)) {
                            hits += 1;
                        }
                    }
                }
                self.blend(x, y, color, hits as f32 / 9.0);
            }
        }
    }

    fn dot(&mut self, cx_pt: f32, dot: Dot, p: &Palette) {
        let r = DOT_PT / 2.0;
        match dot {
            Dot::Waiting => self.disc(cx_pt, r, 0.0, p.waiting),
            Dot::Working => self.disc(cx_pt, r, 0.0, p.working),
            Dot::Review => self.shape(cx_pt, r, r - 1.5, true, p.working),
            Dot::NotWorking => self.disc(cx_pt, r, r - 1.7, p.idle),
            Dot::Open => self.disc(cx_pt, r, r - 0.9, p.open),
        }
    }

    /// Draws a number and returns the x position just past it, in points.
    fn number(&mut self, x_pt: f32, value: usize, color: Rgb) -> f32 {
        let cell = (CELL_PT * SCALE).round().max(1.0) as i32;
        let top = ((HEIGHT_PT * SCALE) as i32 - cell * 7) / 2;
        let mut x = (x_pt * SCALE).round() as i32;
        for ch in value.min(99).to_string().bytes() {
            let glyph = DIGITS[(ch - b'0') as usize];
            for (row, bits) in glyph.iter().enumerate() {
                for col in 0..5 {
                    if bits & (0b10000 >> col) != 0 {
                        for dy in 0..cell {
                            for dx in 0..cell {
                                self.blend(x + col * cell + dx, top + row as i32 * cell + dy, color, 1.0);
                            }
                        }
                    }
                }
            }
            x += cell * 6;
        }
        x as f32 / SCALE
    }
}

fn number_width_pt(value: usize) -> f32 {
    let cell = (CELL_PT * SCALE).round().max(1.0);
    value.min(99).to_string().len() as f32 * cell * 6.0 / SCALE
}

/// Returns RGBA pixels with their width and height.
pub fn render(dots: &[Dot], dark: bool) -> (Vec<u8>, u32, u32) {
    let p = palette(dark);
    let count = |kind: Dot| dots.iter().filter(|d| **d == kind).count();
    let waiting = count(Dot::Waiting);
    let step = DOT_PT + GAP_PT;

    let canvas = if dots.len() <= MAX_DOTS {
        // An empty office still needs something to click.
        let placeholder = [Dot::Open; 1];
        let shown: &[Dot] = if dots.is_empty() { &placeholder } else { dots };
        let dots_width = shown.len() as f32 * step - GAP_PT;
        let count_width = if waiting > 0 { GAP_PT + 1.0 + number_width_pt(waiting) } else { 0.0 };
        let mut canvas = Canvas::new(PAD_PT * 2.0 + dots_width + count_width);
        for (i, dot) in shown.iter().enumerate() {
            canvas.dot(PAD_PT + DOT_PT / 2.0 + i as f32 * step, *dot, &p);
        }
        if waiting > 0 {
            canvas.number(PAD_PT + dots_width + GAP_PT + 1.0, waiting, p.waiting);
        }
        canvas
    } else {
        // Too many desks for a dot each: one dot and a count per state.
        let groups = [
            (Dot::Waiting, waiting, p.waiting),
            (Dot::Working, count(Dot::Working), p.working),
            (Dot::Review, count(Dot::Review), p.working),
            (Dot::NotWorking, count(Dot::NotWorking), p.idle),
        ];
        let width: f32 = groups.iter().map(|(_, n, _)| DOT_PT + 2.0 + number_width_pt(*n) + GAP_PT).sum();
        let mut canvas = Canvas::new(PAD_PT * 2.0 + width);
        let mut x = PAD_PT;
        for (dot, n, color) in groups {
            canvas.dot(x + DOT_PT / 2.0, dot, &p);
            x = canvas.number(x + DOT_PT + 2.0, n, color) + GAP_PT;
        }
        canvas
    };
    (canvas.pixels, canvas.width, canvas.height)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_image_is_18_points_tall_and_grows_with_the_desks() {
        let (two, w2, h) = render(&[Dot::Working, Dot::Open], false);
        let (five, w5, _) = render(&[Dot::Waiting, Dot::Working, Dot::Working, Dot::NotWorking, Dot::Open], false);
        assert_eq!(h, 54);
        assert!(w5 > w2);
        assert_eq!(two.len() as u32, w2 * h * 4);
        assert!(five.chunks(4).any(|px| px[3] > 0));
    }

    #[test]
    fn a_waiting_agent_adds_a_red_count() {
        let (_, without, _) = render(&[Dot::Working, Dot::Working], false);
        let (pixels, with, _) = render(&[Dot::Waiting, Dot::Working], false);
        assert!(with > without);
        assert!(pixels.chunks(4).any(|px| px[..3] == [0xa3, 0x24, 0x1c] && px[3] == 255));
    }

    #[test]
    fn a_result_to_review_is_half_filled_and_a_dormant_agent_is_an_empty_ring() {
        let pixel_at = |dot: Dot, dx_pt: f32| {
            let (pixels, width, height) = render(&[dot], false);
            let x = ((PAD_PT + DOT_PT / 2.0 + dx_pt) * SCALE) as u32;
            let i = ((height / 2 * width + x) * 4) as usize;
            [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
        };
        let alpha_at = |dot: Dot, dx_pt: f32| pixel_at(dot, dx_pt)[3];
        // The filled half is the same blue as a working dot.
        assert_eq!(pixel_at(Dot::Review, -1.0), pixel_at(Dot::Working, -1.0));
        // Just left and just right of the centre.
        assert_eq!((alpha_at(Dot::Review, -1.0), alpha_at(Dot::Review, 1.0)), (255, 0));
        assert_eq!((alpha_at(Dot::NotWorking, -1.0), alpha_at(Dot::NotWorking, 1.0)), (0, 0));
        assert_eq!((alpha_at(Dot::Working, -1.0), alpha_at(Dot::Working, 1.0)), (255, 255));
    }

    #[test]
    fn many_desks_collapse_to_counts() {
        let many = vec![Dot::Working; 20];
        let (_, width, _) = render(&many, true);
        let (_, twelve, _) = render(&vec![Dot::Working; 12], true);
        assert!(width < twelve);
    }

    /// Writes previews for a person to look at: `cargo test -p ground-control -- --ignored`.
    #[test]
    #[ignore]
    fn write_previews() {
        let sample = [Dot::Waiting, Dot::Working, Dot::Waiting, Dot::Working, Dot::Open, Dot::NotWorking, Dot::NotWorking, Dot::Open];
        for (name, dark) in [("light", false), ("dark", true)] {
            let (pixels, w, h) = render(&sample, dark);
            std::fs::write(format!("{}/dots-{name}-{w}x{h}.rgba", std::env::temp_dir().display()), pixels).unwrap();
        }
        let (pixels, w, h) = render(&vec![Dot::Working; 20], false);
        std::fs::write(format!("{}/dots-many-{w}x{h}.rgba", std::env::temp_dir().display()), pixels).unwrap();
    }
}
