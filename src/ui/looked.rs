//! Az önce bakılan eşyalar panelin altında, birbiriyle karşılaştırılsın diye.

use super::check::cut;
use super::kit::*;
use crate::lang::t;
use crate::looked::Seen;
use crate::render::Rates;
use egui::*;

/// As many as two columns of three hold; the panel must not outgrow the screen.
const MOST: usize = 6;
const HIGH: f32 = 22.0;

/// Name and number of pieces, and what they are worth together.
fn words(s: &Seen, r: Rates) -> (String, String) {
    let name = if s.stack > 1 { format!("{} × {}", whole(s.stack as f64), s.name) } else { s.name.clone() };
    let worth = s.divine.map_or("–".into(), |v| {
        let (n, unit) = total(v, 2, true, r.exalted);
        format!("{n} {unit}")
    });
    (name, worth)
}

/// The items looked at just now, dearest first; returns the one pressed.
pub fn show(ui: &mut Ui, seen: &[Seen], rates: Rates) -> Option<u64> {
    if seen.is_empty() {
        return None;
    }
    let mut hit = None;
    ui.spacing_mut().item_spacing.y = 2.0;
    text(ui, t("Az önce baktıkların", "Looked at just now"), 12.5, INK2).on_hover_text(t("Son üç dakika, pahalıdan ucuza. Yığınlar toplamıyla yazılır.", "The last three minutes, dearest first. Stacks with their whole price."));
    let shown = &seen[..seen.len().min(MOST)];
    let (all, _) = ui.allocate_exact_size(vec2(ui.available_width(), HIGH * shown.len().div_ceil(2) as f32), Sense::hover());
    let wide = (all.width() - 8.0) / 2.0;
    for (n, s) in shown.iter().enumerate() {
        let at = Rect::from_min_size(all.min + vec2((n % 2) as f32 * (wide + 8.0), (n / 2) as f32 * HIGH), vec2(wide, HIGH));
        let resp = ui.interact(at, ui.id().with(("az önce", s.id)), Sense::click());
        let (label, worth) = words(s, rates);
        name(ui, &resp, &format!("az önce {}", s.name));
        ui.painter().rect_filled(at.shrink2(vec2(0.0, 1.0)), 2.0, if resp.hovered() { hex(0x22333a) } else { TILE });
        let end = ui.painter().text(at.right_center() - vec2(8.0, 0.0), Align2::RIGHT_CENTER, worth, body(13.0), if s.divine.is_some() { MOLTEN } else { INK2 }).left();
        cut(ui, at.min + vec2(8.0, 2.5), end - at.left() - 16.0, &label, 13.0, rarity(s.rarity));
        focus_ring(ui, &resp, at, 2.0);
        if hand(resp).on_hover_text(t("Yeniden bak", "Check again")).clicked() {
            hit = Some(s.id);
        }
    }
    hit
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stacks_are_written_with_their_whole_price() {
        let r = Rates { exalted: 300.0, chaos: 30.0 };
        let s = |stack, divine| Seen { id: 1, name: "Regal Orb".into(), stack, rarity: crate::item::Rarity::Currency, divine };
        assert_eq!(words(&s(7, Some(0.1)), r), ("7 × Regal Orb".into(), "30 ex".into()));
        assert_eq!(words(&s(1, Some(2.0)), r), ("Regal Orb".into(), "2 div".into()));
        assert_eq!(words(&s(1, None), r).1, "–");
    }
}
