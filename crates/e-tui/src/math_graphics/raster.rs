use ab_glyph::Font;
use image::{Rgba, RgbaImage};
use ratex_font::FontId;
use ratex_types::{
    color::Color,
    display_item::{DisplayItem, DisplayList},
    math_style::MathStyle,
    path_command::PathCommand,
};

use super::{rgb, MathImage, MAX_PIXELS};

pub(super) fn raster(
    image: &MathImage,
    cell_width: u16,
    cell_height: f64,
    retain_double_density: bool,
) -> Option<RgbaImage> {
    if image.source.len() > 1024 || image.width == 0 || image.height == 0 {
        return None;
    }
    let (r, g, b) = rgb(image.foreground)?;
    let width = u32::from(image.width) * u32::from(cell_width);
    let height = (f64::from(image.height) * cell_height).round() as u32;
    let logical_pixels = u64::from(width) * u64::from(height);
    if logical_pixels > MAX_PIXELS || width < 8 || height < 8 {
        return None;
    }

    let ast = ratex_parser::parse(&image.source).ok()?;
    let [r, g, b] = [r, g, b].map(|channel| f32::from(channel) / 255.0);
    let layout = ratex_layout::layout(
        &ast,
        &ratex_layout::LayoutOptions {
            style: MathStyle::Display,
            color: Color::rgb(r, g, b),
            ..Default::default()
        },
    );
    ratex_layout::validate_layout(&layout).ok()?;
    let mut display = ratex_layout::to_display_list(&layout);
    if display.items.len() > 1024 || display.items.is_empty() {
        return None;
    }
    let padding =
        measure_ink(&mut display)?.max(f64::from(cell_width).min(cell_height) as f32 / 8.0);
    let inset = 2.0 * f64::from(padding) + 0.125; // Allow for renderer rounding.
    let preferred_em = cell_height * if image.height > 1 { 2.0 } else { 1.2 };
    let font_size = preferred_em
        .min((f64::from(width) - inset) / display.width)
        .min((f64::from(height) - inset) / display.total_height()) as f32;
    if !font_size.is_finite() || font_size < 8.0 {
        return None;
    }

    let source_scale = if retain_double_density && logical_pixels <= MAX_PIXELS / 4 {
        2
    } else {
        1
    };
    let (source_width, source_height) = (width * source_scale, height * source_scale);
    // Keep the 2x samples when possible; otherwise supersample small vector outlines as before.
    let preferred_samples = if source_scale > 1 {
        source_scale
    } else if font_size < 18.0 {
        3
    } else if font_size < 40.0 {
        2
    } else {
        1
    };
    let sample_range = source_scale..=preferred_samples;
    let (samples, png_width, png_height) = sample_range.rev().find_map(|samples| {
        let dpr = samples as f32;
        let reduction = samples / source_scale;
        // Use the renderer's f32 dimension calculation to bound its temporary raster.
        let em_px = font_size * dpr;
        let pad_px = padding * dpr;
        let png_width = (display.width as f32 * em_px + 2.0 * pad_px).ceil() as u32;
        let png_height = (display.total_height() as f32 * em_px + 2.0 * pad_px).ceil() as u32;
        (u64::from(png_width) * u64::from(png_height) <= MAX_PIXELS
            && png_width.div_ceil(reduction) <= source_width
            && png_height.div_ceil(reduction) <= source_height)
            .then_some((samples, png_width, png_height))
    })?;
    let png = ratex_render::render_to_png(
        &display,
        &ratex_render::RenderOptions {
            font_size,
            padding,
            device_pixel_ratio: samples as f32,
            background_color: Color::new(0.0, 0.0, 0.0, 0.0),
            ..Default::default()
        },
    )
    .ok()?;
    let pixels = image::load_from_memory_with_format(&png, image::ImageFormat::Png)
        .ok()?
        .into_rgba8();
    if pixels.dimensions() != (png_width, png_height) {
        return None;
    }
    let reduction = samples / source_scale;
    let pixels = if reduction > 1 {
        downsample(&pixels, reduction)
    } else {
        pixels
    };
    let mut canvas = RgbaImage::new(source_width, source_height);
    image::imageops::replace(
        &mut canvas,
        &pixels,
        i64::from((source_width - pixels.width()) / 2),
        i64::from((source_height - pixels.height()) / 2),
    );
    Some(canvas)
}

fn measure_ink(display: &mut DisplayList) -> Option<f32> {
    // Never let the renderer resolve system fonts for missing embedded glyphs.
    for item in &display.items {
        if let DisplayItem::GlyphPath { font, .. } = item {
            if matches!(
                FontId::parse(font)?,
                FontId::CjkRegular | FontId::CjkFallback | FontId::EmojiFallback
            ) {
                return None;
            }
        }
    }
    let fonts = ratex_font_loader::load_fonts_for_items_parsed("", &display.items).ok()?;
    let (mut left, mut top) = (f64::INFINITY, f64::INFINITY);
    let (mut right, mut bottom) = (f64::NEG_INFINITY, f64::NEG_INFINITY);
    let mut include = |x: f64, y: f64| {
        if !x.is_finite() || !y.is_finite() {
            return None;
        }
        left = left.min(x);
        top = top.min(y);
        right = right.max(x);
        bottom = bottom.max(y);
        Some(())
    };
    // Layout advances can miss italic bearings or negative spacing. Fit the ink
    // around the shared baseline instead, retaining all internal TeX spacing.
    let mut padding: f32 = 1.5;
    for item in &display.items {
        match item {
            DisplayItem::GlyphPath {
                x,
                y,
                scale,
                font,
                char_code,
                ..
            } => {
                let id = FontId::parse(font)?;
                let font = fonts.get(&id)?;
                let glyph = font.glyph_id(ratex_font::katex_ttf_glyph_char(id, *char_code));
                if glyph.0 == 0 || !scale.is_finite() || *scale <= 0.0 {
                    return None;
                }
                let bounds = font.outline(glyph)?.bounds;
                let em = *scale / f64::from(font.units_per_em()?);
                include(
                    x + f64::from(bounds.min.x) * em,
                    y - f64::from(bounds.min.y) * em,
                )?;
                include(
                    x + f64::from(bounds.max.x) * em,
                    y - f64::from(bounds.max.y) * em,
                )?;
            }
            DisplayItem::Rect {
                x,
                y,
                width,
                height,
                ..
            } => {
                include(*x, *y)?;
                include(x + width, y + height)?;
            }
            DisplayItem::Line {
                x,
                y,
                width,
                thickness,
                dashed,
                ..
            } => {
                include(*x, y - thickness / 2.0)?;
                include(x + width, y + thickness / 2.0)?;
                if *dashed {
                    padding = padding.max(3.0); // RaTeX's minimum-width tail dash can overhang.
                }
            }
            DisplayItem::Path {
                x,
                y,
                commands,
                fill,
                ..
            } => {
                if !*fill {
                    padding = padding.max(4.0); // Include the rasterizer's stroked joins.
                }
                let mut point = |cx, cy| include(x + cx, y + cy);
                for command in commands {
                    match *command {
                        PathCommand::MoveTo { x, y } | PathCommand::LineTo { x, y } => point(x, y)?,
                        PathCommand::QuadTo { x1, y1, x, y } => {
                            point(x1, y1)?;
                            point(x, y)?;
                        }
                        PathCommand::CubicTo {
                            x1,
                            y1,
                            x2,
                            y2,
                            x,
                            y,
                        } => {
                            point(x1, y1)?;
                            point(x2, y2)?;
                            point(x, y)?;
                        }
                        PathCommand::Close => {}
                    }
                }
            }
        }
    }
    display.width = right - left;
    display.height = bottom - top;
    display.depth = 0.0;
    if !display.width.is_finite()
        || !display.height.is_finite()
        || display.width <= 0.0
        || display.height <= 0.0
    {
        return None;
    }
    for item in &mut display.items {
        let (x, y) = match item {
            DisplayItem::GlyphPath { x, y, .. }
            | DisplayItem::Rect { x, y, .. }
            | DisplayItem::Line { x, y, .. }
            | DisplayItem::Path { x, y, .. } => (x, y),
        };
        *x -= left;
        *y -= top;
    }
    Some(padding)
}

fn downsample(source: &RgbaImage, samples: u32) -> RgbaImage {
    let (width, height) = source.dimensions();
    let area = samples * samples;
    // Average premultiplied coverage, then return straight RGBA for Kitty and
    // Sixel's matte. A partial block at the right/bottom has transparent padding.
    RgbaImage::from_fn(width.div_ceil(samples), height.div_ceil(samples), |x, y| {
        let (x, y) = (x * samples, y * samples);
        let mut sums = [0u32; 4];
        for row in y..(y + samples).min(height) {
            for col in x..(x + samples).min(width) {
                let [r, g, b, a] = source.get_pixel(col, row).0.map(u32::from);
                sums[0] += r * a;
                sums[1] += g * a;
                sums[2] += b * a;
                sums[3] += a;
            }
        }
        let coverage = sums[3];
        let alpha = (coverage + area / 2) / area;
        if alpha == 0 {
            return Rgba([0, 0, 0, 0]);
        }
        let channel = |i: usize| ((sums[i] + coverage / 2) / coverage) as u8;
        Rgba([channel(0), channel(1), channel(2), alpha as u8])
    })
}
