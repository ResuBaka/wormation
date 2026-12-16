use super::*;
use pulldown_cmark::{Event, Options, Parser, Tag, html};
use std::fmt;

pub(super) struct MarkdownToHtml;
const DEFAULT: &str = "{{ $json.markdown }}";

#[derive(Default)]
struct Fragment(String);

impl fmt::Write for Fragment {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        if self.0.len() + text.len() > parsers::MAX_TEXT_BYTES {
            return Err(fmt::Error);
        }
        self.0.push_str(text);
        Ok(())
    }
}

fn allowed(destination: &str) -> bool {
    let dest = destination.trim();
    if dest.starts_with("//") || dest.contains('\\') || dest.chars().any(char::is_control) {
        return false;
    }
    match Url::parse(dest) {
        Ok(url) => {
            matches!(url.scheme(), "http" | "https")
                && url.username().is_empty()
                && url.password().is_none()
        }
        Err(ParseError::RelativeUrlWithoutBase) => true,
        Err(_) => false,
    }
}

pub(super) fn fragment(text: &str) -> Result<String, String> {
    parsers::check_text_size(text)?;
    let parser = Parser::new_ext(text, Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH);
    let mut output = Fragment::default();
    let mut entries = 0;
    let mut blocked = Vec::new();
    let mut failure = None;
    let filtered = parser.map_while(|event| {
        if !matches!(event, Event::End(_)) {
            entries += 1;
            if entries > parsers::MAX_ENTRIES {
                failure = Some(parsers::ENTRY_ERROR);
                return None;
            }
        }
        // Remove both ends of a blocked link/image but keep its children.
        let suppress = match &event {
            Event::Start(tag) => {
                if blocked.len() == parsers::MAX_DEPTH {
                    failure = Some(parsers::DEPTH_ERROR);
                    return None;
                }
                let hide = matches!(tag, Tag::Link { dest_url, .. } | Tag::Image { dest_url, .. } if !allowed(dest_url));
                blocked.push(hide);
                hide
            }
            Event::End(_) => blocked.pop().unwrap_or_default(),
            _ => false,
        };
        Some(match event {
            _ if suppress => Event::Text("".into()),
            Event::Html(raw) | Event::InlineHtml(raw) => Event::Text(raw),
            other => other,
        })
    }).fuse();
    html::write_html_fmt(&mut output, filtered).map_err(|_| "rendered HTML exceeds 1 MiB")?;
    if let Some(reason) = failure {
        return Err(reason.into());
    }
    Ok(output.0)
}

#[async_trait]
impl Node for MarkdownToHtml {
    fn descriptor(&self) -> NodeDescriptor {
        descriptor(
            "core.markdownToHtml",
            "Markdown to HTML",
            "Data",
            "Render Markdown as an HTML fragment with tables and strikethrough. Raw HTML is escaped.",
            "file-code-2",
            schema::form(vec![json!({
                "name":"markdown","label":"Markdown","type":"text","default":DEFAULT,
                "expression":true,"runtimeExpression":false
            })]),
        )
    }

    async fn execute(&self, mut ctx: NodeContext<'_>) -> Result<NodeResult, NodeError> {
        let items = ctx.take_main();
        let scope = ctx.scope();
        let mut sources = ctx.output_sources();
        let mut output = Vec::new();
        let mut errors = Vec::new();
        let mut bytes = 2;
        if ctx.cancellation.is_cancelled() {
            return Err(NodeError::Execution("Markdown rendering cancelled".into()));
        }
        for (index, item) in items.iter().enumerate() {
            let transform = async {
                let permit = parsers::PARSE_SLOTS
                    .acquire()
                    .await
                    .expect("parse semaphore is never closed");
                let template = match ctx.config.get("markdown") {
                    None => DEFAULT,
                    Some(value) => value.as_str().ok_or("expected Markdown text")?,
                };
                // Read the default field directly so a full 1 MiB string fits
                // without the expression evaluator's JSON wrapper overhead.
                let evaluated;
                let text = if template == DEFAULT {
                    item.get("markdown").and_then(Value::as_str)
                } else if is_template(template) {
                    evaluated = render(template, &scope.item(item, &items, index))
                        .map_err(|_| "Markdown expression failed")?;
                    evaluated.as_str()
                } else {
                    Some(template)
                }
                .ok_or("expected Markdown text")?;
                parsers::check_text_size(text)?;
                let text = text.to_owned();
                tokio::task::spawn_blocking(move || {
                    let _permit = permit;
                    fragment(&text)
                })
                .await
                .map_err(|_| "Markdown rendering failed")?
            };
            let result = tokio::select! {
                biased;
                _ = ctx.cancellation.cancelled() => return Err(NodeError::Execution("Markdown rendering cancelled".into())),
                result = transform => result,
            };
            match result {
                Err(reason) => ctx.item_error(&mut errors, index, item, reason)?,
                Ok(html) => {
                    let row = json!({"html":html});
                    bytes += parsers::serialized_size(&row)
                        .map_err(|_| NodeError::Execution("could not encode HTML".into()))?
                        + usize::from(!output.is_empty());
                    if bytes > parsers::MAX_OUTPUT_BYTES {
                        return Err(NodeError::Execution(
                            "Markdown output exceeds 16 MiB".into(),
                        ));
                    }
                    sources.record(MAIN, (0, index), None);
                    output.push(row);
                }
            }
        }
        ctx.record_sources(sources);
        Ok(NodeResult::with_errors(
            PortItems::from([(MAIN.into(), output)]),
            errors,
        ))
    }
}
