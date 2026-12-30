//! Small pictures drawn in code, so the sample mail has something to show
//! without a network.

use image::{ImageFormat, Rgba, RgbaImage, imageops};
use std::io::Cursor;

/// Drawn at twice the size and then halved, which smooths the edges.
pub struct Canvas {
    pixels: RgbaImage,
    width: f32,
    height: f32,
}

pub type Colour = u32;

fn rgb(c: Colour) -> [f32; 3] {
    [(c >> 16 & 255) as f32, (c >> 8 & 255) as f32, (c & 255) as f32]
}

impl Canvas {
    pub fn new(width: u32, height: u32) -> Self {
        Canvas { pixels: RgbaImage::new(width * 2, height * 2), width: width as f32, height: height as f32 }
    }

    /// Colours every point for which `inside` says yes; points are in picture
    /// sizes, from 0 to 1.
    fn paint(&mut self, colour: Colour, alpha: f32, inside: impl Fn(f32, f32) -> bool) {
        let (w, h) = self.pixels.dimensions();
        let new = rgb(colour);
        for (x, y, pixel) in self.pixels.enumerate_pixels_mut() {
            if inside((x as f32 + 0.5) / w as f32, (y as f32 + 0.5) / h as f32) {
                let old = pixel.0;
                let mix = |i: usize| (new[i] * alpha + f32::from(old[i]) * (1.0 - alpha)) as u8;
                *pixel = Rgba([mix(0), mix(1), mix(2), 255]);
            }
        }
    }

    /// A background that runs from one colour at the top to another.
    pub fn sky(&mut self, top: Colour, bottom: Colour) {
        let (a, b) = (rgb(top), rgb(bottom));
        let h = self.pixels.height() as f32;
        for (_, y, pixel) in self.pixels.enumerate_pixels_mut() {
            let t = y as f32 / h;
            let mix = |i: usize| (a[i] + (b[i] - a[i]) * t) as u8;
            *pixel = Rgba([mix(0), mix(1), mix(2), 255]);
        }
    }

    pub fn rect(&mut self, colour: Colour, x: f32, y: f32, w: f32, h: f32) {
        self.paint(colour, 1.0, |px, py| px >= x && px < x + w && py >= y && py < y + h);
    }

    /// An oval around (x, y); the radii are parts of the width and height.
    pub fn oval(&mut self, colour: Colour, x: f32, y: f32, rx: f32, ry: f32) {
        self.paint(colour, 1.0, |px, py| ((px - x) / rx).powi(2) + ((py - y) / ry).powi(2) <= 1.0);
    }

    /// A round disc; the radius is part of the height.
    pub fn disc(&mut self, colour: Colour, alpha: f32, x: f32, y: f32, r: f32) {
        let wide = self.width / self.height;
        self.paint(colour, alpha, |px, py| ((px - x) * wide).powi(2) + (py - y).powi(2) <= r * r);
    }

    pub fn hill(&mut self, colour: Colour, level: f32, tall: f32, waves: f32, shift: f32) {
        self.paint(colour, 1.0, |px, py| py > level - tall * ((px * waves + shift) * std::f32::consts::TAU).sin());
    }

    /// A peak standing on `base`.
    pub fn peak(&mut self, colour: Colour, x: f32, top: f32, base: f32, half: f32) {
        self.paint(colour, 1.0, |px, py| py >= top && py <= base && (px - x).abs() <= half * (py - top) / (base - top));
    }

    fn halved(&self) -> RgbaImage {
        imageops::resize(&self.pixels, self.width as u32, self.height as u32, imageops::FilterType::Triangle)
    }

    pub fn jpeg(&self) -> Vec<u8> {
        let mut out = Cursor::new(Vec::new());
        let picture = image::DynamicImage::ImageRgba8(self.halved()).into_rgb8();
        picture.write_to(&mut out, ImageFormat::Jpeg).expect("a picture in memory");
        out.into_inner()
    }

    pub fn png(&self) -> Vec<u8> {
        let mut out = Cursor::new(Vec::new());
        self.halved().write_to(&mut out, ImageFormat::Png).expect("a picture in memory");
        out.into_inner()
    }
}

/// Hills under a sun, in one of a few moods.
pub fn landscape(width: u32, height: u32, mood: usize) -> Vec<u8> {
    const MOODS: [[Colour; 6]; 4] = [
        [0x2b2456, 0xf2a46f, 0xffd58a, 0x6d4a7e, 0x45336b, 0x231b45],
        [0x8fd0e8, 0xe8f6ee, 0xfff4c2, 0x7fb59a, 0x4f8f78, 0x2d6354],
        [0x14283c, 0x587a98, 0xf4f1dc, 0x8fa3b8, 0x4a627c, 0x1d3048],
        [0xf7b267, 0xfde6c8, 0xfffbe6, 0xd9776a, 0xa44a5f, 0x5d2e4e],
    ];
    let [top, low, sun, far, middle, near] = MOODS[mood % MOODS.len()];
    let mut c = Canvas::new(width, height);
    c.sky(top, low);
    c.disc(sun, 0.35, 0.68, 0.36, 0.2);
    c.disc(sun, 1.0, 0.68, 0.36, 0.13);
    c.hill(far, 0.66, 0.08, 1.3, 0.1 + mood as f32 * 0.17);
    c.hill(middle, 0.76, 0.07, 1.7, 0.55);
    c.hill(near, 0.88, 0.06, 1.1, 0.3 + mood as f32 * 0.11);
    c.jpeg()
}

/// Mountains over water, with a boat or without.
pub fn lake(width: u32, height: u32, boat: bool) -> Vec<u8> {
    let mut c = Canvas::new(width, height);
    c.sky(if boat { 0x6fb2b8 } else { 0x46356b }, if boat { 0xcfe8e0 } else { 0xf4a27a });
    c.disc(0xffe2a8, 1.0, 0.5, 0.42, 0.11);
    let (far, near) = if boat { (0x4d7f80, 0x2f5d5f) } else { (0x6a4c7d, 0x3d2f5c) };
    c.peak(far, 0.22, 0.24, 0.6, 0.36);
    c.peak(near, 0.72, 0.3, 0.6, 0.42);
    c.rect(if boat { 0x3f8c91 } else { 0x2d2a55 }, 0.0, 0.6, 1.0, 0.4);
    for i in 0..5 {
        let y = 0.66 + i as f32 * 0.065;
        c.rect(if boat { 0x7fc0bd } else { 0xd98a72 }, 0.5 - 0.04 * (i + 1) as f32, y, 0.08 * (i + 1) as f32, 0.012);
    }
    if boat {
        c.oval(0xc9422f, 0.46, 0.73, 0.17, 0.045);
        c.rect(0x3f8c91, 0.25, 0.66, 0.45, 0.065);
        c.disc(0xf2e3c6, 1.0, 0.43, 0.66, 0.035);
    }
    c.jpeg()
}

/// A lit cabin in the snow.
pub fn cabin(width: u32, height: u32) -> Vec<u8> {
    let mut c = Canvas::new(width, height);
    c.sky(0x0f2033, 0x33506b);
    for i in 0..9 {
        let x = 0.03 + i as f32 * 0.12;
        c.peak(0x14342f, x, 0.3 + (i % 3) as f32 * 0.08, 0.78, 0.08);
    }
    c.hill(0xe7eef4, 0.76, 0.04, 1.2, 0.2);
    c.rect(0x6b3f2a, 0.36, 0.55, 0.28, 0.24);
    c.peak(0xf4f7fa, 0.5, 0.36, 0.57, 0.2);
    c.rect(0xffc961, 0.42, 0.62, 0.07, 0.1);
    c.rect(0x3b2317, 0.53, 0.62, 0.07, 0.17);
    c.disc(0xffffff, 0.9, 0.82, 0.18, 0.05);
    c.jpeg()
}

/// A table with a bowl, a vase with leaves and a cup, in warm light.
pub fn table(width: u32, height: u32) -> Vec<u8> {
    let mut c = Canvas::new(width, height);
    c.sky(0xf6e3c4, 0xb98a62);
    c.disc(0xfff4dc, 0.4, 0.2, 0.15, 0.55);
    c.rect(0x6e4a32, 0.0, 0.7, 1.0, 0.3);
    c.oval(0x4a3021, 0.34, 0.8, 0.22, 0.06);
    c.oval(0xd9d3c7, 0.33, 0.73, 0.2, 0.08);
    c.oval(0xc06a45, 0.33, 0.66, 0.15, 0.09);
    c.oval(0x8a4630, 0.33, 0.63, 0.14, 0.035);
    c.rect(0x3f6b58, 0.62, 0.55, 0.08, 0.24);
    c.oval(0x2e5244, 0.66, 0.55, 0.045, 0.015);
    c.rect(0x4d6b45, 0.657, 0.15, 0.006, 0.4);
    for i in 0..6 {
        let side = if i % 2 == 0 { -1.0 } else { 1.0 };
        c.oval(0x6f8f62, 0.66 + side * 0.035, 0.18 + i as f32 * 0.055, 0.032, 0.028);
    }
    c.rect(0xece7dc, 0.82, 0.67, 0.09, 0.13);
    c.oval(0x5a3a29, 0.865, 0.67, 0.045, 0.018);
    c.jpeg()
}

/// A knife, a ruler and a watch laid out.
pub fn tools(width: u32, height: u32) -> Vec<u8> {
    let mut c = Canvas::new(width, height);
    c.sky(0xece6d8, 0xd5cdb9);
    c.rect(0xc4432f, 0.14, 0.45, 0.09, 0.4);
    c.peak(0x9aa0a6, 0.185, 0.12, 0.46, 0.04);
    c.rect(0xf2c73f, 0.4, 0.12, 0.1, 0.74);
    for i in 0..14 {
        c.rect(0x6b561a, 0.4, 0.16 + i as f32 * 0.05, if i % 3 == 0 { 0.06 } else { 0.035 }, 0.008);
    }
    c.disc(0x2f4552, 1.0, 0.74, 0.54, 0.24);
    c.disc(0xfaf6ea, 1.0, 0.74, 0.54, 0.19);
    c.rect(0x23303a, 0.737, 0.4, 0.008, 0.15);
    c.rect(0xc4432f, 0.74, 0.537, 0.07, 0.01);
    c.jpeg()
}

/// Soft fields of colour, for covers that are about nothing in particular.
pub fn fields(width: u32, height: u32, colours: [Colour; 4]) -> Vec<u8> {
    let [ground, a, b, d] = colours;
    let mut c = Canvas::new(width, height);
    c.sky(ground, ground);
    c.disc(a, 1.0, 0.25, 0.7, 0.55);
    c.disc(b, 0.85, 0.62, 0.3, 0.42);
    c.rect(d, 0.7, 0.55, 0.22, 0.45);
    c.disc(ground, 0.9, 0.62, 0.3, 0.14);
    c.jpeg()
}

/// A square sign of a made-up company: its colour and a simple figure.
pub fn logo(background: Colour, ink: Colour, figure: usize) -> Vec<u8> {
    let mut c = Canvas::new(128, 128);
    c.rect(background, 0.0, 0.0, 1.0, 1.0);
    match figure {
        0 => {
            c.rect(ink, 0.47, 0.45, 0.06, 0.33);
            c.oval(ink, 0.35, 0.42, 0.15, 0.1);
            c.oval(ink, 0.64, 0.33, 0.15, 0.1);
        }
        1 => {
            c.rect(ink, 0.27, 0.25, 0.11, 0.5);
            c.rect(ink, 0.62, 0.25, 0.11, 0.5);
            c.paint(ink, 1.0, |x, y| (0.25..0.75).contains(&y) && (x - (0.27 + (y - 0.25) * 0.7) - 0.055).abs() < 0.07);
        }
        2 => {
            c.disc(ink, 1.0, 0.5, 0.5, 0.3);
            c.disc(background, 1.0, 0.5, 0.5, 0.21);
            c.rect(ink, 0.46, 0.25, 0.08, 0.5);
            c.rect(ink, 0.25, 0.46, 0.5, 0.08);
        }
        3 => {
            c.peak(ink, 0.38, 0.3, 0.72, 0.22);
            c.peak(ink, 0.63, 0.42, 0.72, 0.19);
        }
        _ => {
            c.disc(ink, 1.0, 0.5, 0.5, 0.28);
            c.disc(background, 1.0, 0.62, 0.4, 0.22);
        }
    }
    c.png()
}
