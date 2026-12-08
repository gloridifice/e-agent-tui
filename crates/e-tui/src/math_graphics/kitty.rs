use std::{
    io::{self, Write},
    sync::Arc,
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

    fn upload(&self, out: &mut impl Write, id: u32) -> io::Result<()> {
        let mut chunks = self.0.rgba.as_bytes().chunks(4096).peekable();
        let mut first = true;
        while let Some(chunk) = chunks.next() {
            out.write_all(b"\x1b_Gq=2,")?;
            if first {
                write!(
                    out,
                    "a=t,t=d,f=32,i={id},s={},v={},",
                    self.0.width, self.0.height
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

#[derive(Clone, Copy, PartialEq, Eq)]
struct PlacementId {
    image: u32,
    placement: u32,
}

struct Placement {
    id: PlacementId,
    area: Rect,
    image: KittyImage,
}

impl Placement {
    fn put(&self, out: &mut impl Write) -> io::Result<()> {
        write!(
            out,
            "\x1b[{};{}H\x1b_Ga=p,i={},p={},c={},r={},C=1,z=1,q=2\x1b\\",
            u32::from(self.area.y) + 1,
            u32::from(self.area.x) + 1,
            self.id.image,
            self.id.placement,
            self.area.width,
            self.area.height
        )
    }
}

#[derive(Default)]
pub(super) struct KittyFrame {
    pending: Vec<Placement>,
    visible: Vec<Placement>,
    viewport: Rect,
    last_id: u32,
}

impl KittyFrame {
    pub(super) fn upload_bytes(&self, image: &KittyImage) -> usize {
        if self.resident_id(image).is_some() {
            0
        } else {
            image.bytes()
        }
    }

    fn resident_id(&self, image: &KittyImage) -> Option<u32> {
        self.visible
            .iter()
            .chain(&self.pending)
            .find(|p| Arc::ptr_eq(&p.image.0, &image.0))
            .map(|p| p.id.image)
    }

    pub(super) fn offer(&mut self, area: Rect, image: &KittyImage) {
        let id = self.resident_id(image).unwrap_or_else(|| loop {
            self.last_id = self.last_id.wrapping_add(1).max(1);
            if !self
                .visible
                .iter()
                .chain(&self.pending)
                .any(|p| p.id.image == self.last_id)
            {
                break self.last_id;
            }
        });
        let ordinal = 1 + self.pending.iter().filter(|p| p.id.image == id).count() as u32;
        self.pending.push(Placement {
            id: PlacementId {
                image: id,
                placement: ordinal,
            },
            area,
            image: image.clone(),
        });
    }

    pub(super) fn submit(&mut self, out: &mut impl Write, viewport: Rect) -> io::Result<()> {
        for old in &self.visible {
            if !self.pending.iter().any(|p| p.id == old.id) {
                write!(
                    out,
                    "\x1b_Ga=d,d=I,i={},p={},q=2\x1b\\",
                    old.id.image, old.id.placement
                )?;
            }
        }
        let mut moved = false;
        for p in &self.pending {
            if self.viewport == viewport
                && self
                    .visible
                    .iter()
                    .any(|old| old.id == p.id && old.area == p.area)
            {
                continue;
            }
            if p.id.placement == 1 && !self.visible.iter().any(|old| old.id.image == p.id.image) {
                p.image.upload(out, p.id.image)?;
            }
            if !moved {
                out.write_all(b"\x1b7")?;
                moved = true;
            }
            p.put(out)?;
        }
        if moved {
            out.write_all(b"\x1b8")?;
        }
        self.viewport = viewport;
        std::mem::swap(&mut self.visible, &mut self.pending);
        self.pending.clear();
        Ok(())
    }

    pub(super) fn clear(&mut self, out: &mut impl Write) -> io::Result<()> {
        // An interrupted frame can have uploaded pixels without placing them.
        for p in self
            .visible
            .iter()
            .chain(&self.pending)
            .filter(|p| p.id.placement == 1)
        {
            write!(out, "\x1b_Ga=d,d=I,i={},q=2\x1b\\", p.id.image)?;
        }
        self.visible.clear();
        self.pending.clear();
        Ok(())
    }
}
