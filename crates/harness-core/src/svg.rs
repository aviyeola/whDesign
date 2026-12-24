use crate::drawing::{Entity, Layer, Sheet, TextAnchor};

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

fn stroke(layer: Layer) -> String {
    let mut s = format!(
        "stroke=\"{}\" stroke-width=\"{:.3}\" fill=\"none\" stroke-linecap=\"round\" stroke-linejoin=\"round\"",
        layer.color(),
        layer.width()
    );
    if layer.dashed() {
        s.push_str(" stroke-dasharray=\"3 1.5\"");
    }
    s
}

fn anchor_str(a: TextAnchor) -> &'static str {
    match a {
        TextAnchor::Start => "start",
        TextAnchor::Middle => "middle",
        TextAnchor::End => "end",
    }
}

pub fn sheet_to_svg(sheet: &Sheet) -> String {
    let w = sheet.width;
    let h = sheet.height;
    let mut out = String::new();
    out.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    out.push_str(&format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w:.1}mm\" height=\"{h:.1}mm\" viewBox=\"0 0 {w:.2} {h:.2}\">\n"
    ));
    out.push_str(&format!(
        "<title>{} — {}</title>\n",
        esc(&sheet.title),
        esc(&sheet.name)
    ));
    out.push_str(&format!(
        "<rect x=\"0\" y=\"0\" width=\"{w:.2}\" height=\"{h:.2}\" fill=\"#ffffff\"/>\n"
    ));
    for e in &sheet.entities {
        match e {
            Entity::Line { layer, a, b } => {
                out.push_str(&format!(
                    "<line x1=\"{:.3}\" y1=\"{:.3}\" x2=\"{:.3}\" y2=\"{:.3}\" {}/>\n",
                    a.x,
                    h - a.y,
                    b.x,
                    h - b.y,
                    stroke(*layer)
                ));
            }
            Entity::Polyline {
                layer,
                points,
                closed,
            } => {
                let pts: Vec<String> = points
                    .iter()
                    .map(|p| format!("{:.3},{:.3}", p.x, h - p.y))
                    .collect();
                let tag = if *closed { "polygon" } else { "polyline" };
                out.push_str(&format!(
                    "<{tag} points=\"{}\" {}/>\n",
                    pts.join(" "),
                    stroke(*layer)
                ));
            }
            Entity::Circle {
                layer,
                center,
                radius,
            } => {
                out.push_str(&format!(
                    "<circle cx=\"{:.3}\" cy=\"{:.3}\" r=\"{:.3}\" {}/>\n",
                    center.x,
                    h - center.y,
                    radius,
                    stroke(*layer)
                ));
            }
            Entity::Text {
                layer,
                at,
                height,
                text,
                anchor,
                rotation_deg,
                bold,
            } => {
                let x = at.x;
                let y = h - at.y;
                let weight = if *bold { "bold" } else { "normal" };
                let transform = if rotation_deg.abs() > 1e-6 {
                    format!(
                        " transform=\"rotate({:.2} {:.3} {:.3})\"",
                        -rotation_deg, x, y
                    )
                } else {
                    String::new()
                };
                out.push_str(&format!(
                    "<text x=\"{x:.3}\" y=\"{y:.3}\" font-family=\"Arial, Helvetica, sans-serif\" font-size=\"{height:.3}\" font-weight=\"{weight}\" text-anchor=\"{}\" fill=\"{}\"{transform}>{}</text>\n",
                    anchor_str(*anchor),
                    layer.color(),
                    esc(text)
                ));
            }
        }
    }
    out.push_str("</svg>\n");
    out
}
