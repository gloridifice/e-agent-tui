use std::io::{self, IsTerminal, Write};
use std::time::Duration;

use ratatui::style::Color;
use ratatui_image::{picker::ProtocolType, FontSize};

pub(super) const BUDGET: Duration = Duration::from_millis(500);
pub(super) const MAX_PROBE_BYTES: usize = 65536;

#[cfg(windows)]
pub(super) fn request_cell_pixels() -> io::Result<()> {
    let mut out = io::stdout().lock();
    out.write_all(b"\x1b[16t")?;
    out.flush()
}

fn cell_font(width: u16, height: u16) -> Option<FontSize> {
    ((1..=128).contains(&width) && (1..=256).contains(&height))
        .then(|| FontSize::new(width, height))
}

pub(super) fn parse_cell_pixels(params: &str) -> Option<FontSize> {
    let (h, w) = params.strip_prefix("6;")?.split_once(';')?;
    if !h.bytes().chain(w.bytes()).all(|b| b.is_ascii_digit()) {
        return None;
    }
    cell_font(w.parse().ok()?, h.parse().ok()?)
}

#[cfg(unix)]
pub(crate) fn window_cell_font(viewport: Option<(u16, u16)>) -> Option<FontSize> {
    let size = crossterm::terminal::window_size().ok()?;
    if viewport.is_some_and(|viewport| viewport != (size.columns, size.rows)) {
        return None;
    }
    cell_font(
        size.width.checked_div(size.columns)?,
        size.height.checked_div(size.rows)?,
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ControlReply {
    Kitty,
    Background,
}

impl ControlReply {
    pub(super) fn from_introducer(byte: u8) -> Option<Self> {
        match byte {
            b'_' => Some(Self::Kitty),
            b']' => Some(Self::Background),
            _ => None,
        }
    }

    pub(super) fn prefix(self) -> &'static [u8] {
        match self {
            Self::Kitty => b"\x1b_Gi=",
            Self::Background => b"\x1b]11;",
        }
    }

    pub(super) fn max_body(self) -> usize {
        match self {
            Self::Kitty => 512,
            Self::Background => b"rgb:ffff/ffff/ffff".len(),
        }
    }
}

#[derive(Debug, Default, Copy, Clone)]
pub(crate) struct GraphicsProbe {
    kitty: Option<bool>,
    sixel: Option<bool>,
    font: Option<FontSize>,
    default_bg: Option<Color>,
}

impl GraphicsProbe {
    pub(super) fn start() -> Option<Self> {
        let stdin = io::stdin();
        let stdout = io::stdout();
        if !stdin.is_terminal()
            || !stdout.is_terminal()
            || std::env::var("EAGENT_DISABLE_GRAPHICS").as_deref() == Ok("1")
            || std::env::var_os("TMUX").is_some()
            || std::env::var_os("STY").is_some()
            || std::env::var("TERM_PROGRAM").is_ok_and(|s| matches!(s.as_str(), "tmux" | "screen"))
            || std::env::var("TERM").is_ok_and(|s| s.starts_with("tmux") || s.starts_with("screen"))
        {
            return None;
        }
        let mut out = stdout.lock();
        out.write_all(
            b"\x1b_Gi=31,s=1,v=1,a=q,t=d,f=32;AAAA/w==\x1b\\\x1b[c\x1b[16t\x1b]11;?\x1b\\",
        )
        .and_then(|()| out.flush())
        .ok()?;
        Some(Self::default())
    }

    pub(super) fn reply(&mut self, kind: ControlReply, body: &[u8]) {
        match kind {
            ControlReply::Kitty if self.kitty != Some(true) => {
                if let Some(status) = body.strip_prefix(b"31;") {
                    self.kitty = Some(status == b"OK");
                }
            }
            ControlReply::Background if self.default_bg.is_none() => {
                self.default_bg = parse_background(body);
            }
            _ => {}
        }
    }

    pub(super) fn csi(&mut self, params: &str, final_byte: u8) {
        match final_byte {
            b'c' => {
                if let Some(list) = params.strip_prefix('?') {
                    if list
                        .split(';')
                        .all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
                        && self.sixel != Some(true)
                    {
                        self.sixel = Some(list.split(';').any(|p| p == "4"));
                    }
                }
            }
            b't' => self.font = parse_cell_pixels(params).or(self.font),
            _ => {}
        }
    }

    pub(super) fn done(self) -> bool {
        (self.kitty == Some(false) && self.sixel == Some(false))
            || (self.font.is_some()
                && (self.kitty == Some(true)
                    || (self.kitty == Some(false)
                        && self.sixel == Some(true)
                        && self.default_bg.is_some())))
    }

    pub(crate) fn selected(self) -> Option<(ProtocolType, FontSize, Option<Color>)> {
        let protocol = if self.kitty == Some(true) {
            ProtocolType::Kitty
        } else if self.sixel == Some(true) {
            ProtocolType::Sixel
        } else {
            return None;
        };
        let font = self.font;
        #[cfg(unix)]
        let font = font.or_else(|| window_cell_font(None));
        let font = font?;
        let default_bg = if protocol == ProtocolType::Sixel {
            self.default_bg
        } else {
            None
        };
        Some((protocol, font, default_bg))
    }
}

fn parse_background(body: &[u8]) -> Option<Color> {
    fn channel(hex: &str) -> Option<u8> {
        if !(1..=4).contains(&hex.len()) || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let value = u32::from_str_radix(hex, 16).ok()?;
        let max = (1 << (4 * hex.len())) - 1;
        Some(((value * 255 + max / 2) / max) as u8)
    }

    let mut parts = std::str::from_utf8(body)
        .ok()?
        .strip_prefix("rgb:")?
        .split('/');
    let color = Color::Rgb(
        channel(parts.next()?)?,
        channel(parts.next()?)?,
        channel(parts.next()?)?,
    );
    parts.next().is_none().then_some(color)
}
