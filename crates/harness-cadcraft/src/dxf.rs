//! Minimal DXF R12 (AC1009) writer for [`harness_core::drawing::Sheet`].
//!
//! The DXF is an interchange file consumed by CADCraft (`cadcraft-cli run`),
//! which validates it, saves its own DXF and plots PDF/PNG. Keeping the writer
//! small and standard means other CAD tools can open the DXF too.

use std::fmt::Write as _;

use harness_core::drawing::{Entity, Layer, Sheet, TextAnchor};

/// Drawing extents plus everything written into the ENTITIES section.
pub fn sheet_to_dxf(sheet: &Sheet) -> String {
    let mut out = String::new();
    let (min_x, min_y, max_x, max_y) = extents(sheet);

    // ---------------------------------------------------------------- HEADER
    g(&mut out, 0, "SECTION");
    g(&mut out, 2, "HEADER");
    g(&mut out, 9, "$ACADVER");
    g(&mut out, 1, "AC1009");
    g(&mut out, 9, "$INSBASE");
    g(&mut out, 10, 0.0);
    g(&mut out, 20, 0.0);
    g(&mut out, 30, 0.0);
    g(&mut out, 9, "$EXTMIN");
    g(&mut out, 10, fmt(min_x));
    g(&mut out, 20, fmt(min_y));
    g(&mut out, 30, 0.0);
    g(&mut out, 9, "$EXTMAX");
    g(&mut out, 10, fmt(max_x));
    g(&mut out, 20, fmt(max_y));
    g(&mut out, 30, 0.0);
    g(&mut out, 9, "$LIMMIN");
    g(&mut out, 10, 0.0);
    g(&mut out, 20, 0.0);
    g(&mut out, 9, "$LIMMAX");
    g(&mut out, 10, fmt(sheet.width));
    g(&mut out, 20, fmt(sheet.height));
    g(&mut out, 9, "$MEASUREMENT");
    g(&mut out, 70, 1);
    g(&mut out, 0, "ENDSEC");

    // ---------------------------------------------------------------- TABLES
    g(&mut out, 0, "SECTION");
    g(&mut out, 2, "TABLES");

    // Linetypes.
    g(&mut out, 0, "TABLE");
    g(&mut out, 2, "LTYPE");
    g(&mut out, 70, 2);
    g(&mut out, 0, "LTYPE");
    g(&mut out, 2, "CONTINUOUS");
    g(&mut out, 70, 64);
    g(&mut out, 3, "Solid line");
    g(&mut out, 72, 65);
    g(&mut out, 73, 0);
    g(&mut out, 40, 0.0);
    g(&mut out, 0, "LTYPE");
    g(&mut out, 2, "DASHED");
    g(&mut out, 70, 64);
    g(&mut out, 3, "Dashed __ __ __");
    g(&mut out, 72, 65);
    g(&mut out, 73, 2);
    g(&mut out, 40, 4.5);
    g(&mut out, 49, 3.0);
    g(&mut out, 49, -1.5);
    g(&mut out, 0, "ENDTAB");

    // Layers.
    let layers = [
        Layer::Outline,
        Layer::Center,
        Layer::Connector,
        Layer::Cavity,
        Layer::Text,
        Layer::Dimension,
        Layer::Title,
        Layer::Table,
        Layer::Notes,
    ];
    g(&mut out, 0, "TABLE");
    g(&mut out, 2, "LAYER");
    g(&mut out, 70, layers.len());
    for layer in layers {
        g(&mut out, 0, "LAYER");
        g(&mut out, 2, layer.name());
        g(&mut out, 70, 0);
        g(&mut out, 62, aci(layer));
        g(
            &mut out,
            6,
            if layer.dashed() {
                "DASHED"
            } else {
                "CONTINUOUS"
            },
        );
    }
    g(&mut out, 0, "ENDTAB");

    // Text styles (regular and bold TrueType fonts).
    g(&mut out, 0, "TABLE");
    g(&mut out, 2, "STYLE");
    g(&mut out, 70, 2);
    for (name, font) in [("ARIAL", "arial.ttf"), ("ARIALBD", "arialbd.ttf")] {
        g(&mut out, 0, "STYLE");
        g(&mut out, 2, name);
        g(&mut out, 70, 0);
        g(&mut out, 40, 0.0);
        g(&mut out, 41, 1.0);
        g(&mut out, 50, 0.0);
        g(&mut out, 71, 0);
        g(&mut out, 42, 2.5);
        g(&mut out, 3, font);
        g(&mut out, 4, "");
    }
    g(&mut out, 0, "ENDTAB");
    g(&mut out, 0, "ENDSEC");

    // ---------------------------------------------------------------- BLOCKS
    g(&mut out, 0, "SECTION");
    g(&mut out, 2, "BLOCKS");
    g(&mut out, 0, "ENDSEC");

    // ---------------------------------------------------------------- ENTITIES
    g(&mut out, 0, "SECTION");
    g(&mut out, 2, "ENTITIES");
    for entity in &sheet.entities {
        match entity {
            Entity::Line { layer, a, b } => {
                g(&mut out, 0, "LINE");
                g(&mut out, 8, layer.name());
                g(&mut out, 10, fmt(a.x));
                g(&mut out, 20, fmt(a.y));
                g(&mut out, 30, 0.0);
                g(&mut out, 11, fmt(b.x));
                g(&mut out, 21, fmt(b.y));
                g(&mut out, 31, 0.0);
            }
            Entity::Polyline {
                layer,
                points,
                closed,
            } => {
                if points.len() < 2 {
                    continue;
                }
                g(&mut out, 0, "POLYLINE");
                g(&mut out, 8, layer.name());
                g(&mut out, 66, 1);
                g(&mut out, 10, 0.0);
                g(&mut out, 20, 0.0);
                g(&mut out, 30, 0.0);
                g(&mut out, 70, if *closed { 1 } else { 0 });
                for p in points {
                    g(&mut out, 0, "VERTEX");
                    g(&mut out, 8, layer.name());
                    g(&mut out, 10, fmt(p.x));
                    g(&mut out, 20, fmt(p.y));
                    g(&mut out, 30, 0.0);
                }
                g(&mut out, 0, "SEQEND");
                g(&mut out, 8, layer.name());
            }
            Entity::Circle {
                layer,
                center,
                radius,
            } => {
                g(&mut out, 0, "CIRCLE");
                g(&mut out, 8, layer.name());
                g(&mut out, 10, fmt(center.x));
                g(&mut out, 20, fmt(center.y));
                g(&mut out, 30, 0.0);
                g(&mut out, 40, fmt(*radius));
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
                g(&mut out, 0, "TEXT");
                g(&mut out, 8, layer.name());
                g(&mut out, 10, fmt(at.x));
                g(&mut out, 20, fmt(at.y));
                g(&mut out, 30, 0.0);
                g(&mut out, 40, fmt(*height));
                g(&mut out, 1, escape_text(text));
                g(&mut out, 50, fmt(*rotation_deg));
                g(&mut out, 7, if *bold { "ARIALBD" } else { "ARIAL" });
                g(
                    &mut out,
                    72,
                    match anchor {
                        TextAnchor::Start => 0,
                        TextAnchor::Middle => 1,
                        TextAnchor::End => 2,
                    },
                );
                if !matches!(anchor, TextAnchor::Start) {
                    // Second alignment point carries the baseline anchor when justified.
                    g(&mut out, 11, fmt(at.x));
                    g(&mut out, 21, fmt(at.y));
                    g(&mut out, 31, 0.0);
                }
                g(&mut out, 73, 0);
            }
        }
    }
    g(&mut out, 0, "ENDSEC");
    g(&mut out, 0, "EOF");
    out
}

fn fmt(v: f64) -> String {
    // Trim noise but keep meaningful precision (0.001 mm is far beyond drafting needs).
    let r = (v * 1000.0).round() / 1000.0;
    if r == 0.0 {
        "0.0".to_string()
    } else {
        format!("{r}")
    }
}

fn g(out: &mut String, code: i32, value: impl std::fmt::Display) {
    // DXF group codes are right-aligned in three columns by convention.
    let _ = writeln!(out, "{code:>3}");
    let _ = writeln!(out, "{value}");
}

fn aci(layer: Layer) -> u16 {
    match layer {
        Layer::Outline | Layer::Text | Layer::Title | Layer::Table | Layer::Notes => 7,
        Layer::Center => 4,
        Layer::Connector | Layer::Cavity => 5,
        Layer::Dimension => 8,
    }
}

/// R12 DXF text: ASCII only, with DXF control codes for symbols the stroke and
/// TrueType renderers understand: `%%d` degree, `%%p` plus/minus, `%%c` diameter.
fn escape_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '\r' | '\n' => out.push(' '),
            '°' => out.push_str("%%d"),
            '±' => out.push_str("%%p"),
            'Ø' | '⌀' => out.push_str("%%c"),
            '—' | '–' => out.push('-'),
            '…' => out.push_str("..."),
            '\u{00A0}' => out.push(' '),
            c if c.is_ascii() => out.push(c),
            _ => out.push('?'),
        }
    }
    out
}

fn extents(sheet: &Sheet) -> (f64, f64, f64, f64) {
    let b = harness_core::drawing::entity_bounds(&sheet.entities);
    if b.is_empty() {
        (0.0, 0.0, sheet.width, sheet.height)
    } else {
        (b.min.x, b.min.y, b.max.x, b.max.y)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use harness_core::drawing::Entity as E;
    use harness_core::geometry::Point;

    #[test]
    fn writes_layers_and_text() {
        let sheet = Sheet {
            name: "t".into(),
            title: "T".into(),
            width: 297.0,
            height: 210.0,
            entities: vec![
                E::Line {
                    layer: Layer::Outline,
                    a: Point::new(0.0, 0.0),
                    b: Point::new(10.0, 5.0),
                },
                E::Text {
                    layer: Layer::Text,
                    at: Point::new(5.0, 5.0),
                    height: 2.5,
                    text: "Ø8 ±5 — 90°".into(),
                    anchor: TextAnchor::Middle,
                    rotation_deg: 30.0,
                    bold: true,
                },
            ],
        };
        let dxf = sheet_to_dxf(&sheet);
        assert!(dxf.contains("AC1009"));
        assert!(dxf.contains("HARNESS-OUTLINE"));
        assert!(dxf.contains("%%c8 %%p5 - 90%%d"));
        assert!(dxf.contains("\n 11\n5\n 21\n5\n"));
        assert!(dxf.ends_with("  0\nEOF\n"));
    }
}
