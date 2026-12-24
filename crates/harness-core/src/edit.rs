//! Source-level edits to a project's `harness.yaml`.
//!
//! An edit changes the semantic project model (moving a connector/splice,
//! resizing or re-routing a cable), then patches only the affected YAML fields
//! in the original text. Comments, blank lines and untouched fields stay as
//! they were. Validation and rebuilding happen in `harness-cli`; an edit that
//! would leave the project with errors is refused there before anything is
//! written.

use std::collections::BTreeSet;

use crate::geometry::{clean_polyline, Point};
use crate::library::Library;
use crate::model::Project;
use crate::resolve::{resolve, Resolved, RouteSource};

/// Which namespace a node id refers to. Connectors and splices share one id
/// namespace in a project.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeKind {
    Connector,
    Splice,
}

impl NodeKind {
    pub fn as_str(self) -> &'static str {
        match self {
            NodeKind::Connector => "connector",
            NodeKind::Splice => "splice",
        }
    }
}

/// One source edit operation. Coordinates and lengths are millimetres.
#[derive(Debug, Clone)]
pub enum EditOp {
    /// Move a connector or splice to `to`, or by `by` from its current
    /// position. Explicit cable route endpoints attached to the node follow it.
    MoveNode {
        kind: NodeKind,
        id: String,
        to: Option<[f64; 2]>,
        by: Option<[f64; 2]>,
    },
    /// Change a cable's routed (2D/3D) length to `length_mm`, or by `by_mm`,
    /// moving the `to` node along the last straight leg. A cable with only
    /// `length_mm` (no route or anchors) gets its `length_mm` updated instead.
    ResizeCable {
        id: String,
        length_mm: Option<f64>,
        by_mm: Option<f64>,
    },
    /// Replace a cable's route waypoints with `route`. Node `at` positions are
    /// not moved; validation refuses endpoints that do not meet them (`E044`).
    SetRoute { id: String, route: Vec<[f64; 2]> },
}

impl EditOp {
    pub fn action(&self) -> &'static str {
        match self {
            EditOp::MoveNode {
                kind: NodeKind::Connector,
                ..
            } => "move_connector",
            EditOp::MoveNode {
                kind: NodeKind::Splice,
                ..
            } => "move_splice",
            EditOp::ResizeCable { .. } => "resize_cable",
            EditOp::SetRoute { .. } => "set_route",
        }
    }

    pub fn id(&self) -> &str {
        match self {
            EditOp::MoveNode { id, .. }
            | EditOp::ResizeCable { id, .. }
            | EditOp::SetRoute { id, .. } => id,
        }
    }
}

/// Result of applying an edit to the YAML text.
#[derive(Debug, Clone)]
pub struct EditOutcome {
    /// Patched YAML source (not yet written to disk).
    pub yaml: String,
    pub action: String,
    pub id: String,
    pub summary: String,
    pub details: Vec<String>,
}

/// Parse project YAML text (used to validate a patched edit before writing).
pub fn parse_project_yaml(yaml: &str) -> Result<Project, serde_yaml::Error> {
    serde_yaml::from_str(yaml)
}

/// Apply an edit to project YAML text, returning the patched YAML and a short
/// description of what changed. The original project must already validate
/// without errors.
pub fn apply_edit(yaml_text: &str, op: &EditOp, library: &Library) -> Result<EditOutcome, String> {
    let original: Project =
        serde_yaml::from_str(yaml_text).map_err(|e| format!("cannot parse project YAML: {e}"))?;
    let old = resolve(original.clone(), library.clone());
    if old.error_count() > 0 {
        return Err("project has errors; fix them before editing".to_string());
    }

    let mut project = original.clone();
    let mut touched: BTreeSet<String> = BTreeSet::new();
    let mut old_at_for_summary: Option<[f64; 2]> = None;
    let mut new_at_for_summary: Option<[f64; 2]> = None;
    let mut resize_old_len: Option<f64> = None;
    let mut resize_moved: Option<(NodeKind, String, [f64; 2])> = None;

    match op {
        EditOp::MoveNode { kind, id, to, by } => {
            if !node_exists(&original, *kind, id) {
                return Err(format!("unknown {} '{id}'", kind.as_str()));
            }
            let old_at = resolved_node_at(&old, *kind, id);
            let new_at = match (to, by) {
                (Some(to), None) => valid_pair(*to, "destination")?,
                (None, Some(by)) => {
                    let by = valid_pair(*by, "offset")?;
                    let old_at = old_at.ok_or_else(|| {
                        format!(
                            "{} '{id}' has no current position; use --to x,y instead of --by",
                            kind.as_str()
                        )
                    })?;
                    valid_pair([old_at[0] + by[0], old_at[1] + by[1]], "destination")?
                }
                _ => return Err("give exactly one destination (--to) or offset (--by)".into()),
            };
            move_node(&mut project, *kind, id, new_at, &mut touched)?;
            old_at_for_summary = old_at;
            new_at_for_summary = Some(new_at);
        }
        EditOp::ResizeCable {
            id,
            length_mm,
            by_mm,
        } => {
            let Some(old_cable) = old.cables.get(id) else {
                return Err(format!("unknown cable '{id}'"));
            };
            let target = match (length_mm, by_mm) {
                (Some(len), None) => *len,
                (None, Some(delta)) => old_cable.route_length_mm + *delta,
                _ => return Err("give exactly one target length or delta".into()),
            };
            if !target.is_finite() || target <= 0.0 {
                return Err(format!(
                    "target length for cable '{id}' must be a positive number of millimetres"
                ));
            }
            resize_old_len = Some(old_cable.route_length_mm);
            let target = round3(target);

            match old_cable.route_source {
                Some(RouteSource::FromLength) => {
                    // No anchors/route: the length itself is the geometry.
                    if let Some(cable) = project.cables.get_mut(id) {
                        cable.length_mm = Some(target);
                        touched.insert(id.clone());
                    }
                }
                Some(RouteSource::Explicit) | Some(RouteSource::BetweenAnchors) => {
                    let path = &old_cable.path;
                    if path.len() < 2 {
                        return Err(format!("cable '{id}' has no usable route to resize"));
                    }
                    let last = *path.last().unwrap();
                    let prev = path[path.len() - 2];
                    let last_vec = last.sub(prev);
                    let last_len = last_vec.length();
                    if last_len < 1e-9 {
                        return Err(format!("cable '{id}' has a zero-length last leg"));
                    }
                    let delta = target - old_cable.route_length_mm;
                    if last_len + delta <= 1e-6 {
                        let min_len = old_cable.route_length_mm - last_len;
                        return Err(format!(
                            "cannot resize cable '{id}' to {target:.1} mm: its last straight leg is {last_len:.1} mm (minimum route length {min_len:.1} mm); lengthen the earlier route legs, move a splice, or use set_route"
                        ));
                    }
                    let unit = last_vec.mul(1.0 / last_len);
                    let new_last = Point::new(last.x + unit.x * delta, last.y + unit.y * delta);
                    let new_at = valid_pair([new_last.x, new_last.y], "destination")?;

                    let to_kind = node_kind(&project, &old_cable.instance.to).ok_or_else(|| {
                        format!(
                            "cable '{id}' ends at unknown node '{}'",
                            old_cable.instance.to
                        )
                    })?;
                    move_node(
                        &mut project,
                        to_kind,
                        &old_cable.instance.to,
                        new_at,
                        &mut touched,
                    )?;

                    // Normalise an explicit route to the cleaned path with the new end
                    // point; auto routes between anchors stay implicit.
                    if old_cable.route_source == Some(RouteSource::Explicit) {
                        let mut new_route: Vec<[f64; 2]> = cleaned_points(path);
                        if old_cable.instance.from == old_cable.instance.to {
                            if let Some(first_point) = new_route.first_mut() {
                                *first_point = new_at;
                            }
                        }
                        if let Some(last_point) = new_route.last_mut() {
                            *last_point = new_at;
                        }
                        if let Some(cable) = project.cables.get_mut(id) {
                            cable.route = new_route;
                        }
                    }
                    resize_moved = Some((to_kind, old_cable.instance.to.clone(), new_at));
                }
                None => {
                    return Err(format!("cable '{id}' has no usable geometry to resize"));
                }
            }
        }
        EditOp::SetRoute { id, route } => {
            if !original.cables.contains_key(id) {
                return Err(format!("unknown cable '{id}'"));
            }
            if route.len() < 2 {
                return Err("route needs at least two points".to_string());
            }
            let mut points = Vec::with_capacity(route.len());
            for pair in route {
                points.push(valid_pair(*pair, "route point")?);
            }
            resize_old_len = Some(old_cable_route_len(&old, id));
            if let Some(cable) = project.cables.get_mut(id) {
                cable.route = points;
                touched.insert(id.clone());
            }
        }
    }

    // Keep any existing `length_mm` declaration in sync with changed geometry
    // so an edit never introduces an E071 mismatch.
    let provisional = resolve(project.clone(), library.clone());
    for cid in &touched {
        let had_length = original.cables.get(cid).and_then(|c| c.length_mm).is_some();
        if !had_length {
            continue;
        }
        if let Some(rc) = provisional.cables.get(cid) {
            if rc.route_length_mm > 0.0 {
                if let Some(cable) = project.cables.get_mut(cid) {
                    cable.length_mm = Some(round3(rc.route_length_mm));
                }
            }
        }
    }
    let new = resolve(project.clone(), library.clone());

    // ------------------------------------------------------------ patch YAML
    let mut doc = YamlDoc::parse(yaml_text);
    for (id, new_conn) in &project.connectors {
        let old_conn = &original.connectors[id];
        if old_conn.at != new_conn.at {
            if let Some(at) = new_conn.at {
                doc.patch_field("connectors", id, "at", &fmt_pair(at))?;
            }
        }
    }
    for (id, new_splice) in &project.splices {
        let old_splice = &original.splices[id];
        if old_splice.at != new_splice.at {
            if let Some(at) = new_splice.at {
                doc.patch_field("splices", id, "at", &fmt_pair(at))?;
            }
        }
    }
    for (id, new_cable) in &project.cables {
        let old_cable = &original.cables[id];
        if old_cable.route != new_cable.route {
            doc.patch_field("cables", id, "route", &fmt_route(&new_cable.route))?;
        }
        if old_cable.length_mm != new_cable.length_mm {
            if let Some(length) = new_cable.length_mm {
                doc.patch_field("cables", id, "length_mm", &fmt_num(length))?;
            }
        }
    }
    let yaml = doc.to_text();

    // ------------------------------------------------------------ summary
    let id = op.id().to_string();
    let action = op.action().to_string();
    let new_len = |cid: &str| {
        new.cables
            .get(cid)
            .map(|c| c.route_length_mm)
            .unwrap_or(0.0)
    };
    let summary = match op {
        EditOp::MoveNode { kind, .. } => match (old_at_for_summary, new_at_for_summary) {
            (Some(old_at), Some(new_at)) if old_at != new_at => format!(
                "moved {} {id} from {} to {}",
                kind.as_str(),
                fmt_pair(old_at),
                fmt_pair(new_at)
            ),
            (_, Some(new_at)) => format!("moved {} {id} to {}", kind.as_str(), fmt_pair(new_at)),
            _ => format!("moved {} {id}", kind.as_str()),
        },
        EditOp::ResizeCable { .. } => {
            let old = resize_old_len.unwrap_or(0.0);
            let mut s = format!(
                "resized cable {id} from {:.1} to {:.1} mm route",
                old,
                new_len(&id)
            );
            if let Some((kind, node, at)) = &resize_moved {
                s.push_str(&format!(
                    " (moved {} {node} to {})",
                    kind.as_str(),
                    fmt_pair(*at)
                ));
            }
            s
        }
        EditOp::SetRoute { .. } => {
            let n = project.cables.get(&id).map(|c| c.route.len()).unwrap_or(0);
            format!(
                "set route of cable {id} to {n} points, {:.1} mm",
                new_len(&id)
            )
        }
    };

    let mut details: Vec<String> = Vec::new();
    for (cid, cable) in &project.cables {
        if !touched.contains(cid) {
            continue;
        }
        let route_text = if cable.route.is_empty() {
            "auto from anchors".to_string()
        } else {
            fmt_route(&cable.route)
        };
        let rc = new.cables.get(cid);
        let route_len = rc.map(|c| c.route_length_mm).unwrap_or(0.0);
        let cut_len = rc.map(|c| c.cut_length_mm).unwrap_or(0.0);
        details.push(format!(
            "cable {cid}: route {route_text} -> {route_len:.1} mm route, {cut_len:.1} mm cut"
        ));
    }
    if let Some((kind, node, at)) = &resize_moved {
        details.push(format!("{} {node} at {}", kind.as_str(), fmt_pair(*at)));
    }

    Ok(EditOutcome {
        yaml,
        action,
        id,
        summary,
        details,
    })
}

fn old_cable_route_len(r: &Resolved, id: &str) -> f64 {
    r.cables.get(id).map(|c| c.route_length_mm).unwrap_or(0.0)
}

fn node_exists(project: &Project, kind: NodeKind, id: &str) -> bool {
    match kind {
        NodeKind::Connector => project.connectors.contains_key(id),
        NodeKind::Splice => project.splices.contains_key(id),
    }
}

fn node_kind(project: &Project, id: &str) -> Option<NodeKind> {
    if project.connectors.contains_key(id) {
        Some(NodeKind::Connector)
    } else if project.splices.contains_key(id) {
        Some(NodeKind::Splice)
    } else {
        None
    }
}

fn resolved_node_at(r: &Resolved, kind: NodeKind, id: &str) -> Option<[f64; 2]> {
    let point = match kind {
        NodeKind::Connector => r.connectors.get(id).and_then(|c| c.at),
        NodeKind::Splice => r.splices.get(id).and_then(|s| s.at),
    };
    point.map(|p| [p.x, p.y])
}

fn move_node(
    project: &mut Project,
    kind: NodeKind,
    id: &str,
    new_at: [f64; 2],
    touched: &mut BTreeSet<String>,
) -> Result<(), String> {
    if !node_exists(project, kind, id) {
        return Err(format!("unknown {} '{id}'", kind.as_str()));
    }
    match kind {
        NodeKind::Connector => {
            if let Some(conn) = project.connectors.get_mut(id) {
                conn.at = Some(new_at);
            }
        }
        NodeKind::Splice => {
            if let Some(splice) = project.splices.get_mut(id) {
                splice.at = Some(new_at);
            }
        }
    }
    for (cid, cable) in project.cables.iter_mut() {
        let attached = cable.from == id || cable.to == id;
        if !attached {
            continue;
        }
        let mut route_changed = false;
        if cable.from == id {
            if let Some(first) = cable.route.first_mut() {
                *first = new_at;
                route_changed = true;
            }
        }
        if cable.to == id {
            if let Some(last) = cable.route.last_mut() {
                *last = new_at;
                route_changed = true;
            }
        }
        if route_changed || cable.route.is_empty() {
            touched.insert(cid.clone());
        }
    }
    Ok(())
}

fn cleaned_points(path: &[Point]) -> Vec<[f64; 2]> {
    let cleaned = clean_polyline(path);
    let points: Vec<Point> = if cleaned.is_empty() {
        path.to_vec()
    } else {
        cleaned
    };
    points
        .into_iter()
        .map(|p| valid_pair([p.x, p.y], "route point"))
        .collect::<Result<Vec<_>, _>>()
        .unwrap_or_default()
}

fn valid_pair(pair: [f64; 2], what: &str) -> Result<[f64; 2], String> {
    if !pair[0].is_finite() || !pair[1].is_finite() {
        return Err(format!("{what} coordinates must be finite numbers"));
    }
    Ok([round3(pair[0]), round3(pair[1])])
}

fn round3(v: f64) -> f64 {
    let r = (v * 1000.0).round() / 1000.0;
    if r == 0.0 {
        0.0
    } else {
        r
    }
}

fn fmt_num(v: f64) -> String {
    let r = round3(v);
    if (r - r.round()).abs() < 1e-9 {
        format!("{:.0}", r.round())
    } else {
        let s = format!("{r:.3}");
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

fn fmt_pair(pair: [f64; 2]) -> String {
    format!("[{}, {}]", fmt_num(pair[0]), fmt_num(pair[1]))
}

fn fmt_route(route: &[[f64; 2]]) -> String {
    let parts: Vec<String> = route.iter().map(|p| fmt_pair(*p)).collect();
    format!("[{}]", parts.join(", "))
}

// ---------------------------------------------------------------- YAML patcher

/// Minimal line-based YAML field patcher for block-style project maps. It only
/// rewrites the exact `at`, `route` or `length_mm` fields changed by an edit.
struct YamlDoc {
    lines: Vec<String>,
    eol: &'static str,
    trailing_newline: bool,
}

struct ItemRange {
    start: usize,
    end: usize,
    item_indent: usize,
    field_indent: usize,
}

impl YamlDoc {
    fn parse(text: &str) -> Self {
        let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
        let (body, trailing_newline) = if let Some(stripped) = text.strip_suffix("\r\n") {
            (stripped, true)
        } else if let Some(stripped) = text.strip_suffix('\n') {
            (stripped, true)
        } else {
            (text, false)
        };
        let lines = if body.is_empty() {
            Vec::new()
        } else {
            body.split('\n')
                .map(|l| l.strip_suffix('\r').unwrap_or(l).to_string())
                .collect()
        };
        Self {
            lines,
            eol,
            trailing_newline,
        }
    }

    fn to_text(&self) -> String {
        let mut s = self.lines.join(self.eol);
        if self.trailing_newline && !self.lines.is_empty() {
            s.push_str(self.eol);
        } else if self.trailing_newline {
            s.push_str(self.eol);
        }
        s
    }

    fn find_section(&self, section: &str) -> Result<(usize, usize), String> {
        for (i, line) in self.lines.iter().enumerate() {
            if is_ignorable(line) || indent_of(line) != 0 {
                continue;
            }
            if let Some((key, rest)) = parse_key_line(line) {
                if key == section {
                    let value = rest.trim();
                    if !value.is_empty() && !value.starts_with('#') {
                        return Err(format!(
                            "project YAML section '{section}:' is not a block map; reformat it as block YAML to edit it"
                        ));
                    }
                    let end = (i + 1..self.lines.len())
                        .find(|&j| !is_ignorable(&self.lines[j]) && indent_of(&self.lines[j]) == 0)
                        .unwrap_or(self.lines.len());
                    return Ok((i, end));
                }
            }
        }
        Err(format!("project YAML has no '{section}:' section"))
    }

    fn find_item(&self, section: &str, id: &str) -> Result<ItemRange, String> {
        let (header, section_end) = self.find_section(section)?;
        let item_indent = (header + 1..section_end)
            .find(|&j| !is_ignorable(&self.lines[j]))
            .map(|j| indent_of(&self.lines[j]))
            .filter(|&ind| ind > 0)
            .ok_or_else(|| format!("section '{section}:' has no entries to edit"))?;
        for j in header + 1..section_end {
            let line = &self.lines[j];
            if is_ignorable(line) || indent_of(line) != item_indent {
                continue;
            }
            if let Some((key, rest)) = parse_key_line(line) {
                if key != id {
                    continue;
                }
                let value = rest.trim();
                if !value.is_empty() && !value.starts_with('#') {
                    return Err(format!(
                        "{section} entry '{id}' is not a block mapping; reformat it as block YAML to edit it"
                    ));
                }
                let end = (j + 1..section_end)
                    .find(|&k| {
                        !is_ignorable(&self.lines[k]) && indent_of(&self.lines[k]) <= item_indent
                    })
                    .unwrap_or(section_end);
                let field_indent = (j + 1..end)
                    .filter(|&k| !is_ignorable(&self.lines[k]))
                    .map(|k| indent_of(&self.lines[k]))
                    .find(|&d| d > item_indent)
                    .unwrap_or(item_indent + 2);
                return Ok(ItemRange {
                    start: j,
                    end,
                    item_indent,
                    field_indent,
                });
            }
        }
        Err(format!("{section} has no entry '{id}'"))
    }

    fn patch_field(
        &mut self,
        section: &str,
        id: &str,
        field: &str,
        value: &str,
    ) -> Result<(), String> {
        let range = self.find_item(section, id)?;
        let mut found: Option<(usize, String, Option<String>)> = None;
        for k in range.start + 1..range.end {
            let line = &self.lines[k];
            if is_ignorable(line) || indent_of(line) != range.field_indent {
                continue;
            }
            if let Some((key, rest)) = parse_key_line(line) {
                if key == field {
                    let comment = trailing_comment(&rest);
                    found = Some((k, rest, comment));
                    break;
                }
            }
        }
        let suffix = found
            .as_ref()
            .and_then(|(_, _, comment)| comment.as_deref())
            .unwrap_or("")
            .to_string();
        let new_line = format!(
            "{}{}: {}{}",
            " ".repeat(range.field_indent),
            field,
            value,
            suffix
        );
        if let Some((k, rest, _)) = found {
            let trimmed = rest.trim();
            let is_block = trimmed.is_empty() || trimmed.starts_with('#');
            if is_block {
                let mut end = k + 1;
                while end < range.end {
                    if !is_ignorable(&self.lines[end])
                        && indent_of(&self.lines[end]) <= range.field_indent
                    {
                        break;
                    }
                    end += 1;
                }
                while end > k + 1 && is_ignorable(&self.lines[end - 1]) {
                    end -= 1;
                }
                self.lines.splice(k..end, std::iter::once(new_line));
            } else {
                self.lines[k] = new_line;
            }
        } else {
            let mut insert_at = range.start + 1;
            for k in range.start + 1..range.end {
                if !is_ignorable(&self.lines[k]) && indent_of(&self.lines[k]) > range.item_indent {
                    insert_at = k + 1;
                }
            }
            self.lines.insert(insert_at, new_line);
        }
        Ok(())
    }
}

fn indent_of(line: &str) -> usize {
    line.bytes().take_while(|b| *b == b' ').count()
}

fn is_ignorable(line: &str) -> bool {
    let t = line.trim();
    t.is_empty() || t.starts_with('#')
}

/// Return a trailing `# comment` from a field's value part, ignoring `#`
/// inside single/double quoted strings. YAML comments need preceding space.
fn trailing_comment(rest: &str) -> Option<String> {
    let bytes = rest.as_bytes();
    let mut quote: Option<u8> = None;
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        match quote {
            Some(q) => {
                if b == q {
                    if q == b'\'' && i + 1 < bytes.len() && bytes[i + 1] == b'\'' {
                        i += 2;
                        continue;
                    }
                    quote = None;
                } else if q == b'"' && b == b'\\' {
                    i += 2;
                    continue;
                }
            }
            None => {
                if b == b'\'' || b == b'"' {
                    quote = Some(b);
                } else if b == b'#' && (i == 0 || bytes[i - 1].is_ascii_whitespace()) {
                    // Keep the whitespace before `#` so inline-comment spacing
                    // survives replacing the value.
                    let mut start = i;
                    while start > 0 && bytes[start - 1].is_ascii_whitespace() {
                        start -= 1;
                    }
                    let comment = rest[start..].trim_end();
                    return Some(if start == i && !comment.starts_with(char::is_whitespace) {
                        format!(" {comment}")
                    } else {
                        comment.to_string()
                    });
                }
            }
        }
        i += 1;
    }
    None
}

/// Parse `key: rest` for a block mapping line, supporting plain and simply
/// quoted keys. Sequence lines (`- ...`) are not mapping keys.
fn parse_key_line(line: &str) -> Option<(String, String)> {
    let trimmed = line.trim_start();
    if trimmed.is_empty() || trimmed.starts_with('#') {
        return None;
    }
    if trimmed == "-" || trimmed.starts_with("- ") {
        return None;
    }
    let first = trimmed.chars().next()?;
    let (key, after_idx) = if first == '\'' || first == '"' {
        let quote = first;
        let rest = &trimmed[1..];
        let mut end = None;
        for (i, ch) in rest.char_indices() {
            if ch == quote {
                end = Some(i);
                break;
            }
        }
        let idx = end?;
        let key = rest[..idx].to_string();
        (key, 1 + idx + quote.len_utf8())
    } else {
        let idx = trimmed.find(':')?;
        let key = trimmed[..idx].trim();
        if key.is_empty() {
            return None;
        }
        (key.to_string(), idx)
    };
    let after = trimmed[after_idx..].strip_prefix(':')?;
    Some((key, after.to_string()))
}

// Re-export check placeholder removed; field-level edits use YamlDoc only.
