//! The working grid, function patterns, codeword placement, data masks and the mask penalty
//! (ISO/IEC 18004:2015 §6.3, §7.7, §7.8): the PHP twin's `ModuleGrid`, `FunctionPatterns`,
//! `Placement`, `Masks` and `MaskEvaluator`.

use std::collections::HashMap;
use std::sync::{LazyLock, RwLock};

use super::tables;

/// The mutable grid of an encode: module colours plus the function-module mask.
#[derive(Debug, Clone)]
pub(crate) struct ModuleGrid {
    pub size: usize,
    /// `true` = dark, row-major.
    pub modules: Vec<bool>,
    /// `true` = function module.
    pub function: Vec<bool>,
}

impl ModuleGrid {
    fn blank(size: usize) -> Self {
        Self {
            size,
            modules: vec![false; size * size],
            function: vec![false; size * size],
        }
    }

    fn set_function(&mut self, x: usize, y: usize, dark: bool) {
        let index = y * self.size + x;
        if let (Some(module), Some(function)) = (self.modules.get_mut(index), self.function.get_mut(index)) {
            *module = dark;
            *function = true;
        }
    }

    pub fn is_function(&self, x: usize, y: usize) -> bool {
        self.function.get(y * self.size + x).copied().unwrap_or(true)
    }
}

/// Alignment pattern centres (ISO §6.3.6, Annex E), ascending.
pub(crate) fn alignment_positions(version: u8) -> Vec<usize> {
    if version <= 1 {
        return Vec::new();
    }
    let version = usize::from(version);
    let count = version / 7 + 2;
    let step = (version * 8 + count * 3 + 5) / (count * 4 - 4) * 2;
    let mut positions = Vec::with_capacity(count);
    let mut position = version * 4 + 17 - 7;
    for _ in 0..count - 1 {
        positions.push(position);
        position = position.saturating_sub(step);
    }
    positions.push(6);
    positions.reverse();
    positions
}

/// Module coordinates of format bits 0–14: the copy around the top-left finder, then the copy
/// split between the top-right and bottom-left finders.
pub(crate) fn format_coordinates(size: usize) -> [[(usize, usize); 15]; 2] {
    let mut primary = [(0, 0); 15];
    let mut secondary = [(0, 0); 15];
    for i in 0..15 {
        primary[i] = match i {
            0..=5 => (8, i),
            6 => (8, 7),
            7 => (8, 8),
            8 => (7, 8),
            _ => (14 - i, 8),
        };
        secondary[i] = if i < 8 { (size - 1 - i, 8) } else { (8, size - 15 + i) };
    }
    [primary, secondary]
}

pub(crate) fn draw_format(grid: &mut ModuleGrid, bits: u32) {
    for copy in format_coordinates(grid.size) {
        for (i, (x, y)) in copy.into_iter().enumerate() {
            grid.set_function(x, y, (bits >> i) & 1 == 1);
        }
    }
    // The dark module (ISO §6.3.8) sits next to the second copy and is always dark.
    let size = grid.size;
    grid.set_function(8, size - 8, true);
}

fn draw_version(grid: &mut ModuleGrid, version: u8) {
    if version < 7 {
        return;
    }
    let bits = tables::version_bits(version);
    for i in 0..18 {
        let dark = (bits >> i) & 1 == 1;
        let a = grid.size - 11 + i % 3;
        let b = i / 3;
        grid.set_function(a, b, dark);
        grid.set_function(b, a, dark);
    }
}

fn draw_finder(grid: &mut ModuleGrid, cx: usize, cy: usize) {
    for dy in -4isize..=4 {
        for dx in -4isize..=4 {
            let (Some(x), Some(y)) = (cx.checked_add_signed(dx), cy.checked_add_signed(dy)) else {
                continue;
            };
            if x >= grid.size || y >= grid.size {
                continue;
            }
            let distance = dx.abs().max(dy.abs());
            grid.set_function(x, y, distance != 2 && distance != 4);
        }
    }
}

fn build(version: u8) -> ModuleGrid {
    let size = tables::size(version);
    let mut grid = ModuleGrid::blank(size);
    for i in 0..size {
        grid.set_function(6, i, i % 2 == 0);
        grid.set_function(i, 6, i % 2 == 0);
    }
    for (cx, cy) in [(3, 3), (size - 4, 3), (3, size - 4)] {
        draw_finder(&mut grid, cx, cy);
    }
    let positions = alignment_positions(version);
    let last = positions.len().saturating_sub(1);
    for (i, &cx) in positions.iter().enumerate() {
        for (j, &cy) in positions.iter().enumerate() {
            // Skip the three centres that coincide with finder patterns.
            if (i == 0 && (j == 0 || j == last)) || (i == last && j == 0) {
                continue;
            }
            for dy in -2isize..=2 {
                for dx in -2isize..=2 {
                    let x = cx.saturating_add_signed(dx);
                    let y = cy.saturating_add_signed(dy);
                    grid.set_function(x, y, dx.abs().max(dy.abs()) != 1);
                }
            }
        }
    }
    // Reserve the format areas (drawn per mask later) and draw the version information.
    draw_format(&mut grid, 0);
    draw_version(&mut grid, version);
    grid
}

type Cache<T> = LazyLock<RwLock<HashMap<u8, T>>>;

static TEMPLATES: Cache<ModuleGrid> = LazyLock::new(|| RwLock::new(HashMap::new()));
static COORDINATES: Cache<Vec<(usize, usize)>> = LazyLock::new(|| RwLock::new(HashMap::new()));

/// A fresh copy of the version's function-pattern template (built once per process).
pub(crate) fn template(version: u8) -> ModuleGrid {
    if let Some(grid) = TEMPLATES
        .read()
        .ok()
        .and_then(|templates| templates.get(&version).cloned())
    {
        return grid;
    }
    let grid = build(version);
    if let Ok(mut templates) = TEMPLATES.write() {
        templates.insert(version, grid.clone());
    }
    grid
}

/// Every data module in placement order (ISO §7.7.3).
pub(crate) fn coordinates(version: u8) -> Vec<(usize, usize)> {
    if let Some(coordinates) = COORDINATES.read().ok().and_then(|cache| cache.get(&version).cloned()) {
        return coordinates;
    }
    let grid = template(version);
    let size = grid.size;
    let mut coordinates = Vec::new();
    let mut right = size - 1;
    while right >= 1 {
        if right == 6 {
            right = 5;
        }
        let upward = (right + 1) & 2 == 0;
        for vertical in 0..size {
            let y = if upward { size - 1 - vertical } else { vertical };
            for j in 0..2 {
                let x = right - j;
                if !grid.is_function(x, y) {
                    coordinates.push((x, y));
                }
            }
        }
        if right < 2 {
            break;
        }
        right -= 2;
    }
    if let Ok(mut cache) = COORDINATES.write() {
        cache.insert(version, coordinates.clone());
    }
    coordinates
}

/// Places the codewords, most significant bit first; leftover modules stay light.
pub(crate) fn place(grid: &mut ModuleGrid, version: u8, codewords: &[u8]) {
    let bits = codewords
        .iter()
        .flat_map(|&codeword| (0..8).rev().map(move |shift| (codeword >> shift) & 1 == 1));
    let size = grid.size;
    for ((x, y), dark) in coordinates(version).into_iter().zip(bits) {
        if dark && let Some(module) = grid.modules.get_mut(y * size + x) {
            *module = true;
        }
    }
}

/// Reads the codewords back out of unmasked modules (remainder bits ignored).
pub(crate) fn read(modules: &[bool], size: usize, version: u8) -> Vec<u8> {
    let bits: Vec<bool> = coordinates(version)
        .into_iter()
        .map(|(x, y)| modules.get(y * size + x).copied().unwrap_or(false))
        .take(tables::total_codewords(version) * 8)
        .collect();
    bits.chunks(8)
        .map(|byte| byte.iter().fold(0u8, |value, &bit| value << 1 | u8::from(bit)))
        .collect()
}

/// Whether mask `mask` flips module (x, y) (ISO §7.8.2, Table 10; i = row, j = column).
pub(crate) fn is_flipped(mask: u8, x: usize, y: usize) -> bool {
    match mask {
        0 => (y + x).is_multiple_of(2),
        1 => y.is_multiple_of(2),
        2 => x.is_multiple_of(3),
        3 => (y + x).is_multiple_of(3),
        4 => (y / 2 + x / 3).is_multiple_of(2),
        5 => (y * x) % 2 + (y * x) % 3 == 0,
        6 => ((y * x) % 2 + (y * x) % 3).is_multiple_of(2),
        _ => ((y + x) % 2 + (y * x) % 3).is_multiple_of(2),
    }
}

/// XORs the mask over every non-function module.
pub(crate) fn apply_mask(grid: &mut ModuleGrid, mask: u8) {
    let size = grid.size;
    for y in 0..size {
        for x in 0..size {
            let index = y * size + x;
            if !grid.function[index] && is_flipped(mask, x, y) {
                grid.modules[index] = !grid.modules[index];
            }
        }
    }
}

const N1: i64 = 3;
const N2: i64 = 3;
const N3: i64 = 40;
const N4: i64 = 10;

/// The ISO §7.8.3 penalty score of a finished symbol.
pub(crate) fn penalty(modules: &[bool], size: usize) -> i64 {
    let mut total = 0;
    let mut line = Vec::with_capacity(size);
    for y in 0..size {
        line.clear();
        line.extend((0..size).map(|x| modules[y * size + x]));
        total += line_penalty(&line, size);
    }
    for x in 0..size {
        line.clear();
        line.extend((0..size).map(|y| modules[y * size + x]));
        total += line_penalty(&line, size);
    }
    total + block_penalty(modules, size) + balance_penalty(modules, size)
}

/// N1 + N3 for one row or column.
fn line_penalty(line: &[bool], size: usize) -> i64 {
    let mut runs: Vec<usize> = Vec::new();
    let mut previous = None;
    for &dark in line {
        if previous == Some(dark) {
            if let Some(run) = runs.last_mut() {
                *run += 1;
            }
        } else {
            runs.push(1);
            previous = Some(dark);
        }
    }
    let mut penalty: i64 = runs
        .iter()
        .filter(|&&run| run >= 5)
        .map(|&run| N1 + i64::try_from(run).unwrap_or(0) - 5)
        .sum();
    // Light-first alternating runs with the light border folded into the ends.
    if line.first() == Some(&true) {
        runs.insert(0, 0);
    }
    if runs.len().is_multiple_of(2) {
        runs.push(0);
    }
    if let Some(first) = runs.first_mut() {
        *first += size;
    }
    if let Some(last) = runs.last_mut() {
        *last += size;
    }
    let mut k = 6;
    while k < runs.len() {
        let n = runs[k - 1];
        if n != 0 && runs[k - 2] == n && runs[k - 4] == n && runs[k - 5] == n && runs[k - 3] == 3 * n {
            if runs[k] >= 4 * n && runs[k - 6] >= n {
                penalty += N3;
            }
            if runs[k - 6] >= 4 * n && runs[k] >= n {
                penalty += N3;
            }
        }
        k += 2;
    }
    penalty
}

fn block_penalty(modules: &[bool], size: usize) -> i64 {
    let mut count = 0;
    for y in 0..size.saturating_sub(1) {
        for x in 0..size - 1 {
            let top = modules[y * size + x];
            if top == modules[y * size + x + 1]
                && top == modules[(y + 1) * size + x]
                && top == modules[(y + 1) * size + x + 1]
            {
                count += 1;
            }
        }
    }
    N2 * count
}

fn balance_penalty(modules: &[bool], size: usize) -> i64 {
    let total = i64::try_from(size * size).unwrap_or(1).max(1);
    let dark = i64::try_from(modules.iter().filter(|&&dark| dark).count()).unwrap_or(0);
    // PHP's intdiv() truncates; the operand is never negative here.
    let k = ((dark * 20 - total * 10).abs() + total - 1) / total - 1;
    N4 * k
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alignment_positions_match_annex_e() {
        assert_eq!(alignment_positions(1), [] as [usize; 0]);
        assert_eq!(alignment_positions(2), [6, 18]);
        assert_eq!(alignment_positions(7), [6, 22, 38]);
        assert_eq!(alignment_positions(32), [6, 34, 60, 86, 112, 138]);
        assert_eq!(alignment_positions(40), [6, 30, 58, 86, 114, 142, 170]);
    }

    #[test]
    fn the_data_modules_fill_the_symbol() {
        for version in [1, 7, 40] {
            assert_eq!(coordinates(version).len(), tables::raw_data_modules(version));
        }
    }

    #[test]
    fn a_balanced_symbol_scores_minus_ten() {
        // PHP's formula yields k = -1 at exactly 50 % dark; the twin keeps it.
        assert_eq!(balance_penalty(&[true, false, true, false], 2), -10);
    }
}
