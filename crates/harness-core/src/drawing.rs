use chrono::Local;

use crate::geometry::{offset_polyline, point_along, Bounds, Point};
use crate::resolve::{Resolved, ResolvedConnector, ResolvedWire};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layer {
    Outline,
    Center,
    Connector,
    Cavity,
    Text,
    Dimension,
    Title,
    Table,
    Notes,
}

impl Layer {
    pub fn name(self) -> &'static str {
        match self {
            Layer::Outline => "HARNESS-OUTLINE",
            Layer::Center => "HARNESS-CENTER",
            Layer::Connector => "HARNESS-CONNECTOR",
            Layer::Cavity => "HARNESS-CAVITY",
            Layer::Text => "HARNESS-TEXT",
            Layer::Dimension => "HARNESS-DIM",
            Layer::Title => "HARNESS-TITLE",
            Layer::Table => "HARNESS-TABLE",
            Layer::Notes => "HARNESS-NOTES",
        }
    }

    pub fn color(self) -> &'static str {
        match self {
            Layer::Outline => "#111111",
            Layer::Center => "#0b7f99",
            Layer::Connector => "#1f3f8f",
            Layer::Cavity => "#1f3f8f",
            Layer::Text => "#111111",
            Layer::Dimension => "#4d4d4d",
            Layer::Title => "#111111",
            Layer::Table => "#111111",
            Layer::Notes => "#222222",
        }
    }

    /// Line width in millimetres.
    pub fn width(self) -> f64 {
        match self {
            Layer::Outline => 0.5,
            Layer::Center => 0.25,
            Layer::Connector => 0.45,
            Layer::Cavity => 0.3,
            Layer::Text => 0.0,
            Layer::Dimension => 0.2,
            Layer::Title => 0.4,
            Layer::Table => 0.2,
            Layer::Notes => 0.25,
        }
    }

    pub fn dashed(self) -> bool {
        matches!(self, Layer::Center)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextAnchor {
    Start,
    Middle,
    End,
}

#[derive(Debug, Clone)]
pub enum Entity {
    Line {
        layer: Layer,
        a: Point,
        b: Point,
    },
    Polyline {
        layer: Layer,
        points: Vec<Point>,
        closed: bool,
    },
    Circle {
        layer: Layer,
        center: Point,
        radius: f64,
    },
    Text {
        layer: Layer,
        at: Point,
        height: f64,
        text: String,
        anchor: TextAnchor,
        rotation_deg: f64,
        bold: bool,
    },
}

impl Entity {
    pub fn translated(&self, dx: f64, dy: f64) -> Entity {
        let d = Point::new(dx, dy);
        match self {
            Entity::Line { layer, a, b } => Entity::Line {
                layer: *layer,
                a: a.add(d),
                b: b.add(d),
            },
            Entity::Polyline {
                layer,
                points,
                closed,
            } => Entity::Polyline {
                layer: *layer,
                points: points.iter().map(|p| p.add(d)).collect(),
                closed: *closed,
            },
            Entity::Circle {
                layer,
                center,
                radius,
            } => Entity::Circle {
                layer: *layer,
                center: center.add(d),
                radius: *radius,
            },
            Entity::Text {
                layer,
                at,
                height,
                text,
                anchor,
                rotation_deg,
                bold,
            } => Entity::Text {
                layer: *layer,
                at: at.add(d),
                height: *height,
                text: text.clone(),
                anchor: *anchor,
                rotation_deg: *rotation_deg,
                bold: *bold,
            },
        }
    }
}

#[derive(Debug, Clone)]
pub struct Sheet {
    pub name: String,
    pub title: String,
    pub width: f64,
    pub height: f64,
    pub entities: Vec<Entity>,
}

pub fn estimate_text_width(text: &str, height: f64) -> f64 {
    text.chars().count() as f64 * height * 0.62
}

pub fn entity_bounds(entities: &[Entity]) -> Bounds {
    let mut b = Bounds::empty();
    for e in entities {
        match e {
            Entity::Line { a, b: bb, .. } => {
                b.add_point(*a);
                b.add_point(*bb);
            }
            Entity::Polyline { points, .. } => {
                for p in points {
                    b.add_point(*p);
                }
            }
            Entity::Circle { center, radius, .. } => {
                b.add_point(Point::new(center.x - radius, center.y - radius));
                b.add_point(Point::new(center.x + radius, center.y + radius));
            }
            Entity::Text {
                at,
                height,
                text,
                anchor,
                ..
            } => {
                let w = estimate_text_width(text, *height);
                let (x0, x1) = match anchor {
                    TextAnchor::Start => (at.x, at.x + w),
                    TextAnchor::Middle => (at.x - w / 2.0, at.x + w / 2.0),
                    TextAnchor::End => (at.x - w, at.x),
                };
                b.add_point(Point::new(x0, at.y - height));
                b.add_point(Point::new(x1, at.y + height * 1.2));
            }
        }
    }
    b
}

// ------------------------------------------------------------------ primitives

pub fn line(entities: &mut Vec<Entity>, layer: Layer, a: Point, b: Point) {
    entities.push(Entity::Line { layer, a, b });
}

pub fn polyline(entities: &mut Vec<Entity>, layer: Layer, points: Vec<Point>, closed: bool) {
    entities.push(Entity::Polyline {
        layer,
        points,
        closed,
    });
}

pub fn rect(entities: &mut Vec<Entity>, layer: Layer, min: Point, max: Point) {
    polyline(
        entities,
        layer,
        vec![min, Point::new(max.x, min.y), max, Point::new(min.x, max.y)],
        true,
    );
}

pub fn circle(entities: &mut Vec<Entity>, layer: Layer, center: Point, radius: f64) {
    entities.push(Entity::Circle {
        layer,
        center,
        radius,
    });
}

#[allow(clippy::too_many_arguments)]
pub fn text(
    entities: &mut Vec<Entity>,
    layer: Layer,
    at: Point,
    height: f64,
    text: impl Into<String>,
    anchor: TextAnchor,
    rotation_deg: f64,
    bold: bool,
) {
    entities.push(Entity::Text {
        layer,
        at,
        height,
        text: text.into(),
        anchor,
        rotation_deg,
        bold,
    });
}

/// Centred single-line text: `at` is the visual centre.
pub fn text_centered(
    entities: &mut Vec<Entity>,
    layer: Layer,
    at: Point,
    height: f64,
    content: impl Into<String>,
) {
    text(
        entities,
        layer,
        Point::new(at.x, at.y - height * 0.35),
        height,
        content,
        TextAnchor::Middle,
        0.0,
        false,
    );
}

/// Aligned dimension between `p1` and `p2`; `offset` is signed (left of p1→p2 is positive).
pub fn add_aligned_dimension(
    entities: &mut Vec<Entity>,
    p1: Point,
    p2: Point,
    offset: f64,
    override_text: Option<String>,
) {
    let len = p1.distance(p2);
    if len < 1e-6 {
        return;
    }
    let dir = p2.sub(p1).normalized();
    let normal = dir.left_normal();
    let off = normal.mul(offset);
    let d1 = p1.add(off);
    let d2 = p2.add(off);
    let overshoot = normal.mul(offset.signum() * 1.5);
    line(
        entities,
        Layer::Dimension,
        p1.add(normal.mul(offset.signum() * 0.5)),
        d1.add(overshoot),
    );
    line(
        entities,
        Layer::Dimension,
        p2.add(normal.mul(offset.signum() * 0.5)),
        d2.add(overshoot),
    );
    line(entities, Layer::Dimension, d1, d2);

    // Arrowheads: two short strokes from each tip back into the dimension line.
    let arrow_len = 2.4;
    let half_angle = 14f64.to_radians();
    let back = dir.mul(-1.0);
    for tip in [d1, d2] {
        for sign in [-1.0, 1.0] {
            let a = half_angle * sign;
            let r = Point::new(
                back.x * a.cos() - back.y * a.sin(),
                back.x * a.sin() + back.y * a.cos(),
            );
            line(entities, Layer::Dimension, tip, tip.add(r.mul(arrow_len)));
        }
    }

    let angle = readable_angle(dir);
    let tdir = Point::from_angle_deg(angle);
    let tnormal = tdir.left_normal();
    let mid = d1.lerp(d2, 0.5).add(tnormal.mul(1.0));
    let value = override_text.unwrap_or_else(|| format!("{len:.1}"));
    text(
        entities,
        Layer::Dimension,
        mid,
        2.5,
        value,
        TextAnchor::Middle,
        angle,
        false,
    );
}

pub struct TableOptions<'a> {
    pub col_widths: &'a [f64],
    pub row_height: f64,
    pub font_height: f64,
    pub header: &'a [String],
    pub rows: &'a [Vec<String>],
}

/// Draw a simple grid table with its top-left corner at `at`. Returns the bottom-left y.
pub fn add_table(entities: &mut Vec<Entity>, at: Point, opts: &TableOptions<'_>) -> f64 {
    let total_w: f64 = opts.col_widths.iter().sum();
    let total_h = opts.row_height * (opts.rows.len() + 1) as f64;
    let top = at.y;
    let bottom = top - total_h;
    rect(
        entities,
        Layer::Table,
        Point::new(at.x, bottom),
        Point::new(at.x + total_w, top),
    );
    // Horizontal lines.
    for i in 0..=opts.rows.len() + 1 {
        let y = top - opts.row_height * i as f64;
        line(
            entities,
            Layer::Table,
            Point::new(at.x, y),
            Point::new(at.x + total_w, y),
        );
    }
    // Vertical lines.
    let mut x = at.x;
    line(
        entities,
        Layer::Table,
        Point::new(x, bottom),
        Point::new(x, top),
    );
    for w in opts.col_widths {
        x += w;
        line(
            entities,
            Layer::Table,
            Point::new(x, bottom),
            Point::new(x, top),
        );
    }
    // Header.
    let mut cx = at.x;
    for (i, cell) in opts.header.iter().enumerate() {
        let w = opts.col_widths.get(i).copied().unwrap_or(10.0);
        let text_at = Point::new(
            cx + 1.5,
            top - opts.row_height * 0.5 - opts.font_height * 0.35,
        );
        let max_chars = ((w - 3.0) / (opts.font_height * 0.62)).floor().max(1.0) as usize;
        text(
            entities,
            Layer::Table,
            text_at,
            opts.font_height,
            truncate_chars(cell, max_chars),
            TextAnchor::Start,
            0.0,
            true,
        );
        cx += w;
    }
    // Rows.
    for (r, row) in opts.rows.iter().enumerate() {
        let row_top = top - opts.row_height * (r as f64 + 1.0);
        let mut cx = at.x;
        for (i, w) in opts.col_widths.iter().enumerate() {
            let cell = row.get(i).map(String::as_str).unwrap_or("");
            let text_at = Point::new(
                cx + 1.5,
                row_top - opts.row_height * 0.5 - opts.font_height * 0.35,
            );
            let max_chars = ((w - 3.0) / (opts.font_height * 0.62)).floor().max(1.0) as usize;
            text(
                entities,
                Layer::Table,
                text_at,
                opts.font_height,
                truncate_chars(cell, max_chars),
                TextAnchor::Start,
                0.0,
                false,
            );
            cx += w;
        }
    }
    bottom
}

fn truncate_chars(s: &str, max: usize) -> String {
    let count = s.chars().count();
    if count <= max {
        s.to_string()
    } else if max <= 1 {
        "…".to_string()
    } else {
        let mut t: String = s.chars().take(max - 1).collect();
        t.push('…');
        t
    }
}

// ------------------------------------------------------------------ sheets

const LANDSCAPE_SHEETS: &[(f64, f64)] = &[
    (297.0, 210.0),  // A4
    (420.0, 297.0),  // A3
    (594.0, 420.0),  // A2
    (841.0, 594.0),  // A1
    (1189.0, 841.0), // A0
];

fn choose_sheet(needed_w: f64, needed_h: f64) -> (f64, f64) {
    for (w, h) in LANDSCAPE_SHEETS {
        if *w >= needed_w - 1e-6 && *h >= needed_h - 1e-6 {
            return (*w, *h);
        }
    }
    (needed_w.max(1189.0), needed_h.max(841.0))
}

fn wrap_note(note: &str, max_chars: usize) -> Vec<String> {
    let mut lines = Vec::new();
    let mut current = String::new();
    for word in note.split_whitespace() {
        if current.is_empty() {
            current.push_str(word);
        } else if current.chars().count() + 1 + word.chars().count() <= max_chars {
            current.push(' ');
            current.push_str(word);
        } else {
            lines.push(std::mem::take(&mut current));
            current.push_str(word);
        }
    }
    if !current.is_empty() {
        lines.push(current);
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

/// Add border, title block and notes, translate geometry into the drawing area and size the sheet.
pub fn finalize_sheet(
    name: &str,
    title: &str,
    mut geometry: Vec<Entity>,
    notes: &[String],
    r: &Resolved,
) -> Sheet {
    let mut b = entity_bounds(&geometry);
    if b.is_empty() {
        b = Bounds {
            min: Point::ZERO,
            max: Point::ZERO,
        };
    }
    let needed_w = b.width() + 30.0;
    let needed_h = b.height() + 85.0;
    let (sheet_w, sheet_h) = choose_sheet(needed_w, needed_h);

    let dx = 15.0 - b.min.x;
    let dy = 70.0 - b.min.y;
    let mut entities: Vec<Entity> = geometry.drain(..).map(|e| e.translated(dx, dy)).collect();

    // Border.
    rect(
        &mut entities,
        Layer::Title,
        Point::new(5.0, 5.0),
        Point::new(sheet_w - 5.0, sheet_h - 5.0),
    );

    // Title block, bottom right: 185 x 45 mm.
    let tb_w = 185.0;
    let tb_x = sheet_w - 10.0 - tb_w;
    let tb_y0 = 10.0;
    let tb_y1 = 55.0;
    rect(
        &mut entities,
        Layer::Title,
        Point::new(tb_x, tb_y0),
        Point::new(tb_x + tb_w, tb_y1),
    );
    for y in [38.5, 30.0, 21.5] {
        line(
            &mut entities,
            Layer::Title,
            Point::new(tb_x, y),
            Point::new(tb_x + tb_w, y),
        );
    }
    let revision = r
        .project
        .revision
        .clone()
        .unwrap_or_else(|| "-".to_string());
    let date = Local::now().format("%Y-%m-%d").to_string();
    text(
        &mut entities,
        Layer::Title,
        Point::new(tb_x + 3.0, 47.0),
        4.0,
        r.project.project.clone(),
        TextAnchor::Start,
        0.0,
        true,
    );
    text(
        &mut entities,
        Layer::Title,
        Point::new(tb_x + 3.0, 40.3),
        3.0,
        title.to_string(),
        TextAnchor::Start,
        0.0,
        false,
    );
    text(
        &mut entities,
        Layer::Title,
        Point::new(tb_x + 3.0, 32.3),
        2.5,
        "Scale 1:1",
        TextAnchor::Start,
        0.0,
        false,
    );
    text(
        &mut entities,
        Layer::Title,
        Point::new(tb_x + 40.0, 32.3),
        2.5,
        "Units: mm",
        TextAnchor::Start,
        0.0,
        false,
    );
    text(
        &mut entities,
        Layer::Title,
        Point::new(tb_x + 85.0, 32.3),
        2.5,
        format!("Rev: {revision}"),
        TextAnchor::Start,
        0.0,
        false,
    );
    text(
        &mut entities,
        Layer::Title,
        Point::new(tb_x + 128.0, 32.3),
        2.5,
        "Tol: see notes",
        TextAnchor::Start,
        0.0,
        false,
    );
    text(
        &mut entities,
        Layer::Title,
        Point::new(tb_x + 3.0, 24.0),
        2.5,
        format!("Sheet: {name}"),
        TextAnchor::Start,
        0.0,
        false,
    );
    text(
        &mut entities,
        Layer::Title,
        Point::new(tb_x + 118.0, 24.0),
        2.5,
        format!("Date: {date}"),
        TextAnchor::Start,
        0.0,
        false,
    );
    text(
        &mut entities,
        Layer::Title,
        Point::new(tb_x + 3.0, 14.5),
        2.2,
        "Generated by harness — verify before manufacture",
        TextAnchor::Start,
        0.0,
        false,
    );

    // Notes, bottom left.
    let note_width = tb_x - 20.0 - 5.0;
    let note_font = 2.2;
    let max_chars = ((note_width / (note_font * 0.6)).floor() as usize).max(24);
    let mut note_lines: Vec<String> = Vec::new();
    for (i, n) in notes.iter().enumerate() {
        let prefix = format!("{}. ", i + 1);
        for (j, l) in wrap_note(n, max_chars.saturating_sub(3))
            .into_iter()
            .enumerate()
        {
            if note_lines.len() >= 14 {
                break;
            }
            if j == 0 {
                note_lines.push(format!("{prefix}{l}"));
            } else {
                note_lines.push(format!("   {l}"));
            }
        }
    }
    for (i, l) in note_lines.iter().enumerate() {
        text(
            &mut entities,
            Layer::Notes,
            Point::new(15.0, 56.0 - i as f64 * 3.3),
            note_font,
            l.clone(),
            TextAnchor::Start,
            0.0,
            false,
        );
    }

    Sheet {
        name: name.to_string(),
        title: title.to_string(),
        width: sheet_w,
        height: sheet_h,
        entities,
    }
}

pub fn slug(s: &str) -> String {
    let mut out = String::new();
    let mut last_dash = false;
    for ch in s.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            last_dash = false;
        } else if !last_dash && !out.is_empty() {
            out.push('-');
            last_dash = true;
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    if out.is_empty() {
        "sheet".to_string()
    } else {
        out
    }
}

pub fn build_sheets(r: &Resolved) -> Vec<Sheet> {
    let mut sheets = Vec::new();
    sheets.push(build_assembly_sheet(r));
    sheets.push(build_cable_schedule_sheet(r));
    for id in r.connectors.keys() {
        if let Some(conn) = r.connectors.get(id) {
            if conn.part.is_some() {
                sheets.push(build_pinout_sheet(r, conn));
            }
        }
    }
    sheets.extend(build_wire_list_sheets(r));
    sheets.push(build_bom_sheet(r));
    sheets
}

fn standard_notes(r: &Resolved) -> Vec<String> {
    let mut notes = vec![
        format!(
            "Dimensions in mm. Cut lengths are rounded up to {:.0} mm after end allowances; tolerance ±{:.0} mm unless noted.",
            r.project.defaults.round_up_mm, r.project.defaults.tolerance_mm
        ),
        "Nailboard is 1:1 in model space; do not scale it — use the wire list for cut lengths."
            .to_string(),
    ];
    notes.extend(r.project.notes.iter().cloned());
    notes
}

fn readable_angle(dir: Point) -> f64 {
    let mut angle = dir.angle_deg();
    if angle > 90.0 {
        angle -= 180.0;
    }
    if angle < -90.0 {
        angle += 180.0;
    }
    angle
}

fn build_assembly_sheet(r: &Resolved) -> Sheet {
    let mut e: Vec<Entity> = Vec::new();

    for cable in r.cables.values() {
        if cable.path.len() < 2 {
            continue;
        }
        let radius = (cable.draw_od_mm / 2.0).max(0.0);
        polyline(&mut e, Layer::Center, cable.path.clone(), false);
        if radius > 0.0 {
            let left = offset_polyline(&cable.path, radius);
            let right = offset_polyline(&cable.path, -radius);
            polyline(&mut e, Layer::Outline, left.clone(), false);
            polyline(&mut e, Layer::Outline, right.clone(), false);
            // Flat end caps at both ends.
            line(&mut e, Layer::Outline, left[0], right[0]);
            line(
                &mut e,
                Layer::Outline,
                *left.last().unwrap(),
                *right.last().unwrap(),
            );
        }

        // Dimensions per segment, on the right-hand side of travel.
        let dim_offset = -(radius + 10.0);
        for w in cable.path.windows(2) {
            add_aligned_dimension(&mut e, w[0], w[1], dim_offset, None);
        }

        // Cable label along the route.
        let (pt, dir) = point_along(&cable.path, cable.route_length_mm * 0.5)
            .unwrap_or((cable.path[0], Point::new(1.0, 0.0)));
        let angle = readable_angle(dir);
        let tn = Point::from_angle_deg(angle).left_normal();
        let label = format!(
            "{}  L={:.1}  Ø{:.1}",
            cable.id, cable.route_length_mm, cable.draw_od_mm
        );
        // Stack label lines above the bundle (left of travel), bottom line first.
        let mut lines: Vec<(String, f64)> = vec![(label, 2.5)];
        if let Some(cover) = &cable.covering {
            lines.push((cover.name.clone(), 2.2));
        }
        if let Some(shield) = &cable.shield {
            lines.push((format!("Shield: {}", shield.name), 2.0));
        }
        if !cable.twists.is_empty() {
            let parts: Vec<String> = cable
                .twists
                .iter()
                .map(|t| format!("{} ({})", t.name, t.wires.join(", ")))
                .collect();
            lines.push((format!("Twists: {}", parts.join("; ")), 2.0));
        }
        let line_step = 3.3;
        let count = lines.len();
        for (i, (content, height)) in lines.into_iter().enumerate() {
            let offset = radius + 4.5 + line_step * (count - 1 - i) as f64;
            let lp = pt.add(tn.mul(offset));
            text(
                &mut e,
                Layer::Text,
                lp,
                height,
                content,
                TextAnchor::Middle,
                angle,
                false,
            );
        }
    }

    for (sid, splice) in &r.splices {
        let Some(at) = splice.at else { continue };
        // Splice / branch point marker: concentric circles with the id above.
        circle(&mut e, Layer::Connector, at, 3.2);
        circle(&mut e, Layer::Cavity, at, 1.0);
        let title = match &splice.instance.label {
            Some(l) => format!("{sid} - {l}"),
            None => sid.clone(),
        };
        text(
            &mut e,
            Layer::Text,
            Point::new(at.x, at.y + 5.2),
            2.5,
            title,
            TextAnchor::Middle,
            0.0,
            true,
        );
    }

    for conn in r.connectors.values() {
        if let (Some(part), Some(at)) = (&conn.part, conn.at) {
            draw_connector(
                &mut e,
                conn,
                part,
                at,
                1.0,
                Some(conn.exit_dir.unwrap_or(Point::new(1.0, 0.0))),
            );
        }
    }

    let mut notes = standard_notes(r);
    for cable in r.cables.values() {
        if cable.path.len() < 2 {
            continue;
        }
        let mut extras = String::new();
        if let Some(c) = &cable.covering {
            extras.push_str(&format!("; covering {}, OD {:.1} mm", c.name, c.od_mm));
        }
        if let Some(s) = &cable.shield {
            extras.push_str(&format!("; shield {}", s.name));
            if let Some(d) = &cable.instance.drain {
                extras.push_str(&format!(" (drain {d})"));
            }
        }
        let allow = format!(
            "Cable {}: route {:.1} mm, cut {:.1} mm = route + {:.0} at {} + {:.0} at {}{}.",
            cable.id,
            cable.route_length_mm,
            cable.cut_length_mm,
            cable.end_allowance_from_mm,
            cable.instance.from,
            cable.end_allowance_to_mm,
            cable.instance.to,
            extras
        );
        notes.push(allow);
        for twist in &cable.twists {
            notes.push(format!(
                "Cable {} twist {}: {} at lay {:.1} mm, developed length x{:.3}.",
                cable.id,
                twist.name,
                twist.wires.join(", "),
                twist.lay_mm,
                twist.factor
            ));
        }
    }
    for (sid, splice) in &r.splices {
        let at = splice
            .at
            .map(|p| format!(" at ({:.0}, {:.0})", p.x, p.y))
            .unwrap_or_default();
        let wires = if splice.wires.is_empty() {
            "no wire endpoints".to_string()
        } else {
            format!("joins {}", splice.wires.join(", "))
        };
        notes.push(format!(
            "Splice {sid}{at}: {wires} (cables: {}).",
            if splice.cables.is_empty() {
                "none".to_string()
            } else {
                splice.cables.join(", ")
            }
        ));
    }

    finalize_sheet(
        "01-assembly",
        "Cable harness assembly — 1:1 nailboard",
        e,
        &notes,
        r,
    )
}

fn draw_connector(
    e: &mut Vec<Entity>,
    conn: &ResolvedConnector,
    part: &crate::library::ConnectorPart,
    anchor: Point,
    scale: f64,
    exit_dir: Option<Point>,
) {
    let dir = exit_dir.unwrap_or(Point::new(1.0, 0.0));
    let perp = dir.left_normal();
    let body = part.body_size();
    let w = body.width_mm * scale;
    let d = body.depth_mm * scale;
    let back = anchor.sub(dir.mul(d));
    let corners = vec![
        anchor.add(perp.mul(w / 2.0)),
        anchor.sub(perp.mul(w / 2.0)),
        back.sub(perp.mul(w / 2.0)),
        back.add(perp.mul(w / 2.0)),
    ];
    let max_x = corners
        .iter()
        .map(|p| p.x)
        .fold(f64::NEG_INFINITY, f64::max);
    let max_y = corners
        .iter()
        .map(|p| p.y)
        .fold(f64::NEG_INFINITY, f64::max);
    polyline(e, Layer::Connector, corners, true);

    // Cavity grid, centred in the body.
    let labels = part.cavity_labels();
    let columns = part.columns().max(1);
    let rows = part.rows.max(1);
    let pitch = part.cavity_pitch_mm * scale;
    let row_pitch = part.row_pitch() * scale;
    let center = anchor.sub(dir.mul(d / 2.0));
    let radius = (pitch.min(row_pitch) * 0.27).clamp(0.45 * scale, 2.2 * scale);
    let font = (radius * 0.95).clamp(1.0 * scale, 2.0 * scale);
    for (idx, label) in labels.iter().enumerate() {
        if idx >= part.cavities {
            break;
        }
        let col = idx % columns;
        let row = idx / columns;
        let across = (col as f64 - (columns as f64 - 1.0) / 2.0) * pitch;
        let along = ((rows as f64 - 1.0) / 2.0 - row as f64) * row_pitch;
        let pos = center.add(perp.mul(across)).add(dir.mul(along));
        circle(e, Layer::Cavity, pos, radius);
        text_centered(e, Layer::Cavity, pos, font, label.clone());
    }

    // Connector label above the body's top-right corner, always horizontal.
    let label_x = max_x + 2.0 * scale;
    let text_str = match &conn.instance.label {
        Some(l) => format!("{} - {}", conn.id, l),
        None => conn.id.clone(),
    };
    text(
        e,
        Layer::Text,
        Point::new(label_x, max_y + 4.5 * scale),
        2.5 * scale,
        text_str,
        TextAnchor::Start,
        0.0,
        true,
    );
    text(
        e,
        Layer::Text,
        Point::new(label_x, max_y + 1.0 * scale),
        2.0 * scale,
        part.name.clone(),
        TextAnchor::Start,
        0.0,
        false,
    );
}

fn build_pinout_sheet(r: &Resolved, conn: &ResolvedConnector) -> Sheet {
    let part = conn.part.as_ref().expect("caller checks part");
    let mut e: Vec<Entity> = Vec::new();
    let body = part.body_size();
    let scale = (150.0_f64 / body.width_mm.max(1.0)).clamp(2.5, 6.0);
    let w = body.width_mm * scale;
    let d = body.depth_mm * scale;

    // Face view centred at the origin; cable side toward the bottom.
    let min = Point::new(-w / 2.0, -d / 2.0);
    let max = Point::new(w / 2.0, d / 2.0);
    rect(&mut e, Layer::Connector, min, max);
    // Cable-side marker.
    line(
        &mut e,
        Layer::Connector,
        Point::new(-w / 2.0, -d / 2.0 - 2.0),
        Point::new(w / 2.0, -d / 2.0 - 2.0),
    );
    text(
        &mut e,
        Layer::Text,
        Point::new(0.0, -d / 2.0 - 6.0),
        2.2,
        "cable side",
        TextAnchor::Middle,
        0.0,
        false,
    );

    let labels = part.cavity_labels();
    let columns = part.columns().max(1);
    let rows = part.rows.max(1);
    let pitch = part.cavity_pitch_mm * scale;
    let row_pitch = part.row_pitch() * scale;
    let radius = (pitch.min(row_pitch) * 0.25).clamp(1.8, 5.0);
    let font = (radius * 0.9).clamp(1.4, 2.6);
    for (idx, label) in labels.iter().enumerate() {
        if idx >= part.cavities {
            break;
        }
        let col = idx % columns;
        let row = idx / columns;
        let x = (col as f64 - (columns as f64 - 1.0) / 2.0) * pitch;
        // Row 0 at the cable side (bottom of the face view).
        let y = ((rows as f64 - 1.0) / 2.0 - row as f64) * row_pitch;
        let pos = Point::new(x, y);
        circle(&mut e, Layer::Cavity, pos, radius);
        text_centered(&mut e, Layer::Cavity, pos, font, label.clone());
    }

    // Heading above the face view.
    text(
        &mut e,
        Layer::Text,
        Point::new(0.0, d / 2.0 + 12.0),
        3.5,
        format!("{} — {}", conn.id, part.name),
        TextAnchor::Middle,
        0.0,
        true,
    );
    text(
        &mut e,
        Layer::Text,
        Point::new(0.0, d / 2.0 + 6.0),
        2.4,
        format!(
            "Part: {}  |  {}  |  {} cavities  |  face view (not to scale)",
            conn.instance.part,
            part.gender.as_str(),
            part.cavities
        ),
        TextAnchor::Middle,
        0.0,
        false,
    );

    // Pinout table on the right.
    let cache = cavity_wire_map(r);
    let header: Vec<String> = ["Cavity", "Net", "Wire", "AWG", "Color", "To"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    let mut rows_out: Vec<Vec<String>> = Vec::new();
    for label in &labels {
        let key = format!("{}.{}", conn.id, label);
        match cache.get(&key) {
            Some((wid, w, far)) => {
                rows_out.push(vec![
                    label.clone(),
                    w.instance.net.clone().unwrap_or_else(|| "—".into()),
                    wid.clone(),
                    w.wire_type
                        .as_ref()
                        .map(|t| t.awg.to_string())
                        .unwrap_or_else(|| "—".into()),
                    w.color.clone(),
                    far.clone(),
                ]);
            }
            None => rows_out.push(vec![
                label.clone(),
                "—".into(),
                "—".into(),
                "—".into(),
                "—".into(),
                "—".into(),
            ]),
        }
    }
    let widths = [16.0, 30.0, 20.0, 12.0, 20.0, 26.0];
    let table_x = w / 2.0 + 14.0;
    let table_top = d / 2.0 + 4.0;
    add_table(
        &mut e,
        Point::new(table_x, table_top),
        &TableOptions {
            col_widths: &widths,
            row_height: 6.0,
            font_height: 2.4,
            header: &header,
            rows: &rows_out,
        },
    );

    let notes = standard_notes(r);
    finalize_sheet(
        &format!("pinout-{}", slug(&conn.id)),
        &format!("Connector pinout — {}", conn.id),
        e,
        &notes,
        r,
    )
}

fn cavity_wire_map(
    r: &Resolved,
) -> std::collections::BTreeMap<String, (String, ResolvedWire, String)> {
    let mut map = std::collections::BTreeMap::new();
    for (wid, w) in &r.wires {
        for (near, far) in [(&w.from, &w.to), (&w.to, &w.from)] {
            if let (Some(near), Some(far)) = (near, far) {
                map.insert(near.key(), (wid.clone(), w.clone(), far.key()));
            }
        }
    }
    map
}

fn build_cable_schedule_sheet(r: &Resolved) -> Sheet {
    let header: Vec<String> = [
        "Cable",
        "From",
        "To",
        "Route mm",
        "Cut mm",
        "Bundle OD",
        "Draw OD",
        "Bend R",
        "Covering",
        "Shield",
        "Twists",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let widths = [
        14.0, 13.0, 13.0, 17.0, 15.0, 19.0, 16.0, 15.0, 42.0, 46.0, 40.0,
    ];
    let rows: Vec<Vec<String>> = r
        .cables
        .values()
        .map(|c| {
            let covering = c
                .covering
                .as_ref()
                .map(|x| x.name.clone())
                .unwrap_or_else(|| "none".to_string());
            let shield = c
                .shield
                .as_ref()
                .map(|s| s.name.clone())
                .unwrap_or_else(|| "none".to_string());
            let twists = if c.twists.is_empty() {
                "none".to_string()
            } else {
                c.twists
                    .iter()
                    .map(|t| format!("{} ({}, lay {:.1})", t.name, t.wires.join(", "), t.lay_mm))
                    .collect::<Vec<_>>()
                    .join("; ")
            };
            vec![
                c.id.clone(),
                c.instance.from.clone(),
                c.instance.to.clone(),
                format!("{:.1}", c.route_length_mm),
                format!("{:.1}", c.cut_length_mm),
                format!("{:.2}", c.bundle_od_mm),
                format!("{:.1}", c.draw_od_mm),
                format!("{:.1}", c.required_bend_radius_mm),
                covering,
                shield,
                twists,
            ]
        })
        .collect();
    let mut e = Vec::new();
    text(
        &mut e,
        Layer::Text,
        Point::new(0.0, 12.0),
        4.0,
        "Cable schedule",
        TextAnchor::Start,
        0.0,
        true,
    );
    text(
        &mut e,
        Layer::Text,
        Point::new(0.0, 6.0),
        2.4,
        "All dimensions in mm. Cut = route + both end allowances rounded up; bend R = required minimum bend radius.",
        TextAnchor::Start,
        0.0,
        false,
    );
    add_table(
        &mut e,
        Point::new(0.0, 0.0),
        &TableOptions {
            col_widths: &widths,
            row_height: 5.5,
            font_height: 2.3,
            header: &header,
            rows: &rows,
        },
    );
    finalize_sheet(
        "02-cable-schedule",
        "Cable schedule",
        e,
        &standard_notes(r),
        r,
    )
}

fn build_wire_list_sheets(r: &Resolved) -> Vec<Sheet> {
    let all = crate::bom::wire_list(r);
    let header: Vec<String> = [
        "Item",
        "Wire",
        "Net",
        "From",
        "To",
        "Wire part",
        "AWG",
        "Color",
        "Twist",
        "Role",
        "Cut mm",
        "Tol ±mm",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let widths = [
        10.0, 13.0, 19.0, 23.0, 23.0, 21.0, 10.0, 11.0, 11.0, 12.0, 16.0, 14.0,
    ];
    let per_page = 28usize;
    let mut sheets = Vec::new();
    let chunks: Vec<&[crate::bom::WireRow]> = if all.is_empty() {
        vec![&[][..]]
    } else {
        all.chunks(per_page).collect()
    };
    for (page, chunk) in chunks.iter().enumerate() {
        let mut e = Vec::new();
        text(
            &mut e,
            Layer::Text,
            Point::new(0.0, 12.0),
            4.0,
            "Wire list / cut list",
            TextAnchor::Start,
            0.0,
            true,
        );
        text(
            &mut e,
            Layer::Text,
            Point::new(0.0, 6.0),
            2.4,
            "Cut length = developed length + end allowances, rounded up; twisted wires use the twisted developed length.",
            TextAnchor::Start,
            0.0,
            false,
        );
        let rows: Vec<Vec<String>> = chunk
            .iter()
            .map(|w| {
                vec![
                    w.item.to_string(),
                    w.wire_id.clone(),
                    w.net.clone(),
                    w.from.clone(),
                    w.to.clone(),
                    w.wire_part.clone(),
                    w.awg.clone(),
                    w.color.clone(),
                    w.twist.clone(),
                    w.role.clone(),
                    format!("{:.1}", w.cut_length_mm),
                    format!("{:.1}", w.tolerance_mm),
                ]
            })
            .collect();
        add_table(
            &mut e,
            Point::new(0.0, 0.0),
            &TableOptions {
                col_widths: &widths,
                row_height: 5.5,
                font_height: 2.4,
                header: &header,
                rows: &rows,
            },
        );
        let name = if chunks.len() > 1 {
            format!("03-wire-list-{}", page + 1)
        } else {
            "03-wire-list".to_string()
        };
        let title = if chunks.len() > 1 {
            format!("Wire list / cut list (page {})", page + 1)
        } else {
            "Wire list / cut list".to_string()
        };
        sheets.push(finalize_sheet(&name, &title, e, &standard_notes(r), r));
    }
    sheets
}

fn build_bom_sheet(r: &Resolved) -> Sheet {
    let all = crate::bom::bom_rows(r);
    let header: Vec<String> = [
        "Item",
        "Category",
        "Part",
        "Description",
        "Qty",
        "Unit",
        "Length mm",
        "MPN",
        "Distributor",
        "Unit cost",
        "Notes",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let widths = [
        10.0, 18.0, 28.0, 50.0, 8.0, 9.0, 14.0, 24.0, 14.0, 12.0, 38.0,
    ];
    let rows: Vec<Vec<String>> = all
        .iter()
        .map(|b| {
            vec![
                b.item.to_string(),
                b.category.clone(),
                b.part.clone(),
                b.description.clone(),
                if (b.qty - b.qty.round()).abs() < 1e-9 {
                    format!("{}", b.qty.round() as i64)
                } else {
                    format!("{}", b.qty)
                },
                b.unit.clone(),
                b.length_mm.map(|v| format!("{v:.1}")).unwrap_or_default(),
                b.mpn.clone(),
                b.distributor.clone(),
                b.unit_cost
                    .map(|v| {
                        let s = format!("{v:.4}");
                        s.trim_end_matches('0').trim_end_matches('.').to_string()
                    })
                    .unwrap_or_default(),
                b.notes.clone(),
            ]
        })
        .collect();
    let mut e = Vec::new();
    text(
        &mut e,
        Layer::Text,
        Point::new(0.0, 12.0),
        4.0,
        "Bill of materials",
        TextAnchor::Start,
        0.0,
        true,
    );
    text(
        &mut e,
        Layer::Text,
        Point::new(0.0, 6.0),
        2.4,
        "Library ratings and sourcing data are defaults; confirm against the part datasheet and distributor before ordering.",
        TextAnchor::Start,
        0.0,
        false,
    );
    add_table(
        &mut e,
        Point::new(0.0, 0.0),
        &TableOptions {
            col_widths: &widths,
            row_height: 5.5,
            font_height: 2.3,
            header: &header,
            rows: &rows,
        },
    );
    finalize_sheet("04-bom", "Bill of materials", e, &standard_notes(r), r)
}
