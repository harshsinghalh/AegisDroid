use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};
use serde::{Deserialize, Serialize};
use vmm_core::error::{AegisError, Result};

const MAX_XML_DEPTH: usize = 128;
const MAX_XML_NODES: usize = 50_000;

/// Screen-space rectangle decoded from Android `uiautomator` `[x1,y1][x2,y2]` bounds.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Rect {
    #[must_use]
    pub const fn new(left: i32, top: i32, right: i32, bottom: i32) -> Self {
        Self {
            left,
            top,
            right,
            bottom,
        }
    }

    #[must_use]
    pub const fn width(self) -> i32 {
        self.right.saturating_sub(self.left)
    }

    #[must_use]
    pub const fn height(self) -> i32 {
        self.bottom.saturating_sub(self.top)
    }

    #[must_use]
    pub const fn center(self) -> (i32, i32) {
        (
            self.left.saturating_add(self.width() / 2),
            self.top.saturating_add(self.height() / 2),
        )
    }

    #[must_use]
    pub const fn as_array(self) -> [i32; 4] {
        [self.left, self.top, self.right, self.bottom]
    }
}

/// Structured Android accessibility tree node parsed from `uiautomator dump` XML.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UiNode {
    pub resource_id: String,
    pub text: String,
    pub content_desc: String,
    pub class_name: String,
    pub package_name: String,
    pub bounds: Rect,
    pub clickable: bool,
    pub enabled: bool,
    #[serde(default)]
    pub checked: bool,
    #[serde(default)]
    pub focused: bool,
    #[serde(default)]
    pub scrollable: bool,
    #[serde(default)]
    pub children: Vec<UiNode>,
}

/// Parses `[x1,y1][x2,y2]` into a [`Rect`], rejecting malformed or inverted coordinates.
pub fn parse_bounds(raw: &str) -> Result<Rect> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(Rect::default());
    }
    let after_open = trimmed.strip_prefix('[').ok_or_else(|| {
        AegisError::invalid_input(format!("Malformed uiautomator bounds '{trimmed}'."))
    })?;
    let (first_pair, rest) = after_open.split_once("][").ok_or_else(|| {
        AegisError::invalid_input(format!("Malformed uiautomator bounds '{trimmed}'."))
    })?;
    let second_pair = rest.strip_suffix(']').ok_or_else(|| {
        AegisError::invalid_input(format!("Malformed uiautomator bounds '{trimmed}'."))
    })?;

    let (x1_s, y1_s) = first_pair.split_once(',').ok_or_else(|| {
        AegisError::invalid_input(format!("Malformed start point in bounds '{trimmed}'."))
    })?;
    let (x2_s, y2_s) = second_pair.split_once(',').ok_or_else(|| {
        AegisError::invalid_input(format!("Malformed end point in bounds '{trimmed}'."))
    })?;

    let left: i32 = x1_s.trim().parse().map_err(|_| {
        AegisError::invalid_input(format!("Invalid left coordinate in bounds '{trimmed}'."))
    })?;
    let top: i32 = y1_s.trim().parse().map_err(|_| {
        AegisError::invalid_input(format!("Invalid top coordinate in bounds '{trimmed}'."))
    })?;
    let right: i32 = x2_s.trim().parse().map_err(|_| {
        AegisError::invalid_input(format!("Invalid right coordinate in bounds '{trimmed}'."))
    })?;
    let bottom: i32 = y2_s.trim().parse().map_err(|_| {
        AegisError::invalid_input(format!("Invalid bottom coordinate in bounds '{trimmed}'."))
    })?;

    if right < left || bottom < top {
        return Err(AegisError::invalid_input(format!(
            "Inverted uiautomator bounds '{trimmed}'."
        )));
    }

    Ok(Rect::new(left, top, right, bottom))
}

/// Streaming parser turning Android `uiautomator dump` XML into root [`UiNode`] trees.
pub fn parse_uiautomator_xml(xml: &str) -> Result<Vec<UiNode>> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);

    let mut stack: Vec<UiNode> = Vec::new();
    let mut roots: Vec<UiNode> = Vec::new();
    let mut saw_hierarchy = false;
    let mut in_hierarchy = false;
    let mut node_count = 0usize;

    loop {
        match reader.read_event() {
            Ok(Event::Start(ref e)) => {
                let name = e.name();
                match name.as_ref() {
                    b"hierarchy" => {
                        saw_hierarchy = true;
                        in_hierarchy = true;
                    }
                    b"node" => {
                        node_count = node_count.saturating_add(1);
                        if node_count > MAX_XML_NODES {
                            return Err(AegisError::invalid_input(format!(
                                "uiautomator XML exceeded node limit ({MAX_XML_NODES})."
                            )));
                        }
                        if stack.len() >= MAX_XML_DEPTH {
                            return Err(AegisError::invalid_input(format!(
                                "uiautomator XML exceeded nesting limit ({MAX_XML_DEPTH})."
                            )));
                        }
                        let node = build_node_from_attrs(e)?;
                        stack.push(node);
                    }
                    _ => {}
                }
            }
            Ok(Event::Empty(ref e)) => {
                if e.name().as_ref() == b"node" {
                    node_count = node_count.saturating_add(1);
                    if node_count > MAX_XML_NODES {
                        return Err(AegisError::invalid_input(format!(
                            "uiautomator XML exceeded node limit ({MAX_XML_NODES})."
                        )));
                    }
                    let node = build_node_from_attrs(e)?;
                    attach_node(&mut stack, &mut roots, node);
                } else if e.name().as_ref() == b"hierarchy" {
                    saw_hierarchy = true;
                }
            }
            Ok(Event::End(ref e)) => match e.name().as_ref() {
                b"node" => {
                    let Some(node) = stack.pop() else {
                        return Err(AegisError::invalid_input(
                            "Malformed uiautomator XML: unexpected closing </node>.",
                        ));
                    };
                    attach_node(&mut stack, &mut roots, node);
                }
                b"hierarchy" => {
                    if !stack.is_empty() {
                        return Err(AegisError::invalid_input(
                            "Malformed uiautomator XML: unclosed <node> inside </hierarchy>.",
                        ));
                    }
                    in_hierarchy = false;
                }
                _ => {}
            },
            Ok(Event::Eof) => break,
            Ok(_) => {}
            Err(err) => {
                return Err(AegisError::invalid_input(format!(
                    "Malformed uiautomator XML at byte {}: {err}",
                    reader.error_position()
                )));
            }
        }
    }

    if !stack.is_empty() {
        return Err(AegisError::invalid_input(
            "Malformed uiautomator XML: unclosed <node> tag at EOF.",
        ));
    }
    if in_hierarchy {
        return Err(AegisError::invalid_input(
            "Malformed uiautomator XML: unclosed <hierarchy> tag at EOF.",
        ));
    }
    if !saw_hierarchy && roots.is_empty() {
        return Err(AegisError::invalid_input(
            "uiautomator XML does not contain a <hierarchy> or <node> element.",
        ));
    }

    Ok(roots)
}

fn attach_node(stack: &mut [UiNode], roots: &mut Vec<UiNode>, node: UiNode) {
    if let Some(parent) = stack.last_mut() {
        parent.children.push(node);
    } else {
        roots.push(node);
    }
}

fn build_node_from_attrs(elem: &BytesStart<'_>) -> Result<UiNode> {
    let mut node = UiNode::default();
    for attr_res in elem.attributes() {
        let attr = attr_res.map_err(|err| {
            AegisError::invalid_input(format!("Malformed XML attribute in <node>: {err}"))
        })?;
        let val = attr
            .unescape_value()
            .map_err(|err| {
                AegisError::invalid_input(format!("Invalid XML entity escape in <node>: {err}"))
            })?
            .into_owned();

        match attr.key.as_ref() {
            b"resource-id" => node.resource_id = val,
            b"text" => node.text = val,
            b"content-desc" => node.content_desc = val,
            b"class" => node.class_name = val,
            b"package" => node.package_name = val,
            b"bounds" => {
                node.bounds = parse_bounds(&val).unwrap_or_default();
            }
            b"clickable" => node.clickable = parse_xml_bool(&val),
            b"enabled" => node.enabled = parse_xml_bool(&val),
            b"checked" => node.checked = parse_xml_bool(&val),
            b"focused" => node.focused = parse_xml_bool(&val),
            b"scrollable" => node.scrollable = parse_xml_bool(&val),
            _ => {}
        }
    }
    Ok(node)
}

fn parse_xml_bool(raw: &str) -> bool {
    raw.eq_ignore_ascii_case("true") || raw.trim() == "1"
}

/// Predicate clause compiled from a selector string.
#[derive(Debug, Clone, PartialEq, Eq)]
enum SelectorClause {
    TextExact(String),
    TextContains(String),
    IdExact(String),
    IdContains(String),
    DescExact(String),
    DescContains(String),
    ClassExact(String),
    PackageExact(String),
    Clickable(bool),
    Enabled(bool),
    BareFuzzy(String),
}

/// Finds all nodes in `roots` matching `selector`.
///
/// Supported syntax:
/// - Exact/contains predicates combined with `&&`:
///   `text=Play`, `text~=play`, `id=com.app:id/ok`, `resource-id~=ok`,
///   `desc=Close`, `content-desc~=close`, `class=android.widget.Button`,
///   `pkg=com.app`, `clickable=true`, `enabled=true`.
/// - Bare text (e.g. `Play`) performs a case-insensitive substring match against
///   `text`, `content_desc`, and `resource_id`.
#[must_use]
pub fn find_nodes<'a>(roots: &'a [UiNode], selector: &str) -> Vec<&'a UiNode> {
    let trimmed = selector.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    let clauses = parse_selector_clauses(trimmed);
    if clauses.is_empty() {
        return Vec::new();
    }
    let mut matches = Vec::new();
    for root in roots {
        collect_matching(root, &clauses, &mut matches);
    }
    matches
}

fn parse_selector_clauses(expr: &str) -> Vec<SelectorClause> {
    expr.split("&&")
        .filter_map(|raw| {
            let part = raw.trim();
            if part.is_empty() {
                return None;
            }
            if let Some((k, v)) = part.split_once("~=") {
                let key = k.trim().to_ascii_lowercase();
                let val = v.trim().to_ascii_lowercase();
                return match key.as_str() {
                    "text" => Some(SelectorClause::TextContains(val)),
                    "id" | "resource-id" | "resourceid" => Some(SelectorClause::IdContains(val)),
                    "desc" | "content-desc" | "contentdesc" => {
                        Some(SelectorClause::DescContains(val))
                    }
                    _ => Some(SelectorClause::BareFuzzy(part.to_ascii_lowercase())),
                };
            }
            if let Some((k, v)) = part.split_once('=') {
                let key = k.trim().to_ascii_lowercase();
                let val = v.trim().to_owned();
                return match key.as_str() {
                    "text" => Some(SelectorClause::TextExact(val)),
                    "id" | "resource-id" | "resourceid" => Some(SelectorClause::IdExact(val)),
                    "desc" | "content-desc" | "contentdesc" => Some(SelectorClause::DescExact(val)),
                    "class" => Some(SelectorClause::ClassExact(val)),
                    "pkg" | "package" => Some(SelectorClause::PackageExact(val)),
                    "clickable" => Some(SelectorClause::Clickable(parse_xml_bool(&val))),
                    "enabled" => Some(SelectorClause::Enabled(parse_xml_bool(&val))),
                    _ => Some(SelectorClause::BareFuzzy(part.to_ascii_lowercase())),
                };
            }
            Some(SelectorClause::BareFuzzy(part.to_ascii_lowercase()))
        })
        .collect()
}

fn collect_matching<'a>(node: &'a UiNode, clauses: &[SelectorClause], out: &mut Vec<&'a UiNode>) {
    if clauses.iter().all(|c| clause_matches(node, c)) {
        out.push(node);
    }
    for child in &node.children {
        collect_matching(child, clauses, out);
    }
}

fn clause_matches(node: &UiNode, clause: &SelectorClause) -> bool {
    match clause {
        SelectorClause::TextExact(expected) => node.text == *expected,
        SelectorClause::TextContains(needle) => node.text.to_ascii_lowercase().contains(needle),
        SelectorClause::IdExact(expected) => node.resource_id == *expected,
        SelectorClause::IdContains(needle) => {
            node.resource_id.to_ascii_lowercase().contains(needle)
        }
        SelectorClause::DescExact(expected) => node.content_desc == *expected,
        SelectorClause::DescContains(needle) => {
            node.content_desc.to_ascii_lowercase().contains(needle)
        }
        SelectorClause::ClassExact(expected) => node.class_name == *expected,
        SelectorClause::PackageExact(expected) => node.package_name == *expected,
        SelectorClause::Clickable(expected) => node.clickable == *expected,
        SelectorClause::Enabled(expected) => node.enabled == *expected,
        SelectorClause::BareFuzzy(needle) => {
            node.text.to_ascii_lowercase().contains(needle)
                || node.content_desc.to_ascii_lowercase().contains(needle)
                || node.resource_id.to_ascii_lowercase().contains(needle)
        }
    }
}
