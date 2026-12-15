//! Capture coordinates are local physical pixels, even on a virtual desktop
//! whose top-left corner is negative. None of these operations rescale pixels.
use crate::capture::{Frame, Rect};

pub fn tag(target: Rect, bounds: Rect, scale: f32) -> Rect {
    let s = |n: i32| (n as f32 * scale).round() as i32;
    let w = s(83).min(bounds.w);
    let x = (target.x - s(1)).clamp(bounds.x, bounds.right() - w);
    let y = if target.y >= bounds.y + s(36) {
        target.y - s(34)
    } else {
        target.y + s(9)
    };
    Rect::new(x, y, w, s(24))
}

// Split a rectangle around an unchanged interior. Half-open intervals also
// cover a zero-size initial anchor, a reversal and non-overlapping regions.
fn outside(rect: Rect, keep: Rect, mut emit: impl FnMut(Rect)) {
    let shared = rect.intersect(keep);
    if shared.w == 0 || shared.h == 0 {
        emit(rect);
        return;
    }
    for strip in [
        Rect::new(rect.x, rect.y, rect.w, shared.y - rect.y),
        Rect::new(
            rect.x,
            shared.bottom(),
            rect.w,
            rect.bottom() - shared.bottom(),
        ),
        Rect::new(rect.x, shared.y, shared.x - rect.x, shared.h),
        Rect::new(
            shared.right(),
            shared.y,
            rect.right() - shared.right(),
            shared.h,
        ),
    ] {
        if strip.w > 0 && strip.h > 0 {
            emit(strip);
        }
    }
}

pub fn damage(
    old: Rect,
    new: Rect,
    bounds: Rect,
    scale: f32,
    handles: bool,
    mut emit: impl FnMut(Rect),
) {
    if old == new {
        return;
    }
    let mut add = |rect: Rect| {
        let r = rect.intersect(bounds);
        if r.w > 0 && r.h > 0 {
            emit(r);
        }
    };
    // Initial capture draws only an exterior white border. The eight resize
    // handles also extend into the picture and have a one-pixel drop shadow.
    let radius = if handles {
        ((10. * scale).round() as i32).max(5).div_euclid(2) + 2
    } else {
        ((2. * scale).round() as i32).max(1)
    };
    let shared = old.intersect(new);
    let keep = if handles {
        shared.inset(radius)
    } else if old.w > 1 && old.h > 1 && new.w > 1 && new.h > 1 {
        // Do not touch the stationary sides (or a toolbar above them).
        let left = i32::from(old.x == new.x) * radius;
        let top = i32::from(old.y == new.y) * radius;
        Rect::new(
            shared.x - left,
            shared.y - top,
            shared.w + left + i32::from(old.right() == new.right()) * radius,
            shared.h + top + i32::from(old.bottom() == new.bottom()) * radius,
        )
    } else {
        shared
    };
    let a = old.inset(-radius);
    let b = new.inset(-radius);
    // Outer strips (a - keep) + (b - a) are disjoint, even on a direction change.
    outside(a, keep, &mut add);
    outside(b, a, &mut add);
    let previous = tag(old, bounds, scale);
    if old.w > 1 && old.h > 1 {
        add(previous);
    }
    if new.w > 1 && new.h > 1 {
        let next = tag(new, bounds, scale);
        if old.w <= 1 || old.h <= 1 || next != previous {
            add(next);
        }
    }
}

// Replace only the rows covered by one Win32 update band. Committed marks
// stay anchored to the original desktop pixels until the crop is committed.
pub fn restore(
    dst: &mut [u8],
    dim: &Frame,
    shot: &Frame,
    target: Rect,
    rendered: Option<(&Frame, Rect)>,
    changed: Rect,
) {
    let stride = shot.w as usize * 4;
    let copy = |dst: &mut [u8], src: &Frame, origin: Rect, area: Rect| {
        let width = area.w as usize * 4;
        if width == 0 || area.h == 0 {
            return;
        }
        let src_stride = src.w as usize * 4;
        let mut to = area.y as usize * stride + area.x as usize * 4;
        let mut from = (area.y - origin.y) as usize * src_stride + (area.x - origin.x) as usize * 4;
        for _ in 0..area.h {
            dst[to..to + width].copy_from_slice(&src.data[from..from + width]);
            to += stride;
            from += src_stride;
        }
    };
    let bounds = shot.bounds();
    let changed = changed.intersect(bounds);
    let visible = changed.intersect(target);
    outside(changed, visible, |band| copy(dst, dim, bounds, band));
    if let Some((frame, original)) = rendered {
        let edited = visible.intersect(original);
        outside(visible, edited, |band| copy(dst, shot, bounds, band));
        copy(dst, frame, original, edited);
    } else {
        copy(dst, shot, bounds, visible);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::capture::{Point, RegionHandle, adjust_region};

    fn area(r: Rect) -> usize {
        r.w as usize * r.h as usize
    }

    #[test]
    fn drag_budget_is_edges_plus_tag_not_selection_area() {
        let desktop = Rect::new(0, 0, 3840, 2160);
        for (w, h) in [(64, 64), (1920, 1080), (3760, 2080)] {
            let old = Rect::new(40, 40, w, h);
            let next = Rect::new(40, 40, w + 4, h + 4);
            let before = area(next.inset(-35).intersect(desktop));
            let mut bands = 0;
            let mut pixels = 0;
            damage(old, next, desktop, 1., false, |r| {
                bands += 1;
                pixels += area(r);
            });
            println!(
                "{w}x{h} +4,+4: old bounds {before}, new <= {pixels} px in {bands} invalidations"
            );
            assert!(bands <= 6 && pixels < before);
            if w > 3000 {
                assert!(pixels * 100 < before);
            }
            damage(old, old, desktop, 1., false, |_| panic!("unchanged target"));
            let shrink = Rect::new(40, 40, w - 4, h - 4);
            let mut work = 0;
            damage(old, shrink, desktop, 1., true, |r| work += area(r));
            println!("{w}x{h} resize -4,-4: <= {work} px excluding toolbars");
            assert!(work < before);
        }
    }

    #[test]
    fn cover_old_and_new_edges_handles_and_tags_on_both_monitors() {
        let desk = Rect::new(-2560, -360, 6400, 2520);
        let base = Rect::new(-2080, -110, 5120, 2000);
        for handle in [
            RegionHandle::Move,
            RegionHandle::Side {
                horizontal: false,
                start: false,
            },
            RegionHandle::Side {
                horizontal: true,
                start: true,
            },
            RegionHandle::Corner {
                left: true,
                top: false,
            },
            RegionHandle::Corner {
                left: false,
                top: true,
            },
        ] {
            for (dx, dy) in [(-20, 32), (100, -500), (-5000, 3000)] {
                let next = adjust_region(base, handle, dx, dy, desk);
                let mut bands = Vec::new();
                damage(base, next, desk, 1.5, true, |r| bands.push(r));
                for region in [base, next] {
                    let covered = |p| !desk.contains(p) || bands.iter().any(|r| r.contains(p));
                    for x in [region.x, region.x + region.w / 2, region.right()] {
                        for y in [region.y, region.y + region.h / 2, region.bottom()] {
                            if x == region.x + region.w / 2 && y == region.y + region.h / 2 {
                                continue;
                            }
                            for i in -7..=7 {
                                for j in -7..=8 {
                                    assert!(covered(Point::new(x + i, y + j)));
                                }
                            }
                        }
                    }
                    let label = tag(region, desk, 1.5);
                    assert!(covered(Point::new(label.x, label.y)));
                    assert!(covered(Point::new(label.right() - 1, label.bottom() - 1)));
                }
            }
        }
    }

    #[test]
    fn incremental_pixels_match_reference_through_reversal_and_edited_resize() {
        let mut shot = Frame::new(311, 205);
        for (i, b) in shot.data.iter_mut().enumerate() {
            *b = (i ^ (i >> 7)) as u8;
        }
        let dim = shot.darken();
        let bounds = shot.bounds();
        let original = Rect::new(32, 18, 220, 159);
        let mut edited = shot.crop(original);
        edited.data.fill(37);
        for marks in [None, Some((&edited, original))] {
            let mut previous = Rect::default();
            let mut buffer = dim.data.clone();
            for next in [
                original,
                Rect::new(4, 25, 300, 160),
                Rect::new(9, 3, 295, 188),
                Rect::new(96, 36, 208, 122),
                Rect::new(96, 35, 1, 150),
                Rect::new(96, 35, 0, 0),
                Rect::new(0, 0, 96, 35),
                Rect::new(287, 155, 24, 50),
                bounds,
                Rect::default(),
            ] {
                damage(previous, next, bounds, 1., marks.is_some(), |r| {
                    restore(&mut buffer, &dim, &shot, next, marks, r);
                });
                for y in 0..shot.h {
                    for x in 0..shot.w {
                        let p = Point::new(x, y);
                        let i = ((y * shot.w + x) * 4) as usize;
                        let expected = if !next.contains(p) {
                            &dim.data[i..i + 4]
                        } else if marks.is_some() && original.contains(p) {
                            &[37; 4][..]
                        } else {
                            &shot.data[i..i + 4]
                        };
                        assert_eq!(
                            &buffer[i..i + 4],
                            expected,
                            "{previous:?} -> {next:?} at {p:?}"
                        );
                    }
                }
                previous = next;
            }
        }
    }

    #[test]
    #[ignore = "CPU row copies only; run with --release --ignored --nocapture"]
    fn measure_4k_background_restore() {
        use std::{hint::black_box, time::Instant};
        let shot = Frame::new(3840, 2160);
        let dim = shot.darken();
        let mut buffer = dim.data.clone();
        let a = Rect::new(40, 40, 3760, 2080);
        let b = Rect::new(40, 40, 3764, 2084);
        for bands in [false, true] {
            let mut samples = Vec::new();
            for n in 0..110 {
                let (old, next) = if n % 2 == 0 { (a, b) } else { (b, a) };
                let begin = Instant::now();
                let mut redraw = |r| restore(&mut buffer, &dim, &shot, next, None, r);
                if bands {
                    damage(old, next, shot.bounds(), 1., false, redraw);
                } else {
                    redraw(b.inset(-35));
                }
                black_box(&buffer);
                if n >= 10 {
                    samples.push(begin.elapsed().as_nanos());
                }
            }
            samples.sort_unstable();
            println!(
                "4K partial={bands} CPU-only restore (not GDI/display), median={} ns p95={} ns",
                samples[49], samples[94]
            );
        }
    }
}
