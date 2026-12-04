//! Terminal-owned math overlays; semantic layouts and snapshots remain text-only.

mod kitty;
mod raster;

use std::{
    cell::RefCell,
    collections::VecDeque,
    io::{self, Write},
    sync::Arc,
};

use image::{DynamicImage, RgbaImage};
use kitty::{KittyFrame, KittyImage};
use raster::raster;
use ratatui::{
    buffer::Buffer,
    layout::{Rect, Size},
    style::{Color, Modifier},
    widgets::Widget,
};
use ratatui_image::{
    picker::ProtocolType,
    protocol::{sixel::Sixel, Protocol},
    FontSize, Image,
};

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct MathImage {
    pub source: Arc<str>,
    pub width: u16,
    pub height: u16,
    pub foreground: Color,
}

impl MathImage {
    pub(crate) fn area(&self, body: Rect, row: usize) -> Option<Rect> {
        if self.width > body.width || row + usize::from(self.height) > usize::from(body.height) {
            return None;
        }
        Some(Rect::new(
            body.x + left_margin(usize::from(body.width), usize::from(self.width)) as u16,
            body.y + row as u16,
            self.width,
            self.height,
        ))
    }
}

pub(crate) fn left_margin(body_width: usize, grid_width: usize) -> usize {
    body_width.saturating_sub(grid_width) / 2
}

const MAX_ENTRIES: usize = 64;
const MAX_CACHE_BYTES: usize = 16 * 1024 * 1024;
const MAX_PIXELS: u64 = 1024 * 1024;
const MAX_NEW_PER_FRAME: usize = 2;
const MAX_PLACEMENTS: usize = 64;

thread_local! {
    static FRAME: RefCell<Option<Vec<Placement>>> = const { RefCell::new(None) };
}

pub(crate) struct FrameImages;

impl FrameImages {
    pub(crate) fn begin(enabled: bool) -> Self {
        FRAME.with(|frame| *frame.borrow_mut() = enabled.then(Vec::new));
        Self
    }

    pub(crate) fn take(&self) -> Vec<Placement> {
        FRAME.with(|frame| frame.borrow_mut().take().unwrap_or_default())
    }
}

impl Drop for FrameImages {
    fn drop(&mut self) {
        FRAME.with(|frame| *frame.borrow_mut() = None);
    }
}

pub(crate) struct Placement {
    image: MathImage,
    underlay: Buffer,
}

pub(crate) fn enabled() -> bool {
    FRAME.with(|frame| frame.borrow().is_some())
}

pub(crate) fn offer(image: &MathImage, area: Rect, buffer: &Buffer) {
    if area.is_empty() || area.intersection(buffer.area) != area {
        return;
    }
    FRAME.with(|frame| {
        let mut frame = frame.borrow_mut();
        let Some(placements) = frame.as_mut().filter(|items| items.len() < MAX_PLACEMENTS) else {
            return;
        };
        let mut underlay = Buffer::empty(area);
        for y in area.top()..area.bottom() {
            for x in area.left()..area.right() {
                underlay[(x, y)] = buffer[(x, y)].clone();
            }
        }
        placements.push(Placement {
            image: image.clone(),
            underlay,
        });
    });
}

pub(crate) fn suppress(area: Rect) {
    FRAME.with(|frame| {
        if let Some(placements) = frame.borrow_mut().as_mut() {
            placements.retain(|p| p.underlay.area.intersection(area).is_empty());
        }
    });
}

enum Encoded {
    Sixel(Protocol),
    Kitty(KittyImage),
}

type Rgb = (u8, u8, u8);

#[derive(Clone, Copy, PartialEq, Eq)]
enum ImageBackground {
    Transparent,
    Matte(Rgb),
}

struct Entry {
    image: MathImage,
    background: ImageBackground,
    protocol: Option<Encoded>,
    bytes: usize,
}

pub(crate) struct MathGraphics {
    protocol: ProtocolType,
    font: FontSize,
    kitty_in_herdr: bool,
    herdr_fallback_cell_aspect: Option<f64>,
    default_bg: Option<Rgb>,
    kitty: KittyFrame,
    entries: VecDeque<Entry>,
    bytes: usize,
}

impl MathGraphics {
    pub(crate) fn new(protocol: ProtocolType, font: FontSize, default_bg: Option<Color>) -> Self {
        Self {
            protocol,
            font,
            // Kitty positions by cells even when Herdr reports virtual pane pixels.
            kitty_in_herdr: protocol == ProtocolType::Kitty
                && std::env::var("HERDR_ENV").as_deref() == Ok("1"),
            herdr_fallback_cell_aspect: None,
            default_bg: default_bg.and_then(rgb),
            kitty: KittyFrame::default(),
            entries: VecDeque::new(),
            bytes: 0,
        }
    }

    pub(crate) fn set_font(&mut self, font: FontSize) -> bool {
        if (self.font.width, self.font.height) == (font.width, font.height) {
            return false;
        }
        self.font = font;
        self.invalidate_cache();
        true
    }

    pub(crate) fn set_herdr_fallback_cell_aspect(&mut self, aspect: Option<f64>) -> bool {
        if !self.kitty_in_herdr {
            return false;
        }
        let old_height = self.cell_height();
        self.herdr_fallback_cell_aspect = aspect;
        if self.cell_height() == old_height {
            return false;
        }
        self.invalidate_cache();
        true
    }

    fn invalidate_cache(&mut self) {
        self.entries.clear();
        self.bytes = 0;
    }

    fn cell_height(&self) -> f64 {
        // Herdr's virtual 8×16 fallback does not describe the outer cell shape.
        match (
            self.font.width,
            self.font.height,
            self.herdr_fallback_cell_aspect,
        ) {
            (8, 16, Some(aspect)) => f64::from(self.font.width) * aspect,
            (_, height, _) => f64::from(height),
        }
    }

    pub(crate) fn paint(&mut self, placements: Vec<Placement>, buffer: &mut Buffer) {
        let cell_height = self.cell_height();
        let mut new = 0;
        for (index, placement) in placements.iter().enumerate() {
            let area = placement.underlay.area;
            if placements
                .iter()
                .enumerate()
                .any(|(i, p)| i != index && !area.intersection(p.underlay.area).is_empty())
                || area.intersection(buffer.area) != area
                || (area.top()..area.bottom()).any(|y| {
                    (area.left()..area.right())
                        .any(|x| buffer[(x, y)] != placement.underlay[(x, y)])
                })
            {
                continue;
            }
            let background = match self.protocol {
                ProtocolType::Kitty => ImageBackground::Transparent,
                ProtocolType::Sixel => {
                    let Some(color) = sixel_background(&placement.underlay, self.default_bg) else {
                        continue;
                    };
                    ImageBackground::Matte(color)
                }
                _ => continue,
            };
            let index = self
                .entries
                .iter()
                .position(|entry| entry.image == placement.image && entry.background == background);
            let entry = if let Some(index) = index {
                self.entries.remove(index).expect("located cache entry")
            } else {
                if new == MAX_NEW_PER_FRAME {
                    continue;
                }
                new += 1;
                let encoded = std::panic::catch_unwind(|| {
                    let mut pixels = raster(
                        &placement.image,
                        self.font.width,
                        cell_height,
                        self.kitty_in_herdr,
                    )?;
                    match background {
                        ImageBackground::Transparent => {
                            let image = KittyImage::new(pixels);
                            Some((image.bytes(), Encoded::Kitty(image)))
                        }
                        ImageBackground::Matte(matte) => {
                            apply_sixel_matte(&mut pixels, matte);
                            let image = Sixel::new(
                                DynamicImage::ImageRgba8(pixels),
                                Size::new(area.width, area.height),
                                false,
                            )
                            .ok()?;
                            Some((
                                image.data.capacity(),
                                Encoded::Sixel(Protocol::Sixel(image)),
                            ))
                        }
                    }
                })
                .ok()
                .flatten()
                .filter(|(bytes, _)| *bytes + placement.image.source.len() <= MAX_CACHE_BYTES);
                let (payload_bytes, protocol) = encoded.map_or((0, None), |(n, p)| (n, Some(p)));
                let bytes = payload_bytes + placement.image.source.len();
                self.bytes += bytes;
                Entry {
                    image: placement.image.clone(),
                    background,
                    protocol,
                    bytes,
                }
            };
            match &entry.protocol {
                Some(Encoded::Kitty(image)) => {
                    self.kitty.offer(area, image);
                    for y in area.top()..area.bottom() {
                        for x in area.left()..area.right() {
                            buffer[(x, y)].set_symbol(" ");
                        }
                    }
                }
                Some(Encoded::Sixel(protocol)) => Image::new(protocol).render(area, buffer),
                None => {}
            }
            self.entries.push_back(entry);
            while self.entries.len() > MAX_ENTRIES || self.bytes > MAX_CACHE_BYTES {
                if let Some(evicted) = self.entries.pop_front() {
                    self.bytes -= evicted.bytes;
                }
            }
        }
    }

    pub(crate) fn submit(&mut self, out: &mut impl Write, viewport: Rect) -> io::Result<()> {
        self.kitty.submit(out, viewport)
    }

    pub(crate) fn clear(&mut self, out: &mut impl Write) -> io::Result<()> {
        self.kitty.clear(out)
    }
}

fn rgb(color: Color) -> Option<Rgb> {
    match color {
        Color::Rgb(r, g, b) => Some((r, g, b)),
        _ => None,
    }
}

fn sixel_background(underlay: &Buffer, default_bg: Option<Rgb>) -> Option<Rgb> {
    let mut colors = underlay.content.iter().map(|cell| {
        if cell.modifier.contains(Modifier::REVERSED) {
            return rgb(cell.fg);
        }
        match cell.bg {
            Color::Reset => default_bg,
            color => rgb(color),
        }
    });
    let color = colors.next()??;
    colors.all(|other| other == Some(color)).then_some(color)
}

fn apply_sixel_matte(pixels: &mut RgbaImage, (r, g, b): Rgb) {
    // icy_sixel uses binary opacity. Leave untouched pixels unpainted and
    // preblend partial coverage before marking every covered pixel opaque.
    let matte = [r, g, b].map(u16::from);
    for pixel in pixels.pixels_mut() {
        let alpha = u16::from(pixel[3]);
        if alpha == 255 {
            continue;
        }
        for (channel, bg) in pixel.0[..3].iter_mut().zip(matte) {
            *channel = ((u16::from(*channel) * alpha + bg * (255 - alpha) + 127) / 255) as u8;
        }
        pixel[3] = if alpha == 0 { 0 } else { 255 };
    }
}
