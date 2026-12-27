//! Input fields with names that a screen reader and the tests can find.

use eframe::egui::{self, Color32, DragValue, Response, TextEdit};
use lytkit_format::Rgba;

/// Names a field for screen readers and tests.
pub(crate) fn name(response: &Response, label: &str) {
    let context = &response.ctx;
    context.accesskit_node_builder(response.id, |node| node.set_label(label));
}

/// A number that can be dragged or typed. True if it changed.
pub(crate) fn number(
    ui: &mut egui::Ui,
    label: &str,
    prefix: &str,
    value: &mut f32,
    speed: f32,
) -> bool {
    let mut new = *value;
    let field = DragValue::new(&mut new).speed(speed).max_decimals(3);
    let response = ui.add(field.prefix(prefix)).on_hover_text(label);
    name(&response, label);
    let changed = response.changed() && new.is_finite() && new != *value;
    if changed {
        *value = new;
    }
    changed
}

/// A whole number from 0 to 255.
pub(crate) fn byte(ui: &mut egui::Ui, label: &str, value: &mut u8) -> bool {
    let response = ui.add(DragValue::new(value)).on_hover_text(label);
    name(&response, label);
    response.changed()
}

/// A color, as a button that opens a picker and as text like `FF8000FF`.
pub(crate) fn color(ui: &mut egui::Ui, label: &str, value: &mut Rgba) -> bool {
    let old = *value;
    let mut parts = [old.r, old.g, old.b, old.a];
    let button = ui.color_edit_button_srgba_unmultiplied(&mut parts);
    name(&button, &format!("{label} picker"));
    if button.changed() {
        *value = Rgba::new(parts[0], parts[1], parts[2], parts[3]);
    }

    // The text is kept while it is typed, since a half typed color is not a color.
    let id = ui.make_persistent_id(("color text", label));
    let typed = ui.data(|d| d.get_temp::<String>(id));
    // An undo changes the color while the text is still there.
    let typed = typed.filter(|text| parse_color(text).is_none_or(|color| color == old));
    let written = format!("{:02X}{:02X}{:02X}{:02X}", old.r, old.g, old.b, old.a);
    let mut text = typed.unwrap_or(written);
    let field = TextEdit::singleline(&mut text)
        .desired_width(80.0)
        .char_limit(9);
    let response = ui.add(field).on_hover_text("Red, green, blue and alpha");
    name(&response, label);
    if response.changed()
        && let Some(color) = parse_color(&text)
    {
        *value = color;
    }
    let typing = response.has_focus();
    ui.data_mut(|d| {
        if typing {
            d.insert_temp(id, text);
        } else {
            d.remove::<String>(id);
        }
    });
    *value != old
}

/// Reads six or eight hexadecimal digits. Six leave the color opaque.
fn parse_color(text: &str) -> Option<Rgba> {
    let digits = text.trim().trim_start_matches('#');
    if !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let value = u32::from_str_radix(digits, 16).ok()?;
    let value = match digits.len() {
        6 => value << 8 | 0xff,
        8 => value,
        _ => return None,
    };
    let [r, g, b, a] = value.to_be_bytes();
    Some(Rgba::new(r, g, b, a))
}

/// A point of a rectangle, from 0 to 2 on each axis, chosen on a grid.
pub(crate) fn point(ui: &mut egui::Ui, label: &str, value: &mut [u8; 2]) -> bool {
    let old = *value;
    let names = |[x, y]: [u8; 2]| {
        let row = ["top", "center", "bottom"][usize::from(y)];
        let column = ["left", "center", "right"][usize::from(x)];
        format!("{label} {row} {column}")
    };
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(2.0, 2.0);
        for y in 0..3 {
            ui.horizontal(|ui| {
                for x in 0..3 {
                    let selected = old == [x, y];
                    let dot = egui::RichText::new("•").color(if selected {
                        Color32::WHITE
                    } else {
                        Color32::GRAY
                    });
                    let button = egui::Button::selectable(selected, dot);
                    let response = ui.add_sized([18.0, 14.0], button.frame(true));
                    let response = response.on_hover_text(names([x, y]));
                    name(&response, &names([x, y]));
                    if response.clicked() {
                        *value = [x, y];
                    }
                }
            });
        }
    });
    *value != old
}

/// A choice from a list. True if it changed.
pub(crate) fn choice<T: PartialEq + Copy>(
    ui: &mut egui::Ui,
    label: &str,
    value: &mut T,
    options: &[(T, String)],
) -> bool {
    let old = *value;
    let shown = options.iter().find(|(v, _)| *v == old);
    let shown = shown.map_or("Unknown", |(_, name)| name.as_str());
    let combo = egui::ComboBox::from_id_salt(label)
        .selected_text(shown)
        .truncate()
        .show_ui(ui, |ui| {
            for (option, text) in options {
                ui.selectable_value(value, *option, text);
            }
        });
    name(&combo.response, label);
    *value != old
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_are_read_from_text() {
        assert_eq!(parse_color("#FF8000"), Some(Rgba::new(255, 128, 0, 255)));
        assert_eq!(parse_color(" 01020304 "), Some(Rgba::new(1, 2, 3, 4)));
        for bad in ["", "FFF", "+FF8000", "GG0000", "FF80001"] {
            assert_eq!(parse_color(bad), None, "{bad}");
        }
    }
}
