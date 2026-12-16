use super::*;

pub(super) fn compute_live_diff(old: &str, new: &str) -> (usize, usize, Vec<LiveDiffLine>) {
    let old_lines: Vec<&str> = old.lines().collect();
    let new_lines: Vec<&str> = new.lines().collect();

    let mut prefix = 0usize;
    while prefix < old_lines.len()
        && prefix < new_lines.len()
        && old_lines[prefix] == new_lines[prefix]
    {
        prefix += 1;
    }

    let mut suffix = 0usize;
    while suffix + prefix < old_lines.len()
        && suffix + prefix < new_lines.len()
        && old_lines[old_lines.len() - 1 - suffix] == new_lines[new_lines.len() - 1 - suffix]
    {
        suffix += 1;
    }

    let old_mid_end = old_lines.len().saturating_sub(suffix);
    let new_mid_end = new_lines.len().saturating_sub(suffix);

    let mut out = Vec::new();
    let mut added = 0usize;
    let mut removed = 0usize;

    let ctx_before = prefix.saturating_sub(3);
    for idx in ctx_before..prefix {
        out.push(LiveDiffLine::Context(idx + 1, old_lines[idx].to_string()));
    }

    let mut i = prefix;
    let mut j = prefix;
    while i < old_mid_end || j < new_mid_end {
        if i < old_mid_end && j < new_mid_end && old_lines[i] == new_lines[j] {
            out.push(LiveDiffLine::Context(j + 1, new_lines[j].to_string()));
            i += 1;
            j += 1;
            continue;
        }
        // Look ahead up to 16 lines to resync cleanly on insertions/deletions
        let mut resync_new = None;
        if i < old_mid_end {
            for k in (j + 1)..(j + 17).min(new_mid_end) {
                if old_lines[i] == new_lines[k] {
                    resync_new = Some(k);
                    break;
                }
            }
        }
        let mut resync_old = None;
        if j < new_mid_end {
            for k in (i + 1)..(i + 17).min(old_mid_end) {
                if old_lines[k] == new_lines[j] {
                    resync_old = Some(k);
                    break;
                }
            }
        }

        match (resync_new, resync_old) {
            (Some(kn), Some(ko)) if (kn - j) <= (ko - i) => {
                while j < kn {
                    out.push(LiveDiffLine::Added(j + 1, new_lines[j].to_string()));
                    added += 1;
                    j += 1;
                }
            }
            (Some(kn), None) => {
                while j < kn {
                    out.push(LiveDiffLine::Added(j + 1, new_lines[j].to_string()));
                    added += 1;
                    j += 1;
                }
            }
            (_, Some(ko)) => {
                while i < ko {
                    out.push(LiveDiffLine::Removed(i + 1, old_lines[i].to_string()));
                    removed += 1;
                    i += 1;
                }
            }
            (None, None) => {
                if i < old_mid_end {
                    out.push(LiveDiffLine::Removed(i + 1, old_lines[i].to_string()));
                    removed += 1;
                    i += 1;
                }
                if j < new_mid_end {
                    out.push(LiveDiffLine::Added(j + 1, new_lines[j].to_string()));
                    added += 1;
                    j += 1;
                }
            }
        }
        if out.len() > 600 {
            break;
        }
    }

    let ctx_after_end = (new_mid_end + 3).min(new_lines.len());
    for idx in new_mid_end..ctx_after_end {
        out.push(LiveDiffLine::Context(idx + 1, new_lines[idx].to_string()));
    }

    (added, removed, out)
}

pub(super) fn render_live_diff_lines(ui: &mut egui::Ui, lines: &[LiveDiffLine]) {
    if lines.is_empty() {
        ui.label(
            egui::RichText::new(
                "No live diff yet — waiting for the next save/edit on this file by an agent.",
            )
            .monospace()
            .size(10.5)
            .color(c32(148, 163, 184, 255)),
        );
        return;
    }
    ui.spacing_mut().item_spacing.y = 1.5;
    for line in lines {
        match line {
            LiveDiffLine::Added(ln, text) => {
                egui::Frame::NONE
                    .fill(c32(16, 72, 52, 165))
                    .corner_radius(egui::CornerRadius::ZERO)
                    .inner_margin(egui::Margin::symmetric(4, 1))
                    .show(ui, |r| {
                        r.label(
                            egui::RichText::new(format!("{ln:>4} + {text}"))
                                .monospace()
                                .size(11.0)
                                .color(c32(167, 243, 208, 255)),
                        );
                    });
            }
            LiveDiffLine::Removed(ln, text) => {
                egui::Frame::NONE
                    .fill(c32(95, 22, 32, 165))
                    .corner_radius(egui::CornerRadius::ZERO)
                    .inner_margin(egui::Margin::symmetric(4, 1))
                    .show(ui, |r| {
                        r.label(
                            egui::RichText::new(format!("{ln:>4} - {text}"))
                                .monospace()
                                .size(11.0)
                                .color(c32(254, 202, 202, 255)),
                        );
                    });
            }
            LiveDiffLine::Context(ln, text) => {
                ui.label(
                    egui::RichText::new(format!("{ln:>4}   {text}"))
                        .monospace()
                        .size(10.8)
                        .color(c32(148, 163, 184, 215)),
                );
            }
        }
    }
}
