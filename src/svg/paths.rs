//! Path data: the outline tracer, square and rounded outlines, dots and finder shapes, with the
//! PHP twin's number formatting (`%.3F`, trailing zeros trimmed).

use crate::enums::FinderStyle;
use crate::php;
use std::fmt::Write as _;

/// A path number: at most three decimals, no trailing zeros, never `-0`.
pub(crate) fn number(value: f64) -> String {
    let formatted = php::trim_fixed(value, 3);
    if formatted == "-0" || formatted.is_empty() {
        "0".to_owned()
    } else {
        formatted
    }
}

fn integer(value: i64) -> String {
    value.to_string()
}

/// A relative line along one axis.
fn line(dx: i64, dy: i64, length: f64) -> String {
    #[allow(clippy::cast_precision_loss)] // dx + dy is ±1
    let signed = (dx + dy) as f64 * length;
    format!("{}{}", if dx == 0 { 'v' } else { 'h' }, number(signed))
}

/// A relative clockwise quarter arc.
fn arc(radius: f64, dx: f64, dy: f64) -> String {
    let r = number(radius);
    format!("a{r} {r} 0 0 1 {} {}", number(dx), number(dy))
}

/// Unit steps for east, south, west, north (y grows downwards).
const STEPS: [(i64, i64); 4] = [(1, 0), (0, 1), (-1, 0), (0, -1)];

/// Traces the outlines of the dark regions: each loop is its corner points, dark side on the
/// right (outer boundaries clockwise, holes counter-clockwise), walked from its top-left-most
/// vertex. Where two modules touch only diagonally, the walk takes the right turn.
pub(crate) fn loops(modules: &[bool], size: usize, exclude: &dyn Fn(usize, usize) -> bool) -> Vec<Vec<(i64, i64)>> {
    let width = size + 1;
    let dark = |x: i64, y: i64| -> bool {
        match (usize::try_from(x), usize::try_from(y)) {
            (Ok(x), Ok(y)) if x < size && y < size => modules[y * size + x] && !exclude(x, y),
            _ => false,
        }
    };
    let mut edges: std::collections::BTreeMap<usize, Vec<usize>> = std::collections::BTreeMap::new();
    for y in 0..size {
        for x in 0..size {
            let (ix, iy) = (signed(x), signed(y));
            if !dark(ix, iy) {
                continue;
            }
            if !dark(ix, iy - 1) {
                edges.entry(y * width + x).or_default().push(0);
            }
            if !dark(ix + 1, iy) {
                edges.entry(y * width + x + 1).or_default().push(1);
            }
            if !dark(ix, iy + 1) {
                edges.entry((y + 1) * width + x + 1).or_default().push(2);
            }
            if !dark(ix - 1, iy) {
                edges.entry((y + 1) * width + x).or_default().push(3);
            }
        }
    }
    let starts: Vec<usize> = edges.keys().copied().collect();
    let mut loops = Vec::new();
    for start in starts {
        while edges.get(&start).is_some_and(|options| !options.is_empty()) {
            loops.push(walk(&mut edges, start, width));
        }
    }
    loops
}

fn walk(edges: &mut std::collections::BTreeMap<usize, Vec<usize>>, start: usize, width: usize) -> Vec<(i64, i64)> {
    let position = |vertex: usize| (signed(vertex % width), signed(vertex / width));
    let mut vertex = start;
    let Some(mut direction) = take(edges, vertex, None) else {
        return Vec::new();
    };
    let mut corners = vec![position(start)];
    // A closed loop has at most one edge per lattice side; the bound only guards malformed input.
    for _ in 0..4 * width * width {
        let (dx, dy) = STEPS[direction];
        let (x, y) = position(vertex);
        let (x, y) = (x + dx, y + dy);
        let (Ok(ux), Ok(uy)) = (usize::try_from(x), usize::try_from(y)) else {
            break;
        };
        vertex = uy * width + ux;
        if vertex == start {
            break;
        }
        let Some(next) = take(edges, vertex, Some(direction)) else {
            break;
        };
        if next != direction {
            corners.push((x, y));
        }
        direction = next;
    }
    corners
}

fn take(
    edges: &mut std::collections::BTreeMap<usize, Vec<usize>>,
    vertex: usize,
    incoming: Option<usize>,
) -> Option<usize> {
    let options = edges.get_mut(&vertex)?;
    let mut pick = 0;
    if let Some(incoming) = incoming
        && options.len() > 1
    {
        let right = (incoming + 1) % 4;
        pick = options.iter().position(|&option| option == right).unwrap_or(0);
    }
    let direction = options.remove(pick);
    if options.is_empty() {
        edges.remove(&vertex);
    }
    Some(direction)
}

/// Loops with sharp corners.
pub(crate) fn square(loops: &[Vec<(i64, i64)>], offset: i64) -> String {
    let mut path = String::new();
    for corners in loops {
        let Some(&(mut x, mut y)) = corners.first() else {
            continue;
        };
        let _ = write!(path, "M{} {}", x + offset, y + offset);
        for &(nx, ny) in corners.iter().skip(1) {
            if nx == x {
                let _ = write!(path, "v{}", ny - y);
            } else {
                let _ = write!(path, "h{}", nx - x);
            }
            (x, y) = (nx, ny);
        }
        path.push('z');
    }
    path
}

/// Loops with rounded convex corners (right turns become quarter arcs).
pub(crate) fn rounded(loops: &[Vec<(i64, i64)>], offset: i64, radius: f64) -> String {
    loops
        .iter()
        .map(|corners| rounded_loop(corners, offset, radius))
        .collect()
}

#[allow(clippy::cast_precision_loss)] // module coordinates are small integers
fn rounded_loop(corners: &[(i64, i64)], offset: i64, radius: f64) -> String {
    let count = corners.len();
    if count == 0 {
        return String::new();
    }
    let directions: Vec<(i64, i64, i64)> = (0..count)
        .map(|i| {
            let (x, y) = corners[i];
            let (nx, ny) = corners[(i + 1) % count];
            ((nx - x).signum(), (ny - y).signum(), (nx - x).abs() + (ny - y).abs())
        })
        .collect();
    let convex: Vec<bool> = (0..count)
        .map(|i| {
            let (in_x, in_y, _) = directions[(i + count - 1) % count];
            let (out_x, out_y, _) = directions[i];
            out_x == -in_y && out_y == in_x
        })
        .collect();
    let (x, y) = corners[0];
    let (dx, dy, _) = directions[0];
    let shift = if convex[0] { radius } else { 0.0 };
    let mut path = format!(
        "M{} {}",
        number((x + offset) as f64 + dx as f64 * shift),
        number((y + offset) as f64 + dy as f64 * shift)
    );
    for i in 0..count {
        let (dx, dy, length) = directions[i];
        let next = (i + 1) % count;
        let straight = length as f64 - if convex[i] { radius } else { 0.0 } - if convex[next] { radius } else { 0.0 };
        if straight > 0.0 {
            path.push_str(&line(dx, dy, straight));
        }
        if convex[next] {
            let (ndx, ndy, _) = directions[next];
            path.push_str(&arc(radius, (dx + ndx) as f64 * radius, (dy + ndy) as f64 * radius));
        }
    }
    path + "z"
}

/// One circle per dark module, two half arcs each.
#[allow(clippy::cast_precision_loss)] // module coordinates are small integers
pub(crate) fn dots(
    modules: &[bool],
    size: usize,
    offset: i64,
    radius: f64,
    exclude: &dyn Fn(usize, usize) -> bool,
) -> String {
    let r = number(radius);
    let diameter = number(2.0 * radius);
    let mut path = String::new();
    for y in 0..size {
        for x in 0..size {
            if !modules[y * size + x] || exclude(x, y) {
                continue;
            }
            let _ = write!(
                path,
                "M{} {}a{r} {r} 0 1 0 {diameter} 0a{r} {r} 0 1 0 -{diameter} 0z",
                number(x as f64 + offset as f64 + 0.5 - radius),
                number(y as f64 + offset as f64 + 0.5),
            );
        }
    }
    path
}

/// Whether (x, y) is in one of the three finder patterns.
pub(crate) fn is_finder(x: usize, y: usize, size: usize) -> bool {
    (y < 7 && (x < 7 || x + 7 >= size)) || (x < 7 && y + 7 >= size)
}

/// The three finder patterns: a ring and a centre each, square or rounded.
pub(crate) fn finders(size: usize, offset: i64, style: FinderStyle) -> String {
    let size = signed(size);
    let mut path = String::new();
    for (x, y) in [(0, 0), (size - 7, 0), (0, size - 7)] {
        let (x, y) = (x + offset, y + offset);
        if style == FinderStyle::Rounded {
            path.push_str(&rounded_rect(x, y, 7, 1.5));
            path.push_str(&rounded_rect(x + 1, y + 1, 5, 1.0));
            path.push_str(&rounded_rect(x + 2, y + 2, 3, 0.75));
        } else {
            let _ = write!(
                path,
                "M{} {}h7v7h-7zM{} {}h5v5h-5zM{} {}h3v3h-3z",
                integer(x),
                integer(y),
                x + 1,
                y + 1,
                x + 2,
                y + 2
            );
        }
    }
    path
}

#[allow(clippy::cast_precision_loss)] // small integers
fn rounded_rect(x: i64, y: i64, side: i64, radius: f64) -> String {
    let edge = side as f64 - 2.0 * radius;
    format!(
        "M{} {y}{}{}{}{}{}{}{}{}z",
        number(x as f64 + radius),
        line(1, 0, edge),
        arc(radius, radius, radius),
        line(0, 1, edge),
        arc(radius, -radius, radius),
        line(-1, 0, edge),
        arc(radius, -radius, -radius),
        line(0, -1, edge),
        arc(radius, radius, -radius),
    )
}

/// A lattice coordinate as `i64` (symbols are at most 177 modules wide).
fn signed(value: usize) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}
