use ratatui::buffer::{Buffer, Cell};
use ratatui::style::{Color, Modifier};
use std::fmt::Write;
use unicode_width::UnicodeWidthStr;

const CELL_WIDTH: f64 = 9.6;
const CELL_HEIGHT: f64 = 20.0;
const FONT_SIZE: f64 = 16.0;
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Theme {
    Light,
    Dark,
}

impl Theme {
    fn colours(self) -> (u32, u32) {
        match self {
            Theme::Light => (0x121212, 0xe8e2d2),
            Theme::Dark => (0xefefef, 0x191919),
        }
    }
}

pub(super) fn to_text(buf: &Buffer) -> String {
    let mut out = String::new();
    for y in 0..buf.area.height {
        let mut line = String::new();
        let mut skip = 0;
        for x in 0..buf.area.width {
            if skip > 0 {
                skip -= 1;
                continue;
            }
            let sym = buf[(x, y)].symbol();
            skip = sym.width().saturating_sub(1);
            line.push_str(sym);
        }
        out.push_str(line.trim_end());
        out.push('\n');
    }
    out
}

pub(super) fn to_svg(buf: &Buffer, theme: Theme) -> String {
    let pal = theme.colours();
    let width = f64::from(buf.area.width) * CELL_WIDTH;
    let height = f64::from(buf.area.height) * CELL_HEIGHT;
    let mut svg = String::new();
    let _ = writeln!(
        svg,
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{width:.2}\" height=\"{height:.2}\" viewBox=\"0 0 {width:.2} {height:.2}\">"
    );

    for y in 0..buf.area.height {
        let mut x = 0;
        while x < buf.area.width {
            let bg = colours(&buf[(buf.area.x + x, buf.area.y + y)], pal).1;
            let start = x;
            x += 1;
            while x < buf.area.width && colours(&buf[(buf.area.x + x, buf.area.y + y)], pal).1 == bg
            {
                x += 1;
            }
            rect(
                &mut svg,
                f64::from(start) * CELL_WIDTH,
                f64::from(y) * CELL_HEIGHT,
                f64::from(x - start) * CELL_WIDTH,
                CELL_HEIGHT,
                bg,
                1.0,
            );
        }
    }

    svg.push_str("<g font-family=\"Menlo, monospace\" font-size=\"16\">\n");
    let mut blocks = Vec::new();
    for y in 0..buf.area.height {
        let mut x = 0;
        while x < buf.area.width {
            let cell = &buf[(buf.area.x + x, buf.area.y + y)];
            let symbol = cell.symbol();
            let cells = symbol.width().max(1).min(usize::from(buf.area.width - x));
            let px = f64::from(x) * CELL_WIDTH;
            let py = f64::from(y) * CELL_HEIGHT;
            let fg = colours(cell, pal).0;
            if !symbol.trim().is_empty() && !cell.modifier.contains(Modifier::HIDDEN) {
                let mut chars = symbol.chars();
                let single = chars.next().filter(|_| chars.next().is_none());
                match single {
                    Some(ch @ '\u{2580}'..='\u{259f}') => block(&mut blocks, ch, x, y, fg),
                    Some(ch @ '\u{2800}'..='\u{28ff}') => braille(&mut svg, ch, px, py, fg),
                    _ => {
                        let weight = if cell.modifier.contains(Modifier::BOLD) {
                            700
                        } else {
                            400
                        };
                        let _ = write!(
                            svg,
                            "<text x=\"{px:.2}\" y=\"{:.2}\" fill=\"#{fg:06x}\" font-weight=\"{weight}\" textLength=\"{:.2}\" lengthAdjust=\"spacingAndGlyphs\">",
                            py + FONT_SIZE,
                            cells as f64 * CELL_WIDTH,
                        );
                        escape_text(&mut svg, symbol);
                        svg.push_str("</text>\n");
                    }
                }
            }
            x += cells as u16;
        }
    }
    paint_blocks(&mut svg, blocks);
    svg.push_str("</g>\n</svg>\n");
    svg
}

fn rect(svg: &mut String, x: f64, y: f64, w: f64, h: f64, colour: u32, opacity: f64) {
    let _ = writeln!(
        svg,
        "<rect x=\"{x:.2}\" y=\"{y:.2}\" width=\"{w:.2}\" height=\"{h:.2}\" fill=\"#{colour:06x}\" fill-opacity=\"{opacity:.2}\"/>"
    );
}

struct BlockRect {
    x: u32,
    y: u32,
    w: u32,
    h: u32,
    colour: u32,
    opacity: u8,
}

fn paint_blocks(svg: &mut String, mut blocks: Vec<BlockRect>) {
    blocks.sort_unstable_by_key(|r| (r.y, r.h, r.colour, r.opacity, r.x));
    let mut runs: Vec<BlockRect> = Vec::new();
    for r in blocks {
        if let Some(last) = runs.last_mut()
            && (last.y, last.h, last.colour, last.opacity) == (r.y, r.h, r.colour, r.opacity)
            && last.x + last.w == r.x
        {
            last.w += r.w;
        } else {
            runs.push(r);
        }
    }
    for r in runs {
        rect(
            svg,
            f64::from(r.x) * CELL_WIDTH / 8.0,
            f64::from(r.y) * CELL_HEIGHT / 8.0,
            f64::from(r.w) * CELL_WIDTH / 8.0,
            f64::from(r.h) * CELL_HEIGHT / 8.0,
            r.colour,
            f64::from(r.opacity) / 4.0,
        );
    }
}

fn block(blocks: &mut Vec<BlockRect>, ch: char, x: u16, y: u16, fg: u32) {
    let mut paint = |dx, dy, w, h, opacity| {
        blocks.push(BlockRect {
            x: u32::from(x) * 8 + dx,
            y: u32::from(y) * 8 + dy,
            w,
            h,
            colour: fg,
            opacity,
        });
    };
    match ch {
        '▀' => paint(0, 0, 8, 4, 4),
        '\u{2581}'..='\u{2588}' => {
            let h = ch as u32 - 0x2580;
            paint(0, 8 - h, 8, h, 4);
        }
        '\u{2589}'..='\u{258f}' => {
            paint(0, 0, 0x2590 - ch as u32, 8, 4);
        }
        '▐' => paint(4, 0, 4, 8, 4),
        '\u{2591}'..='\u{2593}' => {
            paint(0, 0, 8, 8, (ch as u32 - 0x2590) as u8);
        }
        '▔' => paint(0, 0, 8, 1, 4),
        '▕' => paint(7, 0, 1, 8, 4),
        '\u{2596}'..='\u{259f}' => {
            let masks = [
                0b0100, 0b1000, 0b0001, 0b1101, 0b1001, 0b0111, 0b1011, 0b0010, 0b0110, 0b1110,
            ];
            let mask = masks[ch as usize - 0x2596];
            for bit in 0..4 {
                if mask & (1 << bit) != 0 {
                    paint(bit % 2 * 4, bit / 2 * 4, 4, 4, 4);
                }
            }
        }
        _ => unreachable!("only block elements reach this function"),
    }
}

fn braille(svg: &mut String, ch: char, x: f64, y: f64, fg: u32) {
    let bits = ch as u32 - 0x2800;
    for (bit, column, row) in [
        (0, 0, 0),
        (1, 0, 1),
        (2, 0, 2),
        (3, 1, 0),
        (4, 1, 1),
        (5, 1, 2),
        (6, 0, 3),
        (7, 1, 3),
    ] {
        if bits & (1 << bit) != 0 {
            let cx = x + (f64::from(column) + 0.5) * CELL_WIDTH / 2.0;
            let cy = y + (f64::from(row) + 0.5) * CELL_HEIGHT / 4.0;
            let _ = writeln!(
                svg,
                "<circle cx=\"{cx:.2}\" cy=\"{cy:.2}\" r=\"1.20\" fill=\"#{fg:06x}\"/>"
            );
        }
    }
}

fn escape_text(svg: &mut String, text: &str) {
    for ch in text.chars() {
        match ch {
            '&' => svg.push_str("&amp;"),
            '<' => svg.push_str("&lt;"),
            '>' => svg.push_str("&gt;"),
            '"' => svg.push_str("&quot;"),
            '\'' => svg.push_str("&apos;"),
            '\u{0}'..='\u{8}' | '\u{b}'..='\u{c}' | '\u{e}'..='\u{1f}' => svg.push('\u{fffd}'),
            _ => svg.push(ch),
        }
    }
}

fn colours(cell: &Cell, pal: (u32, u32)) -> (u32, u32) {
    let fg = colour(cell.fg, pal.0);
    let bg = colour(cell.bg, pal.1);
    if cell.modifier.contains(Modifier::REVERSED) {
        (bg, fg)
    } else {
        (fg, bg)
    }
}

fn colour(colour: Color, default: u32) -> u32 {
    let index = match colour {
        Color::Reset => return default,
        Color::Rgb(r, g, b) => return (u32::from(r) << 16) | (u32::from(g) << 8) | u32::from(b),
        Color::Black => 0,
        Color::Red => 1,
        Color::Green => 2,
        Color::Yellow => 3,
        Color::Blue => 4,
        Color::Magenta => 5,
        Color::Cyan => 6,
        Color::Gray => 7,
        Color::DarkGray => 8,
        Color::LightRed => 9,
        Color::LightGreen => 10,
        Color::LightYellow => 11,
        Color::LightBlue => 12,
        Color::LightMagenta => 13,
        Color::LightCyan => 14,
        Color::White => 15,
        Color::Indexed(index) => index,
    };
    match index {
        0..=15 => [
            0x000000, 0x800000, 0x008000, 0x808000, 0x000080, 0x800080, 0x008080, 0xc0c0c0,
            0x808080, 0xff0000, 0x00ff00, 0xffff00, 0x0000ff, 0xff00ff, 0x00ffff, 0xffffff,
        ][usize::from(index)],
        16..=231 => {
            let i = u32::from(index - 16);
            let level = |v| if v == 0 { 0 } else { 55 + v * 40 };
            (level(i / 36) << 16) | (level(i / 6 % 6) << 8) | level(i % 6)
        }
        232..=255 => u32::from(8 + (index - 232) * 10) * 0x010101,
    }
}
