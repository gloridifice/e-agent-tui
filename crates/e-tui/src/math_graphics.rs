//! Terminal-owned graphics; semantic layouts and snapshots remain text-only.

mod kitty;
mod pictures;
mod raster;

use crate::transcript_images::{ImageSource, PictureLayout};
use pictures::Pictures;
pub(crate) use pictures::{ImageLoader, MAX_SOURCE_BYTES};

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

#[derive(Default)]
struct Offers {
    placements: Vec<Placement>,
    pictures: Option<PictureLayout>,
    picture_count: usize,
}

thread_local! {
    static FRAME: RefCell<Option<Offers>> = const { RefCell::new(None) };
}

pub(crate) struct FrameImages;

impl FrameImages {
    pub(crate) fn begin(graphics: Option<&TerminalGraphics>) -> Self {
        FRAME.with(|frame| {
            *frame.borrow_mut() = graphics.map(|graphics| Offers {
                pictures: graphics.pictures.as_ref().map(|pictures| PictureLayout {
                    cell_width: graphics.font.width,
                    cell_height: graphics.cell_height(),
                    sizes: pictures.sizes.clone(),
                }),
                ..Offers::default()
            });
        });
        Self
    }

    pub(crate) fn take(&self) -> Vec<Placement> {
        FRAME.with(|frame| frame.borrow_mut().take().unwrap_or_default().placements)
    }
}

impl Drop for FrameImages {
    fn drop(&mut self) {
        FRAME.with(|frame| *frame.borrow_mut() = None);
    }
}

enum Graphic {
    Math(MathImage),
    Picture(ImageSource, Option<u16>),
}

pub(crate) struct Placement {
    graphic: Graphic,
    underlay: Buffer,
}

pub(crate) fn enabled() -> bool {
    FRAME.with(|frame| frame.borrow().is_some())
}

pub(crate) fn picture_layout() -> Option<PictureLayout> {
    FRAME.with(|frame| frame.borrow().as_ref()?.pictures.clone())
}

pub(crate) fn offer(image: &MathImage, area: Rect, buffer: &Buffer) {
    offer_graphic(Graphic::Math(image.clone()), area, buffer);
}

pub(crate) fn offer_picture(
    source: &ImageSource,
    single_max_rows: Option<u16>,
    area: Rect,
    buffer: &Buffer,
) {
    offer_graphic(
        Graphic::Picture(source.clone(), single_max_rows),
        area,
        buffer,
    );
}

fn offer_graphic(graphic: Graphic, area: Rect, buffer: &Buffer) {
    if area.is_empty() || area.intersection(buffer.area) != area {
        return;
    }
    FRAME.with(|frame| {
        let mut frame = frame.borrow_mut();
        let Some(frame) = frame
            .as_mut()
            .filter(|frame| frame.placements.len() < MAX_PLACEMENTS)
        else {
            return;
        };
        if matches!(graphic, Graphic::Picture(..)) {
            if frame.pictures.is_none() || frame.picture_count == pictures::MAX_VISIBLE {
                return;
            }
            frame.picture_count += 1;
        }
        let mut underlay = Buffer::empty(area);
        for y in area.top()..area.bottom() {
            for x in area.left()..area.right() {
                underlay[(x, y)] = buffer[(x, y)].clone();
            }
        }
        frame.placements.push(Placement { graphic, underlay });
    });
}

pub(crate) fn suppress(area: Rect) {
    FRAME.with(|frame| {
        if let Some(placements) = frame.borrow_mut().as_mut() {
            placements
                .placements
                .retain(|p| p.underlay.area.intersection(area).is_empty());
        }
    });
}

enum Encoded {
    Sixel(Protocol),
    Kitty(KittyImage),
}

impl Encoded {
    fn bytes(&self) -> usize {
        match self {
            Self::Kitty(image) => image.bytes(),
            Self::Sixel(Protocol::Sixel(sixel)) => sixel.data.capacity(),
            Self::Sixel(_) => 0,
        }
    }
}

type Rgb = (u8, u8, u8);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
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

pub(crate) struct TerminalGraphics {
    protocol: ProtocolType,
    font: FontSize,
    kitty_in_herdr: bool,
    herdr_fallback_cell_aspect: Option<f64>,
    default_bg: Option<Rgb>,
    kitty: KittyFrame,
    entries: VecDeque<Entry>,
    bytes: usize,
    pictures: Option<Pictures>,
    pub(crate) pictures_deferred: bool,
}

impl TerminalGraphics {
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
            pictures: None,
            pictures_deferred: false,
        }
    }

    pub(crate) fn enable_pictures(&mut self, loader: ImageLoader) {
        if self.pictures.is_none() {
            self.pictures = Pictures::start(loader);
        }
    }

    pub(crate) fn metrics(&self) -> (ProtocolType, FontSize) {
        (self.protocol, self.font)
    }

    pub(crate) async fn picture_completed(&mut self) {
        match &mut self.pictures {
            Some(pictures) => pictures.completed().await,
            None => std::future::pending().await,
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
        if let Some(pictures) = &mut self.pictures {
            pictures.invalidate();
        }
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
        let mut wire_budget = pictures::FRAME_BYTES;
        self.pictures_deferred = false;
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
            let image = match &placement.graphic {
                Graphic::Math(image) => image,
                Graphic::Picture(source, single_max_rows) => {
                    let Some(pictures) = &mut self.pictures else {
                        continue;
                    };
                    let rows = single_max_rows.unwrap_or(area.height);
                    let key = pictures::Key {
                        source: source.clone(),
                        columns: area.width,
                        rows,
                        single: single_max_rows.is_some(),
                        double_density: self.kitty_in_herdr,
                        width: u32::from(self.font.width) * u32::from(area.width),
                        height: (cell_height * f64::from(rows)).round() as u32,
                        background,
                    };
                    if let Some(payload) = pictures.get(key, area.height) {
                        let bytes = match payload {
                            Encoded::Kitty(image) => self.kitty.upload_bytes(image),
                            _ => payload.bytes(),
                        };
                        if bytes <= wire_budget || wire_budget == pictures::FRAME_BYTES {
                            wire_budget = wire_budget.saturating_sub(bytes);
                            paint_encoded(&mut self.kitty, payload, area, buffer);
                        } else {
                            self.pictures_deferred = true;
                        }
                    }
                    continue;
                }
            };
            let index = self
                .entries
                .iter()
                .position(|entry| entry.image == *image && entry.background == background);
            let entry = if let Some(index) = index {
                self.entries.remove(index).expect("located cache entry")
            } else {
                if new == MAX_NEW_PER_FRAME {
                    continue;
                }
                new += 1;
                let encoded = std::panic::catch_unwind(|| {
                    let mut pixels =
                        raster(image, self.font.width, cell_height, self.kitty_in_herdr)?;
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
                .filter(|(bytes, _)| *bytes + image.source.len() <= MAX_CACHE_BYTES);
                let (payload_bytes, protocol) = encoded.map_or((0, None), |(n, p)| (n, Some(p)));
                let bytes = payload_bytes + image.source.len();
                self.bytes += bytes;
                Entry {
                    image: image.clone(),
                    background,
                    protocol,
                    bytes,
                }
            };
            if let Some(payload) = &entry.protocol {
                paint_encoded(&mut self.kitty, payload, area, buffer);
            }
            self.entries.push_back(entry);
            while self.entries.len() > MAX_ENTRIES || self.bytes > MAX_CACHE_BYTES {
                if let Some(evicted) = self.entries.pop_front() {
                    self.bytes -= evicted.bytes;
                }
            }
        }
        if let Some(pictures) = &mut self.pictures {
            pictures.finish_frame();
        }
    }

    pub(crate) fn submit(&mut self, out: &mut impl Write, viewport: Rect) -> io::Result<()> {
        self.kitty.submit(out, viewport)
    }

    pub(crate) fn clear(&mut self, out: &mut impl Write) -> io::Result<()> {
        self.kitty.clear(out)
    }
}

fn paint_encoded(kitty: &mut KittyFrame, payload: &Encoded, area: Rect, buffer: &mut Buffer) {
    match payload {
        Encoded::Kitty(image) => {
            kitty.offer(area, image);
            for y in area.top()..area.bottom() {
                for x in area.left()..area.right() {
                    buffer[(x, y)].set_symbol(" ");
                }
            }
        }
        Encoded::Sixel(protocol) => Image::new(protocol).render(area, buffer),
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transcript_images::{ImageReference, PathKind};

    fn fixture(_: &str, _: &str, _: bool) -> Option<Vec<u8>> {
        let pixels = RgbaImage::from_pixel(768, 144, image::Rgba([220, 120, 40, 255]));
        let mut bytes = std::io::Cursor::new(Vec::new());
        DynamicImage::ImageRgba8(pixels)
            .write_to(&mut bytes, image::ImageFormat::Png)
            .ok()?;
        Some(bytes.into_inner())
    }

    #[tokio::test]
    async fn transcript_images_only_upload_the_current_request_and_delete_its_placement() {
        let mut graphics = TerminalGraphics::new(ProtocolType::Kitty, FontSize::new(8, 16), None);
        graphics.kitty_in_herdr = false;
        graphics.enable_pictures(fixture);
        let viewport = Rect::new(0, 0, 96, 20);
        let area = Rect::new(2, 3, 48, 5);
        let picture = || ImageSource {
            workspace: Arc::from("workspace"),
            reference: ImageReference::new("same.png", PathKind::Markdown),
        };
        let old = picture();
        let new = picture();
        let render = |graphics: &mut TerminalGraphics, source: Option<&ImageSource>, area: Rect| {
            let mut buffer = Buffer::empty(viewport);
            buffer[(area.x, area.y)].set_symbol("fallback");
            let offers = FrameImages::begin(Some(graphics));
            if let Some(source) = source {
                let mut rect = area;
                rect.height = picture_layout().unwrap().rows(source, area.width, 12);
                offer_picture(source, Some(12), rect, &buffer);
            }
            graphics.paint(offers.take(), &mut buffer);
            let mut wire = Vec::new();
            graphics.submit(&mut wire, viewport).unwrap();
            (buffer[(area.x, area.y)].symbol().to_owned(), wire)
        };
        assert_eq!(render(&mut graphics, Some(&old), area).0, "fallback");
        assert!(render(&mut graphics, None, area).1.is_empty());
        assert!(render(&mut graphics, Some(&new), area).1.is_empty());
        let timeout = std::time::Duration::from_secs(3);
        tokio::time::timeout(timeout, graphics.picture_completed())
            .await
            .unwrap();
        assert!(render(&mut graphics, Some(&new), area).1.is_empty());
        tokio::time::timeout(timeout, graphics.picture_completed())
            .await
            .unwrap();
        let (text, wire) = render(&mut graphics, Some(&new), area);
        assert_eq!(text, " ");
        let upload = String::from_utf8_lossy(&wire);
        assert!(upload.contains("s=384,v=80") && upload.contains("c=48,r=5"));
        let scrolled = Rect {
            y: area.y - 1,
            ..area
        };
        let (text, wire) = render(&mut graphics, Some(&new), scrolled);
        assert_eq!(text, " ");
        let moved = String::from_utf8_lossy(&wire);
        assert!(moved.contains("a=p") && !moved.contains("m=0;") && !moved.contains("a=d"));
        assert!(render(&mut graphics, Some(&new), scrolled).1.is_empty());
        let (text, wire) = render(&mut graphics, None, scrolled);
        assert_eq!(text, "fallback");
        assert!(String::from_utf8_lossy(&wire).contains("a=d,d=I"));
    }

    #[tokio::test]
    async fn transcript_images_repaint_sixel_cells_when_a_tile_leaves_the_viewport() {
        let mut graphics = TerminalGraphics::new(
            ProtocolType::Sixel,
            FontSize::new(8, 16),
            Some(Color::Rgb(24, 24, 24)),
        );
        graphics.enable_pictures(fixture);
        let source = ImageSource {
            workspace: Arc::from("workspace"),
            reference: ImageReference::new("tile.png", PathKind::Markdown),
        };
        let viewport = Rect::new(0, 0, 30, 10);
        let area = Rect::new(2, 2, 12, 4);
        let render = |graphics: &mut TerminalGraphics, visible| {
            let mut buffer = Buffer::empty(viewport);
            let offers = FrameImages::begin(Some(graphics));
            if visible {
                offer_picture(&source, None, area, &buffer);
            }
            graphics.paint(offers.take(), &mut buffer);
            buffer
        };
        render(&mut graphics, true);
        tokio::time::timeout(
            std::time::Duration::from_secs(3),
            graphics.picture_completed(),
        )
        .await
        .unwrap();
        let drawn = render(&mut graphics, true);
        assert!(drawn[(area.x, area.y)].symbol().contains("\x1bP"));
        let exposed = render(&mut graphics, false);
        let diff = drawn.diff(&exposed);
        assert_eq!(diff.len(), usize::from(area.width * area.height));
        assert!(diff.iter().all(|(_, _, cell)| cell.symbol() == " "));
    }
}
