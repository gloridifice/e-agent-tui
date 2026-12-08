use std::sync::{
    atomic::{AtomicU64, Ordering},
    Arc,
};

use ratatui::layout::Rect;

pub(crate) const MAX_TILES: usize = 12;
pub(crate) const MAX_MARKDOWN_IMAGES: usize = 24;
static NEXT_IMAGE_REVISION: AtomicU64 = AtomicU64::new(1);
const MIN_TILE_WIDTH: u16 = 8;
const MAX_GROUP_WIDTH: u16 = 80;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum PathKind {
    Markdown,
    File,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct ImageReference {
    pub target: Arc<str>,
    pub kind: PathKind,
    revision: u64,
}

impl ImageReference {
    pub(crate) fn filename(&self) -> &str {
        let target = self.target.as_ref();
        let path = match self.kind {
            PathKind::Markdown => target
                .split_once(['?', '#'])
                .map_or(target, |(path, _)| path),
            PathKind::File => target,
        };
        path.rsplit(['/', '\\'])
            .next()
            .filter(|name| !name.is_empty())
            .unwrap_or(target)
    }

    pub(crate) fn new(target: &str, kind: PathKind) -> Self {
        Self {
            target: Arc::from(target),
            kind,
            revision: NEXT_IMAGE_REVISION.fetch_add(1, Ordering::Relaxed),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct ImageSource {
    pub workspace: Arc<str>,
    pub reference: ImageReference,
}

impl ImageSource {
    pub(crate) fn file(workspace: &str, path: &str) -> Option<Self> {
        let (_, extension) = path.rsplit_once('.')?;
        if !["png", "jpg", "jpeg", "webp"]
            .iter()
            .any(|ext| extension.eq_ignore_ascii_case(ext))
            || !local_target(path)
        {
            return None;
        }
        Some(Self {
            workspace: Arc::from(workspace),
            reference: ImageReference::new(path, PathKind::File),
        })
    }

    pub(crate) fn same_file(&self, other: &Self) -> bool {
        self.workspace == other.workspace && self.reference.target == other.reference.target
    }
}

pub(crate) fn local_target(path: &str) -> bool {
    !path.is_empty()
        && path.len() <= 4096
        && !path.chars().any(char::is_control)
        && !path.starts_with("//")
        && !path.starts_with('\\')
        && !path.starts_with(['#', '?'])
        && match path.split_once(':') {
            None => true,
            Some((drive, rest)) => {
                cfg!(windows)
                    && drive.len() == 1
                    && drive.as_bytes()[0].is_ascii_alphabetic()
                    && rest.starts_with(['/', '\\'])
                    && !rest.contains(':')
            }
        }
}

#[derive(Debug, Clone)]
pub(crate) struct PictureTile {
    pub source: ImageSource,
    pub rect: Rect,
    pub single_max_rows: Option<u16>,
}

pub(crate) type SourceSizes = Arc<std::collections::VecDeque<(ImageSource, (u32, u32))>>;

#[derive(Clone, Debug)]
pub(crate) struct PictureLayout {
    pub cell_width: u16,
    pub cell_height: f64,
    pub sizes: SourceSizes,
}

impl PartialEq for PictureLayout {
    fn eq(&self, other: &Self) -> bool {
        self.cell_width == other.cell_width
            && self.cell_height == other.cell_height
            && Arc::ptr_eq(&self.sizes, &other.sizes)
    }
}

impl PictureLayout {
    pub fn rows(&self, source: &ImageSource, columns: u16, max_rows: u16) -> u16 {
        self.sizes
            .iter()
            .find(|(key, _)| key == source)
            .map_or(1, |(_, size)| {
                fitted_rows(
                    *size,
                    u32::from(columns) * u32::from(self.cell_width),
                    (self.cell_height * f64::from(max_rows)).round() as u32,
                    max_rows,
                )
            })
    }
}

pub(crate) fn fitted_rows(
    (w, h): (u32, u32),
    width: u32,
    canvas_height: u32,
    max_rows: u16,
) -> u16 {
    let height = f64::from(width.min(w)) * f64::from(h) / f64::from(w);
    ((height * f64::from(max_rows) / f64::from(canvas_height)).ceil() as u16).clamp(1, max_rows)
}

pub(crate) fn collage(width: u16, max_height: u16, count: usize) -> Vec<Rect> {
    let width = (width / 2).min(MAX_GROUP_WIDTH);
    let count = count.min(MAX_TILES);
    if width < MIN_TILE_WIDTH || max_height < 2 || count == 0 {
        return Vec::new();
    }
    let height = |tile_width: u16| tile_width.div_ceil(3).clamp(2, max_height);
    let half = (width - 1) / 2;
    if count == 1 || half < MIN_TILE_WIDTH {
        let h = height(width);
        return (0..count)
            .map(|index| Rect::new(0, index as u16 * (h + 1), width, h))
            .collect();
    }
    if count == 3 && max_height >= 5 && width >= 2 * MIN_TILE_WIDTH + 3 {
        let lead = (width * 3 / 5).clamp(half, width - MIN_TILE_WIDTH - 1);
        let side = width - lead - 1;
        let h = height(lead).max(5);
        let top = (h - 1) / 2;
        return vec![
            Rect::new(0, 0, lead, h),
            Rect::new(lead + 1, 0, side, top),
            Rect::new(lead + 1, top + 1, side, h - top - 1),
        ];
    }
    let h = height(half);
    (0..count)
        .map(|index| {
            let y = (index / 2) as u16 * (h + 1);
            if count % 2 == 1 && index + 1 == count {
                Rect::new(0, y, width, h)
            } else if index % 2 == 0 {
                Rect::new(0, y, half, h)
            } else {
                Rect::new(half + 1, y, width - half - 1, h)
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collage_fits_half_width_and_keeps_read_order_without_overlap() {
        for width in [16, 33, 35, 79, 160, 500] {
            for count in 1..=MAX_TILES {
                let tiles = collage(width, 8, count);
                assert_eq!(tiles.len(), count);
                for (index, tile) in tiles.iter().enumerate() {
                    assert!(tile.right() <= width / 2);
                    assert!((2..=8).contains(&tile.height));
                    assert!(tiles[index + 1..].iter().all(|next| {
                        (tile.y, tile.x) <= (next.y, next.x) && tile.intersection(*next).is_empty()
                    }));
                }
            }
        }
        let three = collage(80, 8, 3);
        assert_eq!(three[0].height, three[2].bottom());
        assert!(three[0].width > three[1].width);
        assert_eq!(three[1].x, three[2].x);
        assert_eq!(collage(80, 8, 5)[4].width, 40);
        assert_eq!(collage(32, 8, 3)[1].x, 0);
    }
}
