use std::collections::BTreeMap;

use indexmap::IndexMap;
use serde::Serialize;

use crate::library::Sourcing;
use crate::resolve::Resolved;

#[derive(Debug, Clone, Serialize)]
pub struct WireRow {
    pub item: usize,
    pub wire_id: String,
    pub label: String,
    pub net: String,
    pub from: String,
    pub from_terminal: String,
    pub from_seal: String,
    pub to: String,
    pub to_terminal: String,
    pub to_seal: String,
    pub wire_part: String,
    pub awg: String,
    pub color: String,
    pub twist: String,
    pub role: String,
    pub route_length_mm: f64,
    pub developed_length_mm: f64,
    pub allowance_from_mm: f64,
    pub allowance_to_mm: f64,
    pub cut_length_mm: f64,
    pub tolerance_mm: f64,
    pub notes: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct BomRow {
    pub item: usize,
    pub category: String,
    pub part: String,
    pub description: String,
    pub qty: f64,
    pub unit: String,
    pub length_mm: Option<f64>,
    pub notes: String,
    pub mpn: String,
    pub distributor: String,
    pub url: String,
    pub unit_cost: Option<f64>,
}

/// One row of the printable label list: a wire or cable label text and the
/// label part used to make it.
#[derive(Debug, Clone, Serialize)]
pub struct LabelRow {
    pub item: usize,
    pub entity: String,
    pub kind: String,
    pub label: String,
    pub label_part: String,
    pub description: String,
    pub size: String,
    pub material: String,
    pub notes: String,
}

pub fn wire_list(r: &Resolved) -> Vec<WireRow> {
    let mut rows = Vec::new();
    for (item, (wid, w)) in r.wires.iter().enumerate() {
        let (from, from_terminal, from_seal) = match &w.from {
            Some(ep) => (
                ep.key(),
                r.terminal_id_for(ep).unwrap_or("").to_string(),
                r.seal_id_for(ep).unwrap_or("").to_string(),
            ),
            None => (String::new(), String::new(), String::new()),
        };
        let (to, to_terminal, to_seal) = match &w.to {
            Some(ep) => (
                ep.key(),
                r.terminal_id_for(ep).unwrap_or("").to_string(),
                r.seal_id_for(ep).unwrap_or("").to_string(),
            ),
            None => (String::new(), String::new(), String::new()),
        };
        rows.push(WireRow {
            item: item + 1,
            wire_id: wid.clone(),
            label: w.label.clone(),
            net: w.instance.net.clone().unwrap_or_default(),
            from,
            from_terminal,
            from_seal,
            to,
            to_terminal,
            to_seal,
            wire_part: w.wire_type_id.clone(),
            awg: w
                .wire_type
                .as_ref()
                .map(|t| t.awg.to_string())
                .unwrap_or_default(),
            color: w.color.clone(),
            twist: w.twist.clone().unwrap_or_default(),
            role: w.role.clone().unwrap_or_default(),
            route_length_mm: round1(w.route_length_mm),
            developed_length_mm: round1(w.developed_length_mm),
            allowance_from_mm: round1(w.allowance_from_mm),
            allowance_to_mm: round1(w.allowance_to_mm),
            cut_length_mm: round1(w.cut_length_mm),
            tolerance_mm: round1(w.tolerance_mm),
            notes: w.instance.notes.clone().unwrap_or_default(),
        });
    }
    rows
}

pub fn bom_rows(r: &Resolved) -> Vec<BomRow> {
    let mut rows: Vec<BomRow> = Vec::new();
    let mut item = 0usize;
    let mut push = |category: &str,
                    part: &str,
                    desc: &str,
                    qty: f64,
                    unit: &str,
                    len: Option<f64>,
                    notes: String,
                    sourcing: Option<&Sourcing>| {
        item += 1;
        rows.push(BomRow {
            item,
            category: category.to_string(),
            part: part.to_string(),
            description: desc.to_string(),
            qty,
            unit: unit.to_string(),
            length_mm: len.map(round1),
            notes,
            mpn: sourcing.and_then(|s| s.mpn.clone()).unwrap_or_default(),
            distributor: sourcing
                .and_then(|s| s.distributor.clone())
                .unwrap_or_default(),
            url: sourcing.and_then(|s| s.url.clone()).unwrap_or_default(),
            unit_cost: sourcing.and_then(|s| s.unit_cost),
        });
    };

    // Connectors.
    for (cid, c) in &r.connectors {
        let desc = c
            .part
            .as_ref()
            .map(|p| p.name.clone())
            .unwrap_or_else(|| c.instance.part.clone());
        push(
            "Connector",
            &c.instance.part,
            &desc,
            1.0,
            "ea",
            None,
            format!(
                "{cid}{}",
                c.instance
                    .label
                    .as_ref()
                    .map(|l| format!(" — {l}"))
                    .unwrap_or_default()
            ),
            c.part.as_ref().and_then(|p| p.sourcing.as_ref()),
        );
    }

    // Splice joints: one per net joined at a splice point.
    for (sid, s) in &r.splices {
        let mut groups: IndexMap<String, Vec<String>> = IndexMap::new();
        for wid in &s.wires {
            if let Some(w) = r.wires.get(wid) {
                let net = w
                    .instance
                    .net
                    .clone()
                    .unwrap_or_else(|| "(no net)".to_string());
                groups.entry(net).or_default().push(wid.clone());
            }
        }
        if groups.is_empty() {
            continue;
        }
        let notes = groups
            .iter()
            .map(|(net, ids)| format!("{net}: {}", ids.join(", ")))
            .collect::<Vec<_>>()
            .join("; ");
        let desc = match &s.instance.label {
            Some(l) => format!("Wire splice joint — {l}"),
            None => "Wire splice joint".to_string(),
        };
        let qty = groups.len() as f64;
        push(
            "Splice",
            "splice-joint",
            &desc,
            qty,
            "ea",
            None,
            format!("{sid}: {notes}"),
            None,
        );
    }

    // Used cavities per connector, from wire endpoints.
    let mut used: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for w in r.wires.values() {
        for ep in [&w.from, &w.to].into_iter().flatten() {
            if ep.is_splice {
                continue;
            }
            let entry = used.entry(ep.connector.clone()).or_default();
            if !entry.contains(&ep.cavity) {
                entry.push(ep.cavity.clone());
            }
        }
    }

    // Terminals.
    for (cid, c) in &r.connectors {
        let Some(part) = &c.part else { continue };
        let Some(tid) = &part.terminal else { continue };
        let count = used.get(cid).map(|v| v.len()).unwrap_or(0);
        if count == 0 {
            continue;
        }
        let desc = r
            .library
            .terminals
            .get(tid)
            .map(|t| t.name.clone())
            .unwrap_or_else(|| tid.clone());
        push(
            "Terminal",
            tid,
            &desc,
            count as f64,
            "ea",
            None,
            format!("{cid}: cavities {}", used[cid].join(", ")),
            r.library
                .terminals
                .get(tid)
                .and_then(|t| t.sourcing.as_ref()),
        );
    }

    // Seals.
    for (cid, c) in &r.connectors {
        let Some(part) = &c.part else { continue };
        let Some(sid) = &part.seal else { continue };
        let count = used.get(cid).map(|v| v.len()).unwrap_or(0);
        if count == 0 {
            continue;
        }
        let desc = r
            .library
            .seals
            .get(sid)
            .map(|s| s.name.clone())
            .unwrap_or_else(|| sid.clone());
        push(
            "Seal",
            sid,
            &desc,
            count as f64,
            "ea",
            None,
            format!("{cid}: cavities {}", used[cid].join(", ")),
            r.library.seals.get(sid).and_then(|s| s.sourcing.as_ref()),
        );
    }

    // Wire, grouped by part and colour. Conductors of a multi-core cable part
    // are bought as part of the cable and are not separate wire BOM rows.
    let mut wire_groups: IndexMap<(String, String), (usize, f64, Vec<String>, Vec<String>)> =
        IndexMap::new();
    for (wid, w) in &r.wires {
        if w.multicore {
            continue;
        }
        let entry = wire_groups
            .entry((w.wire_type_id.clone(), w.color.clone()))
            .or_insert_with(|| (0, 0.0, Vec::new(), Vec::new()));
        entry.0 += 1;
        entry.1 += w.cut_length_mm;
        entry.2.push(wid.clone());
        if let Some(twist) = &w.twist {
            entry.3.push(format!("{wid} twisted {twist}"));
        }
    }
    for ((part, color), (count, total, ids, twisted)) in wire_groups {
        let desc = match r.library.wires.get(&part) {
            Some(wt) => format!("{} — {}", wt.name, color),
            None => format!("{part} — {color}"),
        };
        let mut notes = format!("{} ({})", ids.join(", "), color);
        if !twisted.is_empty() {
            notes.push_str(&format!("; {}", twisted.join(", ")));
        }
        push(
            "Wire",
            &part,
            &desc,
            count as f64,
            "pcs",
            Some(total),
            notes,
            r.library.wires.get(&part).and_then(|w| w.sourcing.as_ref()),
        );
    }

    // Multi-core jacketed cable parts, priced and ordered by the metre.
    for (cid, c) in &r.cables {
        let Some(part) = &c.part else { continue };
        let part_id = c.instance.part.clone().unwrap_or_default();
        let metres = (c.cut_length_mm / 10.0).round() / 100.0;
        let mut notes = format!(
            "{cid}: {:.0} mm cut, {} conductors AWG {}",
            c.cut_length_mm, part.conductors, part.awg
        );
        let cores: Vec<String> = c
            .wires
            .iter()
            .filter_map(|wid| r.wires.get(wid))
            .filter_map(|w| w.core.map(|n| n.to_string()))
            .collect();
        if !cores.is_empty() {
            notes.push_str(&format!("; cores used {}", cores.join(", ")));
        }
        if let Some(shield) = &part.shield {
            notes.push_str(&format!("; shield {shield}"));
        }
        push(
            "Cable",
            &part_id,
            &part.name,
            metres,
            "m",
            Some(c.cut_length_mm),
            notes,
            part.sourcing.as_ref(),
        );
    }

    // Coverings per cable.
    for (cid, c) in &r.cables {
        let Some(cover) = &c.covering else { continue };
        if c.wires.is_empty() {
            continue;
        }
        let part = c
            .instance
            .covering
            .clone()
            .unwrap_or_else(|| cover.name.clone());
        push(
            "Covering",
            &part,
            &cover.name,
            1.0,
            "pcs",
            Some(c.route_length_mm),
            format!(
                "{cid}: {} ({:.1} mm route)",
                cover.kind.as_str(),
                c.route_length_mm
            ),
            cover.sourcing.as_ref(),
        );
    }

    // Shields per cable.
    for (cid, c) in &r.cables {
        let Some(shield) = &c.shield else { continue };
        if c.wires.is_empty() {
            continue;
        }
        let part = c
            .instance
            .shield
            .clone()
            .unwrap_or_else(|| shield.name.clone());
        let count = c.wires.len();
        let mut notes = format!(
            "{cid}: over {count} wire{}",
            if count == 1 { "" } else { "s" }
        );
        if let Some(drain) = &c.instance.drain {
            notes.push_str(&format!(" (drain {drain})"));
        }
        push(
            "Shield",
            &part,
            &shield.name,
            1.0,
            "pcs",
            Some(c.route_length_mm),
            notes,
            shield.sourcing.as_ref(),
        );
    }

    // Labels: one purchased part per label-part id, covering all wires and cables that use it.
    let mut label_groups: IndexMap<String, Vec<String>> = IndexMap::new();
    for (wid, w) in &r.wires {
        if let Some(lid) = &w.instance.label_part {
            label_groups
                .entry(lid.clone())
                .or_default()
                .push(wid.clone());
        }
    }
    for (cid, c) in &r.cables {
        if let Some(lid) = &c.instance.label_part {
            label_groups
                .entry(lid.clone())
                .or_default()
                .push(cid.clone());
        }
    }
    for (lid, entities) in label_groups {
        let part = r.library.labels.get(&lid);
        let desc = part.map(|p| p.name.clone()).unwrap_or_else(|| lid.clone());
        let qty = entities.len() as f64;
        push(
            "Label",
            &lid,
            &desc,
            qty,
            "ea",
            None,
            format!("for {}", entities.join(", ")),
            part.and_then(|p| p.sourcing.as_ref()),
        );
    }

    rows
}

/// Label list rows: every wire and cable with the text to print and its label part.
pub fn label_list(r: &Resolved) -> Vec<LabelRow> {
    let mut rows = Vec::new();
    let mut item = 0usize;
    let mut push = |entity: &str, kind: &str, label: &str, label_part: &str, notes: String| {
        item += 1;
        let part = if label_part.is_empty() {
            None
        } else {
            r.library.labels.get(label_part)
        };
        rows.push(LabelRow {
            item,
            entity: entity.to_string(),
            kind: kind.to_string(),
            label: label.to_string(),
            label_part: label_part.to_string(),
            description: part.map(|p| p.name.clone()).unwrap_or_default(),
            size: part.and_then(|p| p.size.clone()).unwrap_or_default(),
            material: part.and_then(|p| p.material.clone()).unwrap_or_default(),
            notes,
        });
    };
    for (wid, w) in &r.wires {
        push(
            wid,
            "wire",
            &w.label,
            w.instance.label_part.as_deref().unwrap_or(""),
            w.instance.notes.clone().unwrap_or_default(),
        );
    }
    for (cid, c) in &r.cables {
        let text = c.instance.label.clone().unwrap_or_else(|| c.id.clone());
        push(
            cid,
            "cable",
            &text,
            c.instance.label_part.as_deref().unwrap_or(""),
            c.instance.notes.clone().unwrap_or_default(),
        );
    }
    rows
}

pub fn label_list_csv(r: &Resolved) -> String {
    let mut wtr = csv::Writer::from_writer(Vec::new());
    wtr.write_record([
        "item",
        "entity",
        "kind",
        "label",
        "label_part",
        "description",
        "size",
        "material",
        "notes",
    ])
    .ok();
    for l in label_list(r) {
        wtr.write_record([
            l.item.to_string(),
            l.entity,
            l.kind,
            l.label,
            l.label_part,
            l.description,
            l.size,
            l.material,
            l.notes,
        ])
        .ok();
    }
    let bytes = wtr.into_inner().unwrap_or_default();
    String::from_utf8(bytes).unwrap_or_default()
}

pub fn wire_list_csv(r: &Resolved) -> String {
    let mut wtr = csv::Writer::from_writer(Vec::new());
    wtr.write_record([
        "item",
        "wire_id",
        "label",
        "net",
        "from",
        "from_terminal",
        "from_seal",
        "to",
        "to_terminal",
        "to_seal",
        "wire_part",
        "awg",
        "color",
        "twist",
        "role",
        "route_length_mm",
        "developed_length_mm",
        "allowance_from_mm",
        "allowance_to_mm",
        "cut_length_mm",
        "tolerance_mm",
        "notes",
    ])
    .ok();
    for w in wire_list(r) {
        wtr.write_record([
            w.item.to_string(),
            w.wire_id,
            w.label,
            w.net,
            w.from,
            w.from_terminal,
            w.from_seal,
            w.to,
            w.to_terminal,
            w.to_seal,
            w.wire_part,
            w.awg,
            w.color,
            w.twist,
            w.role,
            fmt1(w.route_length_mm),
            fmt1(w.developed_length_mm),
            fmt1(w.allowance_from_mm),
            fmt1(w.allowance_to_mm),
            fmt1(w.cut_length_mm),
            fmt1(w.tolerance_mm),
            w.notes,
        ])
        .ok();
    }
    let bytes = wtr.into_inner().unwrap_or_default();
    String::from_utf8(bytes).unwrap_or_default()
}

pub fn bom_csv(r: &Resolved) -> String {
    let mut wtr = csv::Writer::from_writer(Vec::new());
    wtr.write_record([
        "item",
        "category",
        "part",
        "description",
        "qty",
        "unit",
        "length_mm",
        "notes",
        "mpn",
        "distributor",
        "url",
        "unit_cost",
    ])
    .ok();
    for b in bom_rows(r) {
        wtr.write_record([
            b.item.to_string(),
            b.category,
            b.part,
            b.description,
            trim_num(b.qty),
            b.unit,
            b.length_mm.map(fmt1).unwrap_or_default(),
            b.notes,
            b.mpn,
            b.distributor,
            b.url,
            b.unit_cost.map(fmt_cost).unwrap_or_default(),
        ])
        .ok();
    }
    let bytes = wtr.into_inner().unwrap_or_default();
    String::from_utf8(bytes).unwrap_or_default()
}

fn round1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

fn fmt1(v: f64) -> String {
    format!("{v:.1}")
}

/// Unit cost with up to four decimals, trailing zeros trimmed (0.05, 1.2, 2).
fn fmt_cost(v: f64) -> String {
    let s = format!("{v:.4}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s.is_empty() {
        "0".to_string()
    } else {
        s.to_string()
    }
}

fn trim_num(v: f64) -> String {
    if (v - v.round()).abs() < 1e-9 {
        format!("{}", v.round() as i64)
    } else {
        format!("{v}")
    }
}
