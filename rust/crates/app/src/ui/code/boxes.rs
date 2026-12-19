//! Frames and blocks (U+2500 to U+259F), drawn to the edges of their cell. The letters of a font
//! end where its own line ends, which leaves gaps between the rows of a terminal.

/// A part of such a character, in whole pixels of the screen from the corner of the cell.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Part {
    /// `x, y, width, height` and how strong the colour is.
    Fill(i32, i32, i32, i32, f32),
    /// A line from edge to edge of the cell, between two points.
    Slant([f32; 2], [f32; 2]),
    /// A quarter of a round corner: from, over, to.
    Bend([f32; 2], [f32; 2], [f32; 2]),
}

/// The four arms of U+2500 to U+257F: up, right, down, left. 0 none, 1 light, 2 heavy, 3 double.
/// `....` are the dashed, round and slanted ones, which are drawn in another way.
const ARMS: &str = "\
0101020210102020................\
................0110021001200220\
00110012002100221100120021002200\
10011002200120021110121021101120\
21202210122022201011101220111021\
20212012102220220111011202110212\
01210122022102221101110212011202\
21012102220122021111111212111212\
21111121212121122211112212212212\
1222212222212222................\
03033030031001300330001300310033\
13003100330010033001300313103130\
33301013303130330313013103331303\
31013303131331313333............\
................0001100001000010\
00022000020000200201102001022010";

fn arms(n: usize) -> Option<[u8; 4]> {
    let four = ARMS.as_bytes().get(n * 4..n * 4 + 4)?;
    (four[0] != b'.').then(|| [0, 1, 2, 3].map(|i| four[i] - b'0'))
}

/// The parts of a character in a cell of `w` by `h`, with light lines of `line`. `None` when it is
/// not one of these.
pub fn parts(c: char, w: i32, h: i32, line: i32) -> Option<Vec<Part>> {
    let n = c as usize;
    match n {
        0x2500..=0x257f => Some(frame(n - 0x2500, w, h, line)),
        0x2580..=0x259f => Some(block(n - 0x2580, w, h)),
        _ => None,
    }
}

fn frame(n: usize, w: i32, h: i32, line: i32) -> Vec<Part> {
    let (x, y) = ((w - line) / 2, (h - line) / 2);
    let fill = |x, y, w, h| Part::Fill(x, y, w, h, 1.);
    if let Some(arms) = arms(n) {
        return (0..4).flat_map(|side| arm(arms, side, w, h, line)).collect();
    }
    let dashes = |count: i32, heavy: bool, down: bool| {
        let long = if down { h } else { w };
        let thick = if heavy { 3 * line } else { line };
        let gap = (long / count / 3).max(1);
        (0..count)
            .map(|i| {
                let (from, to) = (long * i / count, long * (i + 1) / count - gap);
                if down { fill((w - thick) / 2, from, thick, to - from) } else { fill(from, (h - thick) / 2, to - from, thick) }
            })
            .collect::<Vec<_>>()
    };
    let (fw, fh, half) = (w as f32, h as f32, line as f32 / 2.);
    let (mx, my) = (x as f32 + half, y as f32 + half);
    // The round part is as wide as the half cell, the rest of the way is straight.
    let round = (w - x - line).min(x).max(1);
    match n {
        0x04..=0x07 => dashes(3, n % 2 == 1, n >= 0x06),
        0x08..=0x0b => dashes(4, n % 2 == 1, n >= 0x0a),
        0x4c..=0x4f => dashes(2, n % 2 == 1, n >= 0x4e),
        0x6d..=0x70 => {
            let (right, down) = (n == 0x6d || n == 0x70, n == 0x6d || n == 0x6e);
            let (sx, sy) = (if right { 1. } else { -1. }, if down { 1. } else { -1. });
            let reach = round as f32 + half;
            let bend = Part::Bend([mx, my + sy * reach], [mx, my], [mx + sx * reach, my]);
            let upright = if down { fill(x, y + line + round, line, h - y - line - round) } else { fill(x, 0, line, y - round) };
            let level = if right { fill(x + line + round, y, w - x - line - round, line) } else { fill(0, y, x - round, line) };
            vec![bend, upright, level]
        }
        0x71 => vec![Part::Slant([fw, 0.], [0., fh])],
        0x72 => vec![Part::Slant([0., 0.], [fw, fh])],
        _ => vec![Part::Slant([fw, 0.], [0., fh]), Part::Slant([0., 0.], [fw, fh])],
    }
}

/// One arm, from the edge of the cell to where it meets the others.
fn arm(arms: [u8; 4], side: usize, w: i32, h: i32, line: i32) -> Vec<Part> {
    let weight = arms[side];
    if weight == 0 {
        return vec![];
    }
    let level = side % 2 == 1;
    let opposite = arms[(side + 2) % 4];
    // The two arms across, towards the top or left first.
    let across = if level { [arms[0], arms[2]] } else { [arms[3], arms[1]] };
    let (x, y) = ((w - line) / 2, (h - line) / 2);
    // `at`: which line of three this is, across. `start`: from which of three it goes outwards.
    let stroke = |at: i32, thick: i32, start: i32| {
        let (long, middle, other) = if level { (w, x, y) } else { (h, y, x) };
        let (from, to) = if side == 1 || side == 2 { (middle + start * line, long) } else { (0, middle + line - start * line) };
        let other = other + at * line;
        if level { Part::Fill(from, other, to - from, thick, 1.) } else { Part::Fill(other, from, thick, to - from, 1.) }
    };
    if weight == 3 {
        return [0, 1]
            .map(|s: usize| {
                let start = match (across[s], across[1 - s]) {
                    (3, _) => 1,
                    (0, 3) if opposite == 0 => -1,
                    _ => 0,
                };
                stroke(if s == 0 { -1 } else { 1 }, line, start)
            })
            .to_vec();
    }
    let start = match across {
        [3, 3] if opposite == 0 => 1,
        [3, _] | [_, 3] if opposite == 0 => -1,
        [2, _] | [_, 2] => -1,
        _ => 0,
    };
    vec![if weight == 2 { stroke(-1, 3 * line, start) } else { stroke(0, line, start) }]
}

fn block(n: usize, w: i32, h: i32) -> Vec<Part> {
    let fill = |x, y, w, h| Part::Fill(x, y, w, h, 1.);
    let eighths = |long: i32, n: i32| (long * n + 4) / 8;
    let (hw, hh) = (eighths(w, 4), eighths(h, 4));
    let quarters = |on: [bool; 4]| {
        let all = [fill(0, 0, hw, hh), fill(hw, 0, w - hw, hh), fill(0, hh, hw, h - hh), fill(hw, hh, w - hw, h - hh)];
        all.into_iter().zip(on).filter(|(_, on)| *on).map(|(part, _)| part).collect()
    };
    match n as i32 {
        0x00 => vec![fill(0, 0, w, hh)],
        n @ 0x01..=0x08 => {
            let high = eighths(h, n).max(1);
            vec![fill(0, h - high, w, high)]
        }
        n @ 0x09..=0x0f => vec![fill(0, 0, eighths(w, 0x10 - n).max(1), h)],
        0x10 => vec![fill(hw, 0, w - hw, h)],
        n @ 0x11..=0x13 => vec![Part::Fill(0, 0, w, h, 0.25 * (n - 0x10) as f32)],
        0x14 => vec![fill(0, 0, w, eighths(h, 1).max(1))],
        0x15 => {
            let wide = eighths(w, 1).max(1);
            vec![fill(w - wide, 0, wide, h)]
        }
        // Upper left, upper right, lower left, lower right.
        0x16 => quarters([false, false, true, false]),
        0x17 => quarters([false, false, false, true]),
        0x18 => quarters([true, false, false, false]),
        0x19 => quarters([true, false, true, true]),
        0x1a => quarters([true, false, false, true]),
        0x1b => quarters([true, true, true, false]),
        0x1c => quarters([true, true, false, true]),
        0x1d => quarters([false, true, false, false]),
        0x1e => quarters([false, true, true, false]),
        _ => quarters([false, true, true, true]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CELLS: [(i32, i32, i32); 5] = [(8, 18, 1), (10, 23, 1), (12, 27, 2), (16, 36, 2), (5, 10, 1)];

    /// The pixels of an edge of the cell that are covered.
    fn edge(c: char, side: usize, w: i32, h: i32, line: i32) -> Vec<i32> {
        let long = if side % 2 == 1 { h } else { w };
        let covers = |part: &Part, at: i32| match *part {
            Part::Fill(x, y, pw, ph, _) => {
                let (px, py) = [(at, 0), (w - 1, at), (at, h - 1), (0, at)][side];
                px >= x && px < x + pw && py >= y && py < y + ph
            }
            _ => false,
        };
        let parts = parts(c, w, h, line).unwrap();
        (0..long).filter(|at| parts.iter().any(|part| covers(part, *at))).collect()
    }

    #[test]
    fn the_table_has_every_frame() {
        assert_eq!(ARMS.len(), 128 * 4);
        let of = |c: char| arms(c as usize - 0x2500);
        assert_eq!(of('─'), Some([0, 1, 0, 1]));
        assert_eq!(of('┌'), Some([0, 1, 1, 0]));
        assert_eq!(of('┼'), Some([1, 1, 1, 1]));
        assert_eq!(of('╋'), Some([2, 2, 2, 2]));
        assert_eq!(of('═'), Some([0, 3, 0, 3]));
        assert_eq!(of('╔'), Some([0, 3, 3, 0]));
        assert_eq!(of('╚'), Some([3, 3, 0, 0]));
        assert_eq!(of('╬'), Some([3, 3, 3, 3]));
        assert_eq!(of('╴'), Some([0, 0, 0, 1]));
        assert_eq!(of('╿'), Some([2, 0, 1, 0]));
        assert!(['┄', '┋', '╌', '╭', '╰', '╱', '╳'].iter().all(|c| of(*c).is_none()));
    }

    /// An arm of one weight meets the arm of the next cell without a gap or a step.
    #[test]
    fn lines_go_on_in_the_next_cell() {
        for (w, h, line) in CELLS {
            for n in 0..128 {
                let Some(four) = arms(n) else { continue };
                let c = char::from_u32(0x2500 + n as u32).unwrap();
                for side in 0..4 {
                    let like = match (four[side], side % 2 == 1) {
                        (0, _) => {
                            assert!(edge(c, side, w, h, line).is_empty(), "{c} has no arm at side {side}");
                            continue;
                        }
                        (1, true) => '─',
                        (2, true) => '━',
                        (3, true) => '═',
                        (1, false) => '│',
                        (2, false) => '┃',
                        _ => '║',
                    };
                    assert_eq!(edge(c, side, w, h, line), edge(like, side, w, h, line), "{c} at side {side} of {w}x{h}");
                }
            }
            // Round corners end like straight lines.
            assert_eq!(edge('╭', 2, w, h, line), edge('│', 2, w, h, line));
            assert_eq!(edge('╯', 0, w, h, line), edge('│', 0, w, h, line));
        }
    }

    /// The strokes of a character hang together where the arms meet. Only the far line of a double
    /// one stands alone.
    #[test]
    fn the_arms_of_a_frame_meet() {
        for (w, h, line) in CELLS {
            for c in "┌┐└┘├┤┬┴┼┏┓┗┛┣┫┳┻╋┍┒╀╆╒╓╕╖╘╙╛╜╞╡╥╨╪╫╤╧╟╢".chars() {
                let mut on = std::collections::BTreeSet::new();
                for part in parts(c, w, h, line).unwrap() {
                    let Part::Fill(x, y, pw, ph, _) = part else { panic!() };
                    assert!(x >= 0 && y >= 0 && x + pw <= w && y + ph <= h, "{c} leaves its cell of {w}x{h}: {part:?}");
                    (y..y + ph).for_each(|y| on.extend((x..x + pw).map(|x| (x, y))));
                }
                let mut pieces = 0;
                while let Some(first) = on.pop_first() {
                    pieces += 1;
                    let mut next = vec![first];
                    while let Some((x, y)) = next.pop() {
                        next.extend([(x - 1, y), (x + 1, y), (x, y - 1), (x, y + 1)].into_iter().filter(|near| on.remove(near)));
                    }
                }
                assert_eq!(pieces, if "╤╧╟╢".contains(c) { 2 } else { 1 }, "{c} in {w}x{h}");
            }
        }
    }

    #[test]
    fn blocks_fill_their_part_of_the_cell() {
        assert_eq!(parts('█', 8, 18, 1), Some(vec![Part::Fill(0, 0, 8, 18, 1.)]));
        assert_eq!(parts('▀', 8, 18, 1), Some(vec![Part::Fill(0, 0, 8, 9, 1.)]));
        assert_eq!(parts('▄', 8, 18, 1), Some(vec![Part::Fill(0, 9, 8, 9, 1.)]));
        assert_eq!(parts('▌', 8, 18, 1), Some(vec![Part::Fill(0, 0, 4, 18, 1.)]));
        assert_eq!(parts('▒', 8, 18, 1), Some(vec![Part::Fill(0, 0, 8, 18, 0.5)]));
        assert_eq!(parts('a', 8, 18, 1), None);
    }
}
