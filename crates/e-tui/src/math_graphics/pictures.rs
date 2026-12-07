use std::{
    collections::{HashMap, HashSet, VecDeque},
    io::Cursor,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
};

use image::{imageops, DynamicImage, ImageDecoder, ImageFormat, ImageReader, RgbaImage};
use ratatui::layout::Size;
use ratatui_image::protocol::{sixel::Sixel, Protocol};
use tokio::sync::mpsc as async_channel;

use super::{apply_sixel_matte, Encoded, ImageBackground, KittyImage};
use crate::transcript_images::{ImageSource, PathKind};

pub(crate) type ImageLoader = fn(workspace: &str, path: &str, markdown: bool) -> Option<Vec<u8>>;
pub(crate) const MAX_SOURCE_BYTES: usize = 8 * 1024 * 1024;
const MAX_SOURCE_PIXELS: u64 = 8 * 1024 * 1024;
const MAX_SOURCE_EDGE: u32 = 8192;
const MAX_KITTY_PIXELS: u32 = 16 * 1024;
const MAX_SIXEL_PIXELS: u32 = 128 * 1024;
const MAX_KITTY_PAYLOAD: usize = 96 * 1024;
const MAX_SIXEL_PAYLOAD: usize = 24 * 1024;
pub(super) const FRAME_BYTES: usize = 12 * MAX_SIXEL_PAYLOAD;
pub(super) const MAX_VISIBLE: usize = 12;
const CACHE_BYTES: usize = 4 * 1024 * 1024;
const CACHE_ENTRIES: usize = 48;
const QUEUE_SIZE: usize = 4;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) struct Key {
    pub source: ImageSource,
    pub columns: u16,
    pub rows: u16,
    pub width: u32,
    pub height: u32,
    pub background: ImageBackground,
}

struct Request {
    key: Key,
    active: Arc<AtomicBool>,
}

struct Result {
    request: Request,
    payload: Option<Encoded>,
}

pub(super) struct Pictures {
    jobs: mpsc::SyncSender<Request>,
    results: async_channel::Receiver<Result>,
    pending: HashMap<Key, Arc<AtomicBool>>,
    wanted: HashSet<Key>,
    cache: VecDeque<(Key, Option<Encoded>)>,
    bytes: usize,
}

impl Pictures {
    pub(super) fn start(load: ImageLoader) -> Option<Self> {
        let (jobs, input) = mpsc::sync_channel::<Request>(QUEUE_SIZE);
        let (output, results) = async_channel::channel(QUEUE_SIZE);
        std::thread::Builder::new()
            .name("e-image".into())
            .spawn(move || {
                while let Ok(request) = input.recv() {
                    let payload = request
                        .active
                        .load(Ordering::Relaxed)
                        .then(|| {
                            std::panic::catch_unwind(|| prepare(&request.key, load))
                                .ok()
                                .flatten()
                        })
                        .flatten();
                    if output.blocking_send(Result { request, payload }).is_err() {
                        break;
                    }
                }
            })
            .ok()?;
        Some(Self {
            jobs,
            results,
            pending: HashMap::new(),
            wanted: HashSet::new(),
            cache: VecDeque::new(),
            bytes: 0,
        })
    }

    pub(super) fn get(&mut self, key: Key) -> Option<&Encoded> {
        self.wanted.insert(key.clone());
        if let Some(index) = self.cache.iter().position(|(stored, _)| *stored == key) {
            let entry = self.cache.remove(index)?;
            self.cache.push_back(entry);
            return self.cache.back()?.1.as_ref();
        }
        if !self.pending.contains_key(&key) {
            let active = Arc::new(AtomicBool::new(true));
            let request = Request {
                key: key.clone(),
                active: active.clone(),
            };
            if self.jobs.try_send(request).is_ok() {
                self.pending.insert(key, active);
            }
        }
        None
    }

    pub(super) fn finish_frame(&mut self) {
        self.pending.retain(|key, active| {
            let needed = self.wanted.contains(key);
            active.store(needed, Ordering::Relaxed);
            needed
        });
        self.cache
            .retain(|(key, payload)| payload.is_some() || self.wanted.contains(key));
        self.wanted.clear();
    }

    pub(super) fn invalidate(&mut self) {
        self.wanted.clear();
        self.finish_frame();
        self.cache.clear();
        self.bytes = 0;
    }

    pub(super) async fn completed(&mut self) {
        let Some(result) = self.results.recv().await else {
            return std::future::pending().await;
        };
        let Request { key, active } = result.request;
        if !self
            .pending
            .get(&key)
            .is_some_and(|token| Arc::ptr_eq(token, &active))
        {
            return;
        }
        self.pending.remove(&key);
        self.bytes += result.payload.as_ref().map_or(0, Encoded::bytes);
        self.cache.push_back((key, result.payload));
        while self.cache.len() > CACHE_ENTRIES || self.bytes > CACHE_BYTES {
            if let Some((_, payload)) = self.cache.pop_front() {
                self.bytes -= payload.as_ref().map_or(0, Encoded::bytes);
            }
        }
    }
}

impl Drop for Pictures {
    fn drop(&mut self) {
        self.invalidate();
    }
}

fn prepare(key: &Key, load: ImageLoader) -> Option<Encoded> {
    let reference = &key.source.reference;
    let bytes = load(
        &key.source.workspace,
        &reference.target,
        reference.kind == PathKind::Markdown,
    )?;
    if bytes.len() > MAX_SOURCE_BYTES {
        return None;
    }
    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    if !matches!(
        reader.format(),
        Some(ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::WebP)
    ) {
        return None;
    }
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_SOURCE_EDGE);
    limits.max_image_height = Some(MAX_SOURCE_EDGE);
    limits.max_alloc = Some(96 * 1024 * 1024);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().ok()?;
    let (w, h) = decoder.dimensions();
    if w == 0 || h == 0 || u64::from(w) * u64::from(h) > MAX_SOURCE_PIXELS {
        return None;
    }
    let orientation = decoder.orientation().ok();
    let mut source = DynamicImage::from_decoder(decoder).ok()?;
    if let Some(orientation) = orientation {
        source.apply_orientation(orientation);
    }
    let canvas_size = match key.background {
        ImageBackground::Transparent => bounded_canvas(key.width, key.height, MAX_KITTY_PIXELS),
        ImageBackground::Matte(_) => {
            if u64::from(key.width) * u64::from(key.height) > u64::from(MAX_SIXEL_PIXELS) {
                return None;
            }
            (key.width, key.height)
        }
    };
    let mut pixels = fit(source, (key.width, key.height), canvas_size);
    let payload = match key.background {
        ImageBackground::Transparent => Encoded::Kitty(KittyImage::new(pixels)),
        ImageBackground::Matte(matte) => {
            apply_sixel_matte(&mut pixels, matte);
            let sixel = Sixel::new(
                DynamicImage::ImageRgba8(pixels),
                Size::new(key.columns, key.rows),
                false,
            )
            .ok()?;
            Encoded::Sixel(Protocol::Sixel(sixel))
        }
    };
    let limit = match key.background {
        ImageBackground::Transparent => MAX_KITTY_PAYLOAD,
        ImageBackground::Matte(_) => MAX_SIXEL_PAYLOAD,
    };
    (payload.bytes() <= limit).then_some(payload)
}

fn bounded_canvas(width: u32, height: u32, max: u32) -> (u32, u32) {
    let scale = (f64::from(max) / (f64::from(width) * f64::from(height)))
        .sqrt()
        .min(1.0);
    (
        (f64::from(width) * scale).floor().max(1.0) as u32,
        (f64::from(height) * scale).floor().max(1.0) as u32,
    )
}

fn fit(
    source: DynamicImage,
    (display_width, display_height): (u32, u32),
    (width, height): (u32, u32),
) -> RgbaImage {
    let scale = (f64::from(width) / f64::from(source.width()))
        .min(f64::from(height) / f64::from(source.height()))
        .min(f64::from(width) / f64::from(display_width))
        .min(f64::from(height) / f64::from(display_height));
    let w = (scale * f64::from(source.width())).round().max(1.0) as u32;
    let h = (scale * f64::from(source.height())).round().max(1.0) as u32;
    let source = if (w, h) == (source.width(), source.height()) {
        source.into_rgba8()
    } else {
        source
            .resize_exact(w, h, imageops::FilterType::Triangle)
            .into_rgba8()
    };
    let mut canvas = RgbaImage::new(width, height);
    imageops::replace(
        &mut canvas,
        &source,
        i64::from((width - source.width()) / 2),
        i64::from((height - source.height()) / 2),
    );
    canvas
}
