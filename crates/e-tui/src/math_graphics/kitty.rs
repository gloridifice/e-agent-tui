use std::{
    io::{self, Write},
    sync::{Arc, Weak},
};

use image::RgbaImage;
use ratatui::layout::Rect;

struct Payload {
    width: u32,
    height: u32,
    rgba: String,
}

#[derive(Clone)]
pub(super) struct KittyImage(Arc<Payload>);

impl KittyImage {
    pub(super) fn new(image: RgbaImage) -> Self {
        Self(Arc::new(Payload {
            width: image.width(),
            height: image.height(),
            rgba: base64_simd::STANDARD.encode_to_string(image.as_raw()),
        }))
    }

    pub(super) fn bytes(&self) -> usize {
        self.0.rgba.capacity()
    }

    fn matches(&self, old: &Weak<Payload>) -> bool {
        std::ptr::eq(old.as_ptr(), Arc::as_ptr(&self.0))
    }

    fn place(&self, out: &mut impl Write, area: Rect) -> io::Result<()> {
        let id = placement_id(area);
        write!(
            out,
            "\x1b[{};{}H",
            u32::from(area.y) + 1,
            u32::from(area.x) + 1
        )?;
        let mut chunks = self.0.rgba.as_bytes().chunks(4096).peekable();
        let mut first = true;
        while let Some(chunk) = chunks.next() {
            out.write_all(b"\x1b_Gq=2,")?;
            if first {
                write!(
                    out,
                    "a=T,t=d,f=32,i={id},C=1,z=1,s={},v={},c={},r={},",
                    self.0.width, self.0.height, area.width, area.height
                )?;
                first = false;
            }
            write!(out, "m={};", u8::from(chunks.peek().is_some()))?;
            out.write_all(chunk)?;
            out.write_all(b"\x1b\\")?;
        }
        Ok(())
    }
}

fn placement_id(area: Rect) -> u32 {
    // A nonempty viewport placement cannot start at (65535, 65535).
    1 + (u32::from(area.y) << 16 | u32::from(area.x))
}

fn delete(out: &mut impl Write, area: Rect) -> io::Result<()> {
    write!(out, "\x1b_Ga=d,d=I,i={},q=2\x1b\\", placement_id(area))
}

#[derive(Default)]
pub(super) struct KittyFrame {
    pending: Vec<(Rect, KittyImage)>,
    visible: Vec<(Rect, Weak<Payload>)>,
    viewport: Rect,
}

impl KittyFrame {
    pub(super) fn needs_upload(&self, area: Rect, image: &KittyImage, viewport: Rect) -> bool {
        self.viewport != viewport
            || !self
                .visible
                .iter()
                .any(|(rect, old)| *rect == area && image.matches(old))
    }

    pub(super) fn offer(&mut self, area: Rect, image: &KittyImage) {
        self.pending.push((area, image.clone()));
    }

    pub(super) fn submit(&mut self, out: &mut impl Write, viewport: Rect) -> io::Result<()> {
        let resized = self.viewport != viewport;
        for (area, old) in &self.visible {
            if resized
                || !self
                    .pending
                    .iter()
                    .any(|(rect, image)| rect == area && image.matches(old))
            {
                delete(out, *area)?;
            }
        }
        let mut moved = false;
        for (area, image) in &self.pending {
            if self.needs_upload(*area, image, viewport) {
                if !moved {
                    out.write_all(b"\x1b7")?;
                    moved = true;
                }
                image.place(out, *area)?;
            }
        }
        if moved {
            out.write_all(b"\x1b8")?;
        }
        self.viewport = viewport;
        self.visible.clear();
        self.visible.extend(
            self.pending
                .drain(..)
                .map(|(area, image)| (area, Arc::downgrade(&image.0))),
        );
        Ok(())
    }

    pub(super) fn clear(&mut self, out: &mut impl Write) -> io::Result<()> {
        // Pending IDs also cover a partially written frame.
        for area in self
            .visible
            .iter()
            .map(|(area, _)| *area)
            .chain(self.pending.iter().map(|(area, _)| *area))
        {
            delete(out, area)?;
        }
        self.visible.clear();
        self.pending.clear();
        Ok(())
    }
}
