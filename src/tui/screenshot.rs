use ratatui::buffer::{Buffer, Cell};
use ratatui::style::{Color, Modifier};
use std::fmt::Write;
use unicode_width::UnicodeWidthStr;

const CELL_WIDTH: f64 = 9.6;
const CELL_HEIGHT: f64 = 22.0;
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
    let width = f64::from(buf.area.width) * CELL_WIDTH + 40.0;
    let height = f64::from(buf.area.height) * CELL_HEIGHT + 40.0;
    let mut svg = String::new();
    let border = match theme {
        Theme::Light => 0xc9c2b0,
        Theme::Dark => 0x333333,
    };
    let _ = writeln!(
        svg,
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{width:.2}\" height=\"{height:.2}\" viewBox=\"0 0 {width:.2} {height:.2}\">"
    );
    let _ = writeln!(
        svg,
        "<rect x=\"0.5\" y=\"0.5\" width=\"{:.2}\" height=\"{:.2}\" rx=\"10\" fill=\"#{:06x}\" stroke=\"#{border:06x}\"/>",
        width - 1.0,
        height - 1.0,
        pal.1
    );
    svg.push_str("<g transform=\"translate(20 20)\" font-family=\"'JetBrains Mono NL','JetBrains Mono','SF Mono',Menlo,'Apple SD Gothic Neo',monospace\" font-size=\"16\" style=\"font-variant-ligatures:none\">\n");
    let mut blocks = Vec::new();
    for y in 0..buf.area.height {
        let mut x = 0;
        while x < buf.area.width {
            let cell = &buf[(buf.area.x + x, buf.area.y + y)];
            let symbol = cell.symbol();
            let cells = symbol.width().max(1).min(usize::from(buf.area.width - x));
            let px = f64::from(x) * CELL_WIDTH;
            let py = f64::from(y) * CELL_HEIGHT;
            let (fg, bg) = colours(cell, pal);
            if bg != pal.1 {
                rect(
                    &mut svg,
                    px,
                    py,
                    cells as f64 * CELL_WIDTH,
                    CELL_HEIGHT,
                    bg,
                    1.0,
                );
            }
            if !symbol.trim().is_empty() && !cell.modifier.contains(Modifier::HIDDEN) {
                let ch = symbol.chars().next().unwrap();
                if "─│┃╭╮╰╯└┌┐┘".contains(ch) {
                    line_glyph(&mut svg, ch, px, py, fg);
                } else if ('\u{2580}'..='\u{259f}').contains(&ch) {
                    block(&mut blocks, ch, x, y, fg);
                } else if ('\u{2800}'..='\u{28ff}').contains(&ch) {
                    braille(&mut svg, ch, px, py, fg);
                } else {
                    let marker = "●○▣".contains(ch);
                    let fg = if marker { fg } else { readable(fg, bg) };
                    let weight = if cell.modifier.contains(Modifier::BOLD) {
                        700
                    } else {
                        400
                    };
                    let mut content = symbol.to_string();
                    let mut positions = vec![format!("{px:.2}")];
                    let ascii = symbol.is_ascii();
                    let mut advance = cells as u16;
                    if ascii {
                        while x + advance < buf.area.width {
                            let next = &buf[(buf.area.x + x + advance, buf.area.y + y)];
                            if !next.symbol().is_ascii()
                                || next.symbol().width() != 1
                                || next.fg != cell.fg
                                || next.bg != cell.bg
                                || next.modifier != cell.modifier
                            {
                                break;
                            }
                            positions.push(format!("{:.2}", f64::from(x + advance) * CELL_WIDTH));
                            content.push_str(next.symbol());
                            advance += 1;
                        }
                        if bg != pal.1 {
                            rect(
                                &mut svg,
                                px,
                                py,
                                f64::from(advance) * CELL_WIDTH,
                                CELL_HEIGHT,
                                bg,
                                1.0,
                            );
                        }
                    }
                    let anchor = if ascii { "start" } else { "middle" };
                    let position = if ascii {
                        positions.join(" ")
                    } else {
                        format!("{:.2}", px + cells as f64 * CELL_WIDTH / 2.0)
                    };
                    let size = if cells == 2 { 18.0 } else { FONT_SIZE };
                    let _ = write!(
                        svg,
                        "<text x=\"{position}\" y=\"{:.2}\" fill=\"#{fg:06x}\" font-size=\"{size}\" font-weight=\"{weight}\" text-anchor=\"{anchor}\" xml:space=\"preserve\">",
                        py + if cells == 2 { 18.0 } else { 17.0 }
                    );
                    escape_text(&mut svg, &content);
                    svg.push_str("</text>\n");
                    x += advance;
                    continue;
                }
            }
            x += cells as u16;
        }
    }
    paint_blocks(&mut svg, blocks);
    svg.push_str("</g>\n</svg>\n");
    svg
}

fn line_glyph(svg: &mut String, ch: char, x: f64, y: f64, fg: u32) {
    let cx = x + CELL_WIDTH / 2.0;
    let cy = y + CELL_HEIGHT / 2.0;
    let left = "─╮╯┐┘".contains(ch);
    let right = "─╭╰┌└".contains(ch);
    let up = "│┃╰╯└┘".contains(ch);
    let down = "│┃╭╮┌┐".contains(ch);
    let mut path = String::new();
    if "╭╮╰╯".contains(ch) {
        let radius = CELL_WIDTH / 2.0;
        let ex = if right { x + CELL_WIDTH } else { x };
        let ey = if down { y + CELL_HEIGHT } else { y };
        let sy = if down { cy + radius } else { cy - radius };
        let sweep = u8::from(matches!(ch, '╭' | '╯'));
        let _ = write!(
            path,
            "M{cx:.2},{ey:.2}L{cx:.2},{sy:.2}A{radius:.2},{radius:.2} 0 0 {sweep} {ex:.2},{cy:.2}"
        );
    } else {
        for (yes, ex, ey) in [
            (left, x, cy),
            (right, x + CELL_WIDTH, cy),
            (up, cx, y),
            (down, cx, y + CELL_HEIGHT),
        ] {
            if yes {
                let _ = write!(path, "M{cx:.2},{cy:.2}L{ex:.2},{ey:.2}");
            }
        }
    }
    let stroke = if ch == '┃' { 3 } else { 1 };
    let _ = writeln!(
        svg,
        "<path d=\"{path}\" stroke=\"#{fg:06x}\" stroke-width=\"{stroke}\" fill=\"none\"/>"
    );
}

fn luminance(c: u32) -> f64 {
    let linear = |shift: u32| {
        let v = f64::from((c >> shift) & 255u32) / 255.0;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(16) + 0.7152 * linear(8) + 0.0722 * linear(0)
}

fn contrast(a: u32, b: u32) -> f64 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

fn readable(fg: u32, bg: u32) -> u32 {
    let target = if luminance(bg) > 0.179 { 0 } else { 255 };
    for amount in 0..=255 {
        let channel =
            |shift: u32| (((fg >> shift) & 255u32) * (255 - amount) + target * amount) / 255;
        let mixed = (channel(16) << 16) | (channel(8) << 8) | channel(0);
        if contrast(mixed, bg) >= 4.5 {
            return mixed;
        }
    }
    unreachable!()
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
            let cy = y + 3.0 + (f64::from(row) + 0.5) * 4.0;
            let _ = writeln!(
                svg,
                "<circle cx=\"{cx:.2}\" cy=\"{cy:.2}\" r=\"1.70\" fill=\"#{fg:06x}\"/>"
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

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::layout::Rect;

    #[test]
    fn svg_places_wide_letters_and_vectors_without_stretching() {
        let mut buf = Buffer::empty(Rect::new(0, 0, 8, 1));
        buf.set_string(0, 0, "한─│┃╭▌", ratatui::style::Style::default());
        let svg = to_svg(&buf, Theme::Light);
        assert!(svg.contains("x=\"9.60\""));
        assert!(svg.contains("font-size=\"18\""));
        assert!(svg.contains("text-anchor=\"middle\""));
        assert!(!svg.contains("textLength"));
        assert!(!svg.contains("lengthAdjust"));
        assert!(!svg.contains('─'));
        assert!(!svg.contains('│'));
        assert!(!svg.contains('┃'));
        assert!(!svg.contains('╭'));
        assert!(!svg.contains('▌'));
        assert!(svg.contains("width=\"116.80\" height=\"62.00\""));
    }

    #[test]
    fn rounded_corners_and_braille_fit_the_cell_grid() {
        for (ch, sweep, end) in [
            ('╭', 1, "9.60,11.00"),
            ('╮', 0, "0.00,11.00"),
            ('╰', 0, "9.60,11.00"),
            ('╯', 1, "0.00,11.00"),
        ] {
            let mut svg = String::new();
            line_glyph(&mut svg, ch, 0.0, 0.0, 0);
            assert!(svg.contains(&format!("A4.80,4.80 0 0 {sweep} {end}")));
        }
        let mut svg = String::new();
        line_glyph(&mut svg, '┌', 0.0, 0.0, 0);
        assert!(!svg.contains('A'));
        braille(&mut svg, '⣿', 0.0, 0.0, 0);
        for y in ["5.00", "9.00", "13.00", "17.00"] {
            assert!(svg.contains(&format!("cy=\"{y}\" r=\"1.70\"")));
        }
        let mut buf = Buffer::empty(Rect::new(0, 0, 3, 1));
        buf.set_string(0, 0, "한a", ratatui::style::Style::default());
        let svg = to_svg(&buf, Theme::Light);
        assert!(svg.contains("y=\"18.00\""));
        assert!(svg.contains("y=\"17.00\""));
    }

    #[test]
    fn text_contrast_meets_both_themes() {
        for theme in [Theme::Light, Theme::Dark] {
            for bg in [theme.colours().1, 0x555555, 0xeeeeee, 0x111111] {
                for fg in [0x6e6e6e, 0x888888, 0xff0000, 0xabcdef, bg] {
                    assert!(contrast(readable(fg, bg), bg) >= 4.5);
                }
            }
        }
    }
}
