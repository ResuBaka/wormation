use std::{
    borrow::Cow,
    collections::{HashMap, HashSet},
};

use quick_xml::{Reader, events::Event};
use roxmltree::{Document, Node, NodeType, ParsingOptions};
use serde_json::{Map, Value, map::Entry};

use super::{Entries, MAX_ENTRIES, MarkupBudget, ParseResult, check_depth};

pub(super) fn parse_values(text: &str) -> ParseResult {
    parse(text, |root, budget| {
        let tag = root.tag_name();
        let key = value_key(tag.namespace(), tag.name(), budget)?;
        let value = element_value(root, budget)?;
        Ok(Value::Object(local_keys(
            Map::from_iter([(key, value)]),
            budget,
        )?))
    })
}

pub(super) fn parse_tree(text: &str) -> ParseResult {
    parse(text, element_tree)
}

fn parse(
    text: &str,
    convert: impl FnOnce(Node<'_, '_>, &mut MarkupBudget) -> ParseResult,
) -> ParseResult {
    preflight(text)?;
    // roxmltree requires a space immediately after `<?xml`, where XML
    // permits any XML whitespace. The event reader handles that spelling.
    let input = match text.as_bytes().get(5) {
        Some(b'\n' | b'\r' | b'\t') if text.starts_with("<?xml") => {
            let mut input = text.to_owned();
            input.replace_range(5..6, " ");
            Cow::Owned(input)
        }
        _ => Cow::Borrowed(text),
    };
    let document = Document::parse_with_options(
        &input,
        ParsingOptions {
            allow_dtd: false,
            nodes_limit: MAX_ENTRIES as u32 + 1,
            ..Default::default()
        },
    )
    .map_err(|error| {
        let pos = error.pos();
        format!(
            "invalid XML document at line {}, column {}",
            pos.row, pos.col
        )
    })?;
    convert(document.root_element(), &mut MarkupBudget::default())
}

// Bound depth and attributes before the namespace-aware parser builds its tree.
// The second parser checks XML syntax and namespaces, including attribute values.
fn preflight(text: &str) -> ParseResult<()> {
    let mut input = Reader::from_str(text);
    let mut entries = Entries::default();
    let mut depth = 0;
    loop {
        let offset = input.buffer_position();
        let event = input
            .read_event()
            .map_err(|_| format!("invalid XML syntax at byte {}", input.error_position()))?;
        let at = |reason| format!("{reason} at byte {offset}");
        let nested = matches!(event, Event::Start(_));
        match event {
            Event::Start(tag) | Event::Empty(tag) => {
                check_depth(depth + 1).map_err(at)?;
                entries.add(1).map_err(at)?;
                for attribute in tag.attributes() {
                    attribute.map_err(|_| at("invalid XML attribute"))?;
                    entries.add(1).map_err(at)?;
                }
                depth += usize::from(nested);
            }
            Event::End(_) => depth = depth.saturating_sub(1),
            Event::DocType(_) => return Err(at("DOCTYPE is not supported")),
            Event::Decl(decl) => {
                if offset != 0 || !decl.version().is_ok_and(|value| value.as_ref() == b"1.0") {
                    return Err(at(
                        "expected an XML 1.0 declaration at the start of the document",
                    ));
                }
                if let Some(encoding) = decl.encoding()
                    && !encoding.is_ok_and(|value| value.eq_ignore_ascii_case(b"utf-8"))
                {
                    return Err(at("XML encoding must be UTF-8"));
                }
                if let Some(standalone) = decl.standalone()
                    && !standalone.is_ok_and(|value| matches!(value.as_ref(), b"yes" | b"no"))
                {
                    return Err(at("invalid standalone declaration"));
                }
            }
            Event::Text(_)
            | Event::CData(_)
            | Event::GeneralRef(_)
            | Event::Comment(_)
            | Event::PI(_) => {
                entries.add(1).map_err(at)?;
            }
            Event::Eof => return Ok(()),
        }
    }
}

fn element_value(node: Node<'_, '_>, budget: &mut MarkupBudget) -> ParseResult {
    let mut fields = Map::new();
    let mut text = String::new();
    for child in node.children() {
        match child.node_type() {
            NodeType::Element => {
                let tag = child.tag_name();
                let key = value_key(tag.namespace(), tag.name(), budget)?;
                let value = element_value(child, budget)?;
                match fields.entry(key) {
                    Entry::Vacant(entry) => {
                        entry.insert(value);
                    }
                    Entry::Occupied(mut entry) => {
                        let previous = entry.get_mut();
                        match previous {
                            Value::Array(values) => values.push(value),
                            _ => *previous = Value::Array(vec![previous.take(), value]),
                        }
                    }
                }
            }
            NodeType::Text => {
                let value = child.text().unwrap_or_default();
                budget.charge(value.len())?;
                text.push_str(value);
            }
            _ => {}
        }
    }

    let has_elements = !fields.is_empty();
    let attributes = node.attributes();
    if attributes.len() > 0 {
        let attributes = attributes
            .map(|attribute| {
                budget.charge(attribute.value().len())?;
                let key = value_key(attribute.namespace(), attribute.name(), budget)?;
                Ok((key, Value::from(attribute.value())))
            })
            .collect::<ParseResult<Map<_, _>>>()?;
        fields.insert(
            "@attributes".into(),
            Value::Object(local_keys(attributes, budget)?),
        );
    }
    if fields.is_empty() {
        return Ok(Value::String(text));
    }
    let indentation = has_elements && text.trim_matches([' ', '\t', '\r', '\n']).is_empty();
    if !text.is_empty() && !indentation {
        fields.insert("#text".into(), Value::String(text));
    }
    Ok(Value::Object(local_keys(fields, budget)?))
}

// Values name elements and attributes by their local name. When the children
// or the attributes of one element share a local name across namespaces, those
// keys keep the namespace URI in braces, so that distinct names never merge.
fn local_keys(
    fields: Map<String, Value>,
    budget: &mut MarkupBudget,
) -> ParseResult<Map<String, Value>> {
    if !fields.keys().any(|key| key.starts_with('{')) {
        return Ok(fields);
    }
    let mut namespaces = HashMap::<&str, usize>::new();
    for key in fields.keys() {
        *namespaces.entry(local_name(key)).or_default() += 1;
    }
    let shared = namespaces
        .into_iter()
        .filter(|(_, count)| *count > 1)
        .map(|(name, _)| name.to_owned())
        .collect::<HashSet<String>>();
    let mut keyed = Map::with_capacity(fields.len());
    for (key, value) in fields {
        let local = local_name(&key);
        let namespace = &key[..key.len() - local.len()];
        if namespace.is_empty() || shared.contains(local) {
            budget.charge(namespace.len())?;
            keyed.insert(key, value);
        } else {
            keyed.insert(local.to_owned(), value);
        }
    }
    Ok(keyed)
}

fn local_name(key: &str) -> &str {
    key.strip_prefix('{')
        .and_then(|key| key.rsplit_once('}'))
        .map_or(key, |(_, local)| local)
}

fn value_key(
    namespace: Option<&str>,
    local: &str,
    budget: &mut MarkupBudget,
) -> ParseResult<String> {
    // Only keys that keep their namespace are charged for it later.
    budget.charge(local.len())?;
    Ok(match namespace {
        Some(namespace) => format!("{{{namespace}}}{local}"),
        None => local.to_owned(),
    })
}

fn element_tree(node: Node<'_, '_>, budget: &mut MarkupBudget) -> ParseResult {
    let attributes = node
        .attributes()
        .map(|attribute| {
            budget.attribute(attribute.name(), attribute.namespace(), attribute.value())
        })
        .collect::<ParseResult<_>>()?;
    let children = node
        .children()
        .filter_map(|child| match child.node_type() {
            NodeType::Element => Some(element_tree(child, budget)),
            NodeType::Text => child.text().map(|text| budget.text(text)),
            _ => None,
        })
        .collect::<ParseResult<_>>()?;
    budget.element(
        node.tag_name().name(),
        node.tag_name().namespace(),
        attributes,
        children,
    )
}
