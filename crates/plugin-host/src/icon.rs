//! SVG icons shipped by tenant packages.
//!
//! An icon is parsed without DTD support and rebuilt from an allowlist of
//! shapes, attributes and value grammars. Nothing that can load a resource,
//! run code or reference another element survives, so the Admin UI can render
//! the resulting [`Glyph`] tree as SVG elements without sanitizing markup.

use std::collections::BTreeMap;

use anyhow::{Result, bail, ensure};
use serde::{Deserialize, Serialize};

const SVG_NS: &str = "http://www.w3.org/2000/svg";
/// Largest accepted icon source.
pub const MAX_MARKUP: usize = 8 * 1024;
const MAX_ELEMENTS: usize = 256;
const MAX_DEPTH: usize = 8;
const MAX_VALUE: usize = 4096;

const SHAPES: &[&str] = &[
    "g", "path", "circle", "ellipse", "rect", "line", "polyline", "polygon",
];
/// Descriptive elements that are removed with their content.
const DROPPED_ELEMENTS: &[&str] = &["title", "desc", "metadata"];
/// Attributes that carry no drawing information and are removed.
const DROPPED_ATTRS: &[&str] = &["id", "class", "version", "role", "focusable", "data-name"];
const PRESENTATION: &[&str] = &[
    "fill",
    "stroke",
    "stroke-width",
    "stroke-linecap",
    "stroke-linejoin",
    "stroke-miterlimit",
    "stroke-dasharray",
    "stroke-dashoffset",
    "fill-rule",
    "clip-rule",
    "opacity",
    "fill-opacity",
    "stroke-opacity",
    "transform",
];
const GEOMETRY: &[&str] = &[
    "d", "cx", "cy", "r", "rx", "ry", "x", "y", "width", "height", "x1", "y1", "x2", "y2", "points",
];

/// A validated icon: root `viewBox`, root presentation attributes and shapes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Glyph {
    #[serde(rename = "viewBox")]
    pub view_box: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub attrs: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<Element>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Element {
    pub tag: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub attrs: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<Element>,
}

/// Parses and validates icon markup.
pub fn parse(markup: &str) -> Result<Glyph> {
    ensure!(
        markup.len() <= MAX_MARKUP,
        "icon exceeds {} KiB",
        MAX_MARKUP / 1024
    );
    let options = roxmltree::ParsingOptions {
        allow_dtd: false,
        nodes_limit: 4 * MAX_ELEMENTS as u32,
        ..Default::default()
    };
    let doc = roxmltree::Document::parse_with_options(markup, options)
        .map_err(|error| anyhow::anyhow!("icon is not well-formed SVG: {error}"))?;
    let root = doc.root_element();
    ensure!(
        root.tag_name().name() == "svg" && root.tag_name().namespace() == Some(SVG_NS),
        "icon must be an <svg> element in the SVG namespace"
    );

    let mut view_box = None;
    let mut attrs = BTreeMap::new();
    for attr in root.attributes() {
        let name = attr.name();
        if attr.namespace().is_some() || dropped_attr(name) || matches!(name, "width" | "height") {
            continue;
        }
        if name == "viewBox" {
            view_box = Some(parse_view_box(attr.value())?);
        } else if PRESENTATION.contains(&name) {
            attrs.insert(name.to_owned(), check_value(name, attr.value())?);
        } else {
            bail!("attribute {name} is not allowed on <svg>");
        }
    }
    let view_box = view_box.ok_or_else(|| anyhow::anyhow!("icon needs a viewBox"))?;

    let mut count = 0;
    let children = elements(root, 1, &mut count)?;
    ensure!(!children.is_empty(), "icon has no shapes");
    Ok(Glyph {
        view_box,
        attrs,
        children,
    })
}

fn elements(parent: roxmltree::Node, depth: usize, count: &mut usize) -> Result<Vec<Element>> {
    let mut out = Vec::new();
    for node in parent.children().filter(roxmltree::Node::is_element) {
        let tag = node.tag_name();
        if tag.namespace() != Some(SVG_NS) {
            // Editor metadata such as sodipodi:namedview.
            continue;
        }
        let name = tag.name();
        if DROPPED_ELEMENTS.contains(&name) {
            continue;
        }
        ensure!(SHAPES.contains(&name), "<{name}> is not allowed in an icon");
        ensure!(depth <= MAX_DEPTH, "icon nests groups too deeply");
        *count += 1;
        ensure!(
            *count <= MAX_ELEMENTS,
            "icon has more than {MAX_ELEMENTS} elements"
        );

        let mut attrs = BTreeMap::new();
        for attr in node.attributes() {
            let attr_name = attr.name();
            if attr.namespace().is_some() || dropped_attr(attr_name) {
                continue;
            }
            let allowed =
                PRESENTATION.contains(&attr_name) || (name != "g" && GEOMETRY.contains(&attr_name));
            ensure!(allowed, "attribute {attr_name} is not allowed on <{name}>");
            attrs.insert(attr_name.to_owned(), check_value(attr_name, attr.value())?);
        }
        let children = if name == "g" {
            elements(node, depth + 1, count)?
        } else {
            ensure!(
                !node.children().any(|child| child.is_element()
                    && child.tag_name().namespace() == Some(SVG_NS)
                    && !DROPPED_ELEMENTS.contains(&child.tag_name().name())),
                "<{name}> cannot contain elements"
            );
            Vec::new()
        };
        out.push(Element {
            tag: name.to_owned(),
            attrs,
            children,
        });
    }
    Ok(out)
}

fn dropped_attr(name: &str) -> bool {
    DROPPED_ATTRS.contains(&name) || name.starts_with("aria-") || name.starts_with("data-")
}

fn parse_view_box(value: &str) -> Result<String> {
    let parts = numbers(value).ok_or_else(|| anyhow::anyhow!("viewBox must be four numbers"))?;
    ensure!(
        parts.len() == 4
            && parts[2] > 0.0
            && parts[3] > 0.0
            && parts.iter().all(|n| n.abs() <= 100_000.0),
        "viewBox must be four numbers with a positive width and height"
    );
    Ok(parts
        .iter()
        .map(|n| format_number(*n))
        .collect::<Vec<_>>()
        .join(" "))
}

fn format_number(n: f64) -> String {
    let text = format!("{n}");
    if text == "-0" { "0".into() } else { text }
}

/// Validates an attribute value against the grammar of its attribute and
/// returns it trimmed.
fn check_value(name: &str, value: &str) -> Result<String> {
    let value = value.trim();
    ensure!(
        !value.is_empty() && value.len() <= MAX_VALUE,
        "attribute {name} is empty or too long"
    );
    let ok = match name {
        "fill" | "stroke" => is_paint(value),
        "stroke-linecap" => matches!(value, "butt" | "round" | "square"),
        "stroke-linejoin" => matches!(value, "miter" | "round" | "bevel" | "arcs" | "miter-clip"),
        "fill-rule" | "clip-rule" => matches!(value, "nonzero" | "evenodd"),
        "stroke-dasharray" => value == "none" || numbers(value).is_some_and(|n| !n.is_empty()),
        "opacity" | "fill-opacity" | "stroke-opacity" => {
            value.parse::<f64>().is_ok_and(|n| (0.0..=1.0).contains(&n))
        }
        "d" => value
            .bytes()
            .all(|b| b.is_ascii_digit() || b" \t\r\n,.+-eEMmLlHhVvCcSsQqTtAaZz".contains(&b)),
        "points" => numbers(value).is_some_and(|n| n.len() >= 2 && n.len() % 2 == 0),
        "transform" => is_transform(value),
        _ => is_length(value),
    };
    ensure!(ok, "attribute {name} has an unsupported value");
    Ok(value.to_owned())
}

fn is_paint(value: &str) -> bool {
    if matches!(value, "none" | "currentColor") {
        return true;
    }
    value.strip_prefix('#').is_some_and(|hex| {
        matches!(hex.len(), 3 | 4 | 6 | 8) && hex.bytes().all(|b| b.is_ascii_hexdigit())
    })
}

fn is_length(value: &str) -> bool {
    let number = value
        .strip_suffix("px")
        .or_else(|| value.strip_suffix('%'))
        .unwrap_or(value);
    number.parse::<f64>().is_ok_and(f64::is_finite)
        && number
            .bytes()
            .all(|b| b.is_ascii_digit() || b".+-eE".contains(&b))
}

/// Numbers separated by whitespace or commas.
fn numbers(value: &str) -> Option<Vec<f64>> {
    value
        .split(|c: char| c == ',' || c.is_ascii_whitespace())
        .filter(|part| !part.is_empty())
        .map(|part| {
            part.bytes()
                .all(|b| b.is_ascii_digit() || b".+-eE".contains(&b))
                .then(|| part.parse::<f64>().ok().filter(|n| n.is_finite()))
                .flatten()
        })
        .collect()
}

fn is_transform(value: &str) -> bool {
    const FUNCTIONS: &[&str] = &["matrix", "translate", "scale", "rotate", "skewX", "skewY"];
    let mut rest = value.trim();
    if rest.is_empty() {
        return false;
    }
    while !rest.is_empty() {
        let Some(open) = rest.find('(') else {
            return false;
        };
        let Some(close) = rest.find(')') else {
            return false;
        };
        if close < open || !FUNCTIONS.contains(&rest[..open].trim()) {
            return false;
        }
        if numbers(&rest[open + 1..close]).is_none_or(|n| n.is_empty() || n.len() > 6) {
            return false;
        }
        rest = rest[close + 1..].trim_start_matches(|c: char| c == ',' || c.is_ascii_whitespace());
    }
    true
}

impl Glyph {
    /// Canonical markup; [`parse`] returns the same glyph for it.
    pub fn to_svg(&self) -> String {
        let mut out = format!(r#"<svg xmlns="{SVG_NS}" viewBox="{}""#, self.view_box);
        write_attrs(&mut out, &self.attrs);
        out.push('>');
        for child in &self.children {
            child.write(&mut out);
        }
        out.push_str("</svg>");
        out
    }
}

impl Element {
    fn write(&self, out: &mut String) {
        out.push('<');
        out.push_str(&self.tag);
        write_attrs(out, &self.attrs);
        if self.children.is_empty() {
            out.push_str("/>");
        } else {
            out.push('>');
            for child in &self.children {
                child.write(out);
            }
            out.push_str("</");
            out.push_str(&self.tag);
            out.push('>');
        }
    }
}

fn write_attrs(out: &mut String, attrs: &BTreeMap<String, String>) {
    for (name, value) in attrs {
        // Validated values contain no markup characters; escape regardless.
        let value = value
            .replace('&', "&amp;")
            .replace('"', "&quot;")
            .replace('<', "&lt;");
        out.push_str(&format!(r#" {name}="{value}""#));
    }
}

/// `plugin:<name>` names a package icon.
pub const PREFIX: &str = "plugin:";

/// Icon names: kebab-case, at most 32 characters.
pub fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 32
        && name.split('-').all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    const VASH: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64" role="img" aria-label="vash">
  <rect width="64" height="64" rx="14" fill="#100C2A"/>
  <polyline points="16,19 30,45 44,19" fill="none" stroke="#ffffff" stroke-width="7.5"
            stroke-linecap="round" stroke-linejoin="round"/>
  <circle cx="50" cy="45" r="5.5" fill="#FF4B4B"/>
</svg>"##;

    const LUCIDE: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
  <polyline points="4 6 10 17.5 16 6" />
  <circle cx="19.5" cy="17.5" r="1.5" fill="currentColor" />
</svg>"#;

    #[test]
    fn accepts_coloured_logos_and_lucide_glyphs() {
        let vash = parse(VASH).unwrap();
        assert_eq!(vash.view_box, "0 0 64 64");
        assert!(vash.attrs.is_empty(), "role and aria-label are dropped");
        assert_eq!(vash.children.len(), 3);
        assert_eq!(vash.children[2].attrs["fill"], "#FF4B4B");

        let lucide = parse(LUCIDE).unwrap();
        assert_eq!(lucide.attrs["stroke"], "currentColor");
        assert!(!lucide.attrs.contains_key("width"));
    }

    #[test]
    fn canonical_markup_round_trips() {
        for source in [VASH, LUCIDE] {
            let glyph = parse(source).unwrap();
            assert_eq!(parse(&glyph.to_svg()).unwrap(), glyph);
        }
    }

    #[test]
    fn drops_editor_metadata() {
        let glyph = parse(
            r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:sodipodi="http://sodipodi.sourceforge.net/DTD/sodipodi-0.dtd" xmlns:inkscape="http://www.inkscape.org/namespaces/inkscape" viewBox="0 0 10 10" id="root" data-x="1">
              <title>Logo</title><desc>d</desc><metadata/>
              <sodipodi:namedview inkscape:zoom="1"/>
              <g id="layer" inkscape:label="Layer"><path id="p" class="c" d="M0 0L10 10z" transform="translate(1, 2) rotate(45)"/></g>
            </svg>"#,
        )
        .unwrap();
        assert_eq!(glyph.children.len(), 1);
        let group = &glyph.children[0];
        assert!(group.attrs.is_empty());
        assert_eq!(group.children[0].attrs.len(), 2);
    }

    #[test]
    fn rejects_active_or_referencing_content() {
        let cases = [
            (
                r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1 1"><script>alert(1)</script></svg>"#,
                "<script>",
            ),
            (
                r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1 1"><style>*{}</style></svg>"#,
                "<style>",
            ),
            (
                r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1 1"><image href="x.png"/></svg>"#,
                "<image>",
            ),
            (
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1 1"><use href="#a"/></svg>"##,
                "<use>",
            ),
            (
                r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1 1"><foreignObject/></svg>"#,
                "<foreignObject>",
            ),
            (
                r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1 1"><path d="M0 0" onclick="x()"/></svg>"#,
                "onclick",
            ),
            (
                r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1 1"><path d="M0 0" style="fill:red"/></svg>"#,
                "style",
            ),
            (
                r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1 1"><path d="M0 0" fill="url(#g)"/></svg>"#,
                "unsupported value",
            ),
            (
                r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1 1"><path d="M0 0" fill="red;x"/></svg>"#,
                "unsupported value",
            ),
            (
                r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1 1"><path d="javascript:alert(1)"/></svg>"#,
                "unsupported value",
            ),
            (
                r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1 1"><rect width="1" transform="url(x)"/></svg>"#,
                "unsupported value",
            ),
            (
                r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1 1" onload="x()"><rect width="1"/></svg>"#,
                "onload",
            ),
            (
                r#"<svg xmlns="http://www.w3.org/2000/svg"><rect width="1"/></svg>"#,
                "viewBox",
            ),
            (
                r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 0 1"><rect width="1"/></svg>"#,
                "viewBox",
            ),
            (
                r#"<svg viewBox="0 0 1 1"><rect width="1"/></svg>"#,
                "SVG namespace",
            ),
            (
                r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1 1"></svg>"#,
                "no shapes",
            ),
            (
                r#"<!DOCTYPE svg [<!ENTITY a "b">]><svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1 1"><rect width="1"/></svg>"#,
                "well-formed",
            ),
        ];
        for (source, expected) in cases {
            let error = parse(source).unwrap_err().to_string();
            assert!(error.contains(expected), "{source}: {error}");
        }
    }

    #[test]
    fn enforces_size_count_and_depth_limits() {
        let big = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1 1"><path d="M0 0{}"/></svg>"#,
            " L1 1".repeat(2000)
        );
        assert!(parse(&big).unwrap_err().to_string().contains("KiB"));
        let many = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1 1">{}</svg>"#,
            "<rect width=\"1\"/>".repeat(MAX_ELEMENTS + 1)
        );
        assert!(parse(&many).is_err());
        let deep = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1 1">{}<rect width="1"/>{}</svg>"#,
            "<g>".repeat(MAX_DEPTH + 1),
            "</g>".repeat(MAX_DEPTH + 1)
        );
        assert!(parse(&deep).unwrap_err().to_string().contains("deeply"));
    }

    #[test]
    fn icon_names_are_kebab_case() {
        assert!(valid_name("vash"));
        assert!(valid_name("vash-dark-2"));
        for name in ["", "Vash", "a--b", "-a", "a_b", &"a".repeat(33)] {
            assert!(!valid_name(name), "{name}");
        }
    }
}
