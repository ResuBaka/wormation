use std::fmt::Write as _;

use html5ever::{
    QualName,
    serialize::{HtmlSerializer, SerializeOpts, Serializer},
};
use serde_json::Value;

use super::{Output, ParseResult, SHAPE_ERROR, SIZE_ERROR, array, string};

const XML_NS: &str = "http://www.w3.org/XML/1998/namespace";
const HTML_NS: &str = "http://www.w3.org/1999/xhtml";

pub(super) fn write_html(value: &Value, output: &mut Output) -> ParseResult<()> {
    let mut serializer = HtmlSerializer::new(output, SerializeOpts::default());
    for node in array(value, "children")? {
        if html_node(node, &mut serializer)? {
            break;
        }
    }
    Ok(())
}

// A plaintext element consumes the rest of the source. When encountered, do not
// write any closing tags after its text; those would become part of the text.
fn html_node(value: &Value, out: &mut HtmlSerializer<&mut Output>) -> ParseResult<bool> {
    match string(value, "type")? {
        "text" => out
            .write_text(string(value, "value")?)
            .map_err(|_| SIZE_ERROR)?,
        "element" => {
            let name = string(value, "name")?;
            let ns = namespace(value)?;
            validate_name(name, false)?;
            if !matches!(
                ns,
                Some(HTML_NS | "http://www.w3.org/2000/svg" | "http://www.w3.org/1998/Math/MathML")
            ) {
                return Err(SHAPE_ERROR.into());
            }
            let qualified = QualName::new(None, ns.unwrap_or_default().into(), name.into());
            let attributes = array(value, "attributes")?
                .iter()
                .map(html_attribute)
                .collect::<ParseResult<Vec<_>>>()?;
            let children = array(value, "children")?;
            out.start_elem(
                qualified.clone(),
                attributes.iter().map(|(name, value)| (name, *value)),
            )
            .map_err(|_| SIZE_ERROR)?;
            if ns == Some(HTML_NS)
                && matches!(name, "pre" | "listing" | "textarea")
                && children
                    .first()
                    .and_then(|child| child["value"].as_str())
                    .is_some_and(|text| text.starts_with('\n'))
            {
                // HTML drops one leading newline in these elements.
                out.write_text("\n").map_err(|_| SIZE_ERROR)?;
            }
            for (index, child) in children.iter().enumerate() {
                if adjacent_text(children, index) {
                    out.write_comment("").map_err(|_| SIZE_ERROR)?;
                }
                if html_node(child, out)? {
                    return Ok(true);
                }
            }
            if ns == Some(HTML_NS) && name == "plaintext" {
                return Ok(true);
            }
            out.end_elem(qualified).map_err(|_| SIZE_ERROR)?;
        }
        _ => return Err(SHAPE_ERROR.into()),
    }
    Ok(false)
}

fn html_attribute(value: &Value) -> ParseResult<(QualName, &str)> {
    let name = string(value, "name")?;
    validate_name(name, false)?;
    let ns = namespace(value)?;
    if !matches!(
        ns,
        None | Some(XML_NS | "http://www.w3.org/2000/xmlns/" | "http://www.w3.org/1999/xlink")
    ) {
        return Err(SHAPE_ERROR.into());
    }
    Ok((
        QualName::new(None, ns.unwrap_or_default().into(), name.into()),
        string(value, "value")?,
    ))
}

pub(super) fn write_xml_tree(value: &Value, output: &mut Output) -> ParseResult<()> {
    if string(value, "type")? != "element" {
        return Err(SHAPE_ERROR.into());
    }
    xml_node(value, None, output)
}

fn xml_node(value: &Value, default_ns: Option<&str>, out: &mut Output) -> ParseResult<()> {
    match string(value, "type")? {
        "text" => escape_xml(string(value, "value")?, false, out),
        "element" => {
            let name = XmlName {
                local: string(value, "name")?,
                namespace: namespace(value)?,
            };
            let child_ns = name.start_element(default_ns, out)?;
            for (index, attr) in array(value, "attributes")?.iter().enumerate() {
                XmlName {
                    local: string(attr, "name")?,
                    namespace: namespace(attr)?,
                }
                .write_attribute(index, string(attr, "value")?, out)?;
            }
            out.push(">")?;
            let children = array(value, "children")?;
            for (index, child) in children.iter().enumerate() {
                if adjacent_text(children, index) {
                    out.push("<!---->")?;
                }
                xml_node(child, child_ns, out)?;
            }
            name.end_element(out)
        }
        _ => Err(SHAPE_ERROR.into()),
    }
}

// Parsing omits comments, but they still separate neighboring text nodes.
fn adjacent_text(children: &[Value], index: usize) -> bool {
    index > 0 && children[index - 1]["type"] == "text" && children[index]["type"] == "text"
}

pub(super) fn write_xml_values(
    value: &Value,
    legacy: bool,
    output: &mut Output,
) -> ParseResult<()> {
    let root = value
        .as_object()
        .filter(|fields| fields.len() == 1)
        .ok_or(SHAPE_ERROR)?;
    let (key, value) = root.iter().next().expect("single root");
    xml_value(key, value, None, legacy, output)
}

fn xml_value(
    key: &str,
    value: &Value,
    default_ns: Option<&str>,
    legacy: bool,
    out: &mut Output,
) -> ParseResult<()> {
    let name = XmlName::from_key(key)?;
    let child_ns = if legacy {
        name.start_element(default_ns, out)?
    } else {
        validate_qname(key)?;
        out.push("<")?;
        out.push(key)?;
        None
    };
    match value {
        Value::String(text) => {
            out.push(">")?;
            escape_xml(text, false, out)?;
        }
        Value::Object(fields) => {
            let attrs = fields
                .get("@attributes")
                .map(|value| {
                    value
                        .as_object()
                        .filter(|attrs| !attrs.is_empty())
                        .ok_or(SHAPE_ERROR)
                })
                .transpose()?;
            if let Some(attrs) = attrs {
                for (index, (key, value)) in attrs.iter().enumerate() {
                    let value = value.as_str().ok_or(SHAPE_ERROR)?;
                    if legacy {
                        XmlName::from_key(key)?.write_attribute(index, value, out)?;
                    } else {
                        write_lexical_attribute(key, value, out)?;
                    }
                }
            }
            let is_declaration = |key: &str, value: &Value| {
                !legacy
                    && (key == "xmlns" || key.starts_with("xmlns:"))
                    && value.is_string()
                    && !attrs.is_some_and(|attrs| attrs.contains_key(key))
            };
            for (key, value) in fields {
                if is_declaration(key, value) {
                    write_lexical_attribute(key, value.as_str().ok_or(SHAPE_ERROR)?, out)?;
                }
            }
            out.push(">")?;
            if let Some(text) = fields.get("#text") {
                escape_xml(text.as_str().ok_or(SHAPE_ERROR)?, false, out)?;
            }
            for (key, value) in fields {
                if matches!(key.as_str(), "@attributes" | "#text") || is_declaration(key, value) {
                    continue;
                }
                match value {
                    Value::Array(values) => {
                        for value in values {
                            xml_value(key, value, child_ns, legacy, out)?;
                        }
                    }
                    value => xml_value(key, value, child_ns, legacy, out)?,
                }
            }
        }
        _ => return Err(SHAPE_ERROR.into()),
    }
    name.end_element(out)
}

fn validate_qname(name: &str) -> ParseResult<()> {
    if let Some((prefix, local)) = name.split_once(':') {
        validate_name(prefix, true)?;
        validate_name(local, true)
    } else {
        validate_name(name, true)
    }
}

fn write_lexical_attribute(name: &str, value: &str, out: &mut Output) -> ParseResult<()> {
    validate_qname(name)?;
    out.push(" ")?;
    write_attribute_value(name, value, out)
}

fn write_attribute_value(name: &str, value: &str, out: &mut Output) -> ParseResult<()> {
    out.push(name)?;
    out.push("=\"")?;
    escape_xml(value, true, out)?;
    out.push("\"")
}

#[derive(Clone, Copy)]
struct XmlName<'a> {
    local: &'a str,
    namespace: Option<&'a str>,
}

impl<'a> XmlName<'a> {
    fn from_key(key: &'a str) -> ParseResult<Self> {
        if let Some(expanded) = key.strip_prefix('{') {
            let (namespace, local) = expanded.rsplit_once('}').ok_or(SHAPE_ERROR)?;
            Ok(Self {
                local,
                namespace: Some(namespace),
            })
        } else {
            Ok(Self {
                local: key,
                namespace: None,
            })
        }
    }

    fn start_element<'b>(
        self,
        default_ns: Option<&'b str>,
        out: &mut Output,
    ) -> ParseResult<Option<&'b str>>
    where
        'a: 'b,
    {
        validate_name(self.local, true)?;
        out.push("<")?;
        if self.namespace == Some(XML_NS) {
            out.push("xml:")?;
        }
        out.push(self.local)?;
        if self.namespace == Some(XML_NS) {
            return Ok(default_ns);
        }
        if self.namespace != default_ns {
            out.push(" xmlns=\"")?;
            escape_xml(self.namespace.unwrap_or_default(), true, out)?;
            out.push("\"")?;
        }
        Ok(self.namespace)
    }

    fn end_element(self, out: &mut Output) -> ParseResult<()> {
        out.push("</")?;
        if self.namespace == Some(XML_NS) {
            out.push("xml:")?;
        }
        out.push(self.local)?;
        out.push(">")
    }

    fn write_attribute(self, index: usize, value: &str, out: &mut Output) -> ParseResult<()> {
        validate_name(self.local, true)?;
        out.push(" ")?;
        match self.namespace {
            Some(XML_NS) => out.push("xml:")?,
            Some(ns) => {
                write!(out, "xmlns:a{index}=\"").map_err(|_| SIZE_ERROR)?;
                escape_xml(ns, true, out)?;
                write!(out, "\" a{index}:").map_err(|_| SIZE_ERROR)?;
            }
            None => {}
        }
        write_attribute_value(self.local, value, out)
    }
}

fn namespace(value: &Value) -> ParseResult<Option<&str>> {
    match value.get("namespace") {
        Some(Value::Null) => Ok(None),
        Some(Value::String(ns)) if !ns.is_empty() => Ok(Some(ns)),
        _ => Err(SHAPE_ERROR.into()),
    }
}

fn validate_name(name: &str, xml: bool) -> ParseResult<()> {
    if name.is_empty()
        || name.contains(|ch: char| {
            ch.is_ascii_whitespace()
                || matches!(ch, '\0' | '<' | '>' | '/' | '=' | '"' | '\'')
                || (xml && ch == ':')
        })
    {
        return Err("invalid markup name".into());
    }
    Ok(())
}

fn escape_xml(text: &str, attribute: bool, out: &mut Output) -> ParseResult<()> {
    let mut start = 0;
    for (index, byte) in text.bytes().enumerate() {
        let replacement = match byte {
            b'&' => "&amp;",
            b'<' => "&lt;",
            b'>' => "&gt;",
            b'"' if attribute => "&quot;",
            b'\t' if attribute => "&#9;",
            b'\n' if attribute => "&#10;",
            b'\r' => "&#13;",
            _ => continue,
        };
        out.push(&text[start..index])?;
        out.push(replacement)?;
        start = index + 1;
    }
    out.push(&text[start..])
}
