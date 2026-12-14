//! A shared coolant header occupies the gap between two mirrored banks.
//! Pairwise offsets leave a continuous central path for heat.

use super::*;

pub(super) fn beacons(
    b: &mut Board,
    f: &Frame,
    P(x, y): P,
    j: i32,
    s: i32,
    bank: Bank,
) -> Answer<()> {
    for side in [-1, 1] {
        let middle = side == s;
        if middle && (bank == Bank::Outer || f.buffered && j == f.count) {
            continue;
        }
        let offset = if middle {
            if j % 2 == 0 {
                1
            } else {
                -1
            }
        } else if !f.spread_headers && j % 2 != 0 {
            -1
        } else {
            0
        };
        b.beacon(P(x + offset, y + 6 * side))?;
    }
    Ok(())
}

pub(super) fn release(f: &Frame, x: i32, j: i32) -> i32 {
    if f.buffered && j == f.count {
        x + 1
    } else if j % 2 == 0 {
        x - 2
    } else {
        x + 2
    }
}

pub(super) fn discharge(b: &mut Board, f: &Frame, P(x, line): P, j: i32, s: i32) -> Answer<()> {
    if f.buffered && j == f.count {
        // Join one tile after the penultimate drop. The direct hand needs
        // first access to slots approaching the last underground crossing.
        for dx in [-3, -2] {
            b.belt(P(x + dx, line), E)?;
        }
        b.underground(P(x - 1, line), P(x + 5, line), E, 1)?;
        b.belt(P(x + 1, line), forward(s))?;
        for dx in -2..=1 {
            b.belt(P(x + dx, line + s), W)?;
        }
        b.belt(P(x - 3, line + s), forward(-s))?;
    } else if j % 2 == 0 {
        let arm = release(f, x, j);
        b.belt(P(arm - 1, line), E)?;
        let end = if j == f.count {
            x + 5
        } else {
            release(f, x + 6, j + 1)
        };
        b.underground(P(arm, line), P(end, line), E, 1)?;
    } else if j == 1 {
        b.belt(P(release(f, x, j), line), E)?;
    }
    Ok(())
}

pub(super) fn return_line(
    b: &mut Board,
    f: &Frame,
    xs: &[i32],
    y: i32,
    s: i32,
    k: &str,
) -> Answer<()> {
    if !f.spread_headers {
        return header(b, xs, y, s, k, 6);
    }
    // The near port is fixed even when the header moves past the beacons.
    let x = xs[0];
    b.pipe(P(x, y + 2 * s), k)?;
    tube(b, P(x, y + 3 * s), P(x, y + 5 * s), forward(s), k)?;
    for dy in 6..=9 {
        b.pipe(P(x, y + dy * s), k)?;
    }
    tube(b, P(x + 1, y + 9 * s), P(xs[1] - 1, y + 9 * s), E, k)?;
    header(b, &xs[1..], y, s, k, 9)
}

pub(super) fn common(b: &mut Board, xs: &[i32], y: i32, s: i32, k: &str) -> Answer<()> {
    for &x in xs {
        for dy in [2, 3, 4, 10] {
            b.pipe(P(x, y + s * dy), k)?;
        }
        tube(b, P(x, y + s * 5), P(x, y + s * 9), forward(s), k)?;
    }
    let line = y + 4 * s;
    for pair in xs.windows(2) {
        tube(b, P(pair[0] + 1, line), P(pair[1] - 1, line), E, k)?;
    }
    Ok(())
}
