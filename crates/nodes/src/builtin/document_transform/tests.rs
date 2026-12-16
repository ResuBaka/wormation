use std::sync::atomic::{AtomicUsize, Ordering};

use axum::{Router, response::Html as HttpHtml, routing::get};

use super::render_markdown::{MarkdownToHtml, fragment};
use super::*;
use crate::{
    BuiltinOptions,
    builtin::test_support::{ctx, port},
};

#[tokio::test]
async fn markdown_typed_input_errors_order_and_cancellation() {
    let rows = vec![
        json!({"body":"Hello **world**","other":42}),
        json!({}),
        json!({"body":false}),
        json!({"body":""}),
        json!({"body":"{{ $json.secret }}","secret":"never"}),
    ];
    let config = json!({"markdown":"{{ $json.body }}"});
    assert!(
        MarkdownToHtml
            .execute(ctx(&config, rows.clone()))
            .await
            .is_err()
    );
    let mut context = ctx(&config, rows);
    context.collect_item_errors = true;
    let NodeResult::OutputWithErrors { output, errors } =
        MarkdownToHtml.execute(context).await.unwrap()
    else {
        panic!("expected item errors")
    };
    assert_eq!(errors.len(), 2);
    assert_eq!(
        output[MAIN],
        vec![
            json!({"html":"<p>Hello <strong>world</strong></p>\n"}),
            json!({"html":""}),
            json!({"html":"<p>{{ $json.secret }}</p>\n"})
        ]
    );
    let context = ctx(&config, vec![json!({"body":"valid"})]);
    context.cancellation.cancel();
    assert!(MarkdownToHtml.execute(context).await.is_err());
    let config = json!({"markdown":"{{ parseJson($json.body) }}"});
    let Err(error) = MarkdownToHtml
        .execute(ctx(&config, vec![json!({"body":"private"})]))
        .await
    else {
        panic!("expected expression failure")
    };
    assert!(!error.to_string().contains("private"));
}

#[test]
fn markdown_extensions_and_inert_links() {
    let html=fragment("# Café\n\n- ~~one~~\n- two\n\nx\ny  \nz\n\n| A | B |\n|---|---|\n| 1 | 2 |\n\n```\n<&\n```\n\n**unfinished").unwrap();
    for token in [
        "<h1>Café</h1>",
        "<ul>",
        "<del>one</del>",
        "x\ny<br />\nz",
        "<table>",
        "&lt;&amp;",
        "**unfinished",
    ] {
        assert!(html.contains(token), "{html}");
    }
    let html=fragment("<script>alert(1)</script>\n\ninline <b>raw</b> [label](javascript&#58;ignored) ![alt](data:text/html,test) [bad](//host/path) [hidden](https://name:password@host/) [ok](https://example.test/) [part](#section) ![pic](../img.png)").unwrap();
    for token in [
        "<script>",
        "<b>",
        "javascript",
        "data:",
        "//host",
        "password",
    ] {
        assert!(!html.contains(token), "{html}");
    }
    for token in [
        "&lt;script",
        "&lt;b",
        "label",
        "alt",
        "href=\"https://example.test/\"",
        "href=\"#section\"",
        "src=\"../img.png\"",
    ] {
        assert!(html.contains(token), "{html}");
    }
}

#[tokio::test]
async fn markdown_enforces_document_and_serialized_batch_limits() {
    let max = parsers::MAX_TEXT_BYTES;
    assert_eq!(fragment(&" ".repeat(max)).unwrap(), "");
    assert!(fragment(&" ".repeat(max + 1)).is_err());
    assert_eq!(fragment(&"a".repeat(max - 8)).unwrap().len(), max);
    assert!(fragment(&"a".repeat(max - 7)).is_err());
    assert!(fragment(&"> ".repeat(64)).is_ok());
    assert_eq!(
        fragment(&"> ".repeat(65)).unwrap_err(),
        parsers::DEPTH_ERROR
    );
    assert!(fragment(&"---\n".repeat(50_000)).is_ok());
    assert_eq!(
        fragment(&"---\n".repeat(50_001)).unwrap_err(),
        parsers::ENTRY_ERROR
    );
    let config = json!({"markdown":"\"".repeat(950_000)});
    let mut context = ctx(&config, vec![json!({}); 9]);
    context.collect_item_errors = true;
    let Err(error) = MarkdownToHtml.execute(context).await else {
        panic!("expected serialized batch limit")
    };
    assert!(error.to_string().contains("16 MiB"));
}

#[tokio::test]
async fn newsletter_fixture_extracts_text_markup_links_and_markdown() {
    let markup = r#"<!doctype html>
      <base href="https://unused.test/">
      <main>
        <article class="newsletter">
          <h1>Käse &amp; Kaffee</h1>
          <p>Frische <strong>Neuigkeiten</strong> aus Köln.</p>
          <a class="read" href="../artikel/neu?edition=2&amp;lang=de" onclick="ignored()">Weiterlesen</a>
          <a class="read" href="javascript:ignored()">Unsicher</a>
          <img alt="Ausgabe" src="/tracking.png">
          <script>fetch('/tracking.png');</script>
        </article>
        <article class="newsletter"><h1>Nächste Ausgabe</h1></article>
      </main>"#;
    let hits = Arc::new(AtomicUsize::new(0));
    let app = Router::new()
        .route(
            "/feeds/weekly",
            get(move || async move { HttpHtml(markup) }),
        )
        .route(
            "/tracking.png",
            get({
                let hits = hits.clone();
                move || async move { hits.fetch_add(1, Ordering::SeqCst).to_string() }
            }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let url = format!("{base}/feeds/weekly");
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

    let registry = Registry::with_builtins(&BuiltinOptions::default());
    let invoke = async |kind: &str, config: Value, input: Value| {
        let node = registry.get(kind).unwrap();
        let result = node.execute(ctx(&config, vec![input])).await.unwrap();
        port(result, MAIN).remove(0)
    };
    let response = invoke(
        "core.http",
        json!({"url": url, "responseFormat": "text"}),
        json!({}),
    )
    .await;
    let output = invoke(
        "core.extractHtml",
        json!({"selector": "main > article.newsletter h1", "sourceUrl": url}),
        response.clone(),
    )
    .await;
    assert_eq!(
        output["matches"],
        json!(["Käse & Kaffee", "Nächste Ausgabe"])
    );
    assert_eq!(output["sourceUrl"], url);

    let output = invoke(
        "core.extractHtml",
        json!({
            "selector": "article.newsletter:first-of-type a.read[href]",
            "resultType": "attribute", "attribute": "href", "sourceUrl": url,
        }),
        response.clone(),
    )
    .await;
    let article_url = format!("{base}/artikel/neu?edition=2&lang=de");
    assert_eq!(output["matches"], json!([article_url, null]));
    let output = invoke(
        "core.extractHtml",
        json!({"selector": "main > article:first-of-type", "resultType": "html", "sourceUrl": url}),
        response,
    )
    .await;
    let matched = output["matches"][0].as_str().unwrap();
    assert!(matched.starts_with("<article class=\"newsletter\">"));
    assert!(matched.contains("<strong>Neuigkeiten</strong>"));
    assert!(matched.contains("../artikel/neu"));
    let output = invoke(
        "core.htmlToMarkdown",
        json!({"html": "{{ $json.matches[0] }}", "sourceUrl": "{{ $json.sourceUrl }}"}),
        output,
    )
    .await;
    assert_eq!(output["sourceUrl"], url);
    let markdown = output["markdown"].as_str().unwrap();
    assert!(markdown.contains(r"Käse \& Kaffee"), "{markdown}");
    assert!(markdown.contains("**Neuigkeiten**"), "{markdown}");
    assert!(
        markdown.contains(&format!(
            "[Weiterlesen]({})",
            article_url.replace('&', r"\&")
        )),
        "{markdown}"
    );
    assert!(
        markdown.contains(&format!("![Ausgabe]({base}/tracking.png)")),
        "{markdown}"
    );
    for rejected in ["fetch(", "onclick", "javascript:", "unused.test"] {
        assert!(!markdown.contains(rejected), "{markdown}");
    }
    assert_eq!(hits.load(Ordering::SeqCst), 0);
    server.abort();
}

#[tokio::test]
async fn rejects_invalid_selectors_and_bounds_markup_depth_and_matches() {
    let node = HtmlTransform::Extract;
    assert!(
        node.check_config(&json!({"selector": "p["}))
            .unwrap_err()
            .contains("invalid CSS selector")
    );
    assert!(
        node.check_config(&json!({"selector":"p", "resultType": "attribute"}))
            .unwrap_err()
            .contains("attribute")
    );
    let cases = [
        ("<div>".repeat(100), "64 levels of nesting"),
        ("<p>x</p>".repeat(1_001), "more than 1,000"),
    ];
    let config = json!({"selector": "p"});
    let mut context = ctx(
        &config,
        cases
            .iter()
            .map(|(html, _)| json!({"body": html}))
            .collect(),
    );
    context.collect_item_errors = true;
    let NodeResult::OutputWithErrors { output, errors } = node.execute(context).await.unwrap()
    else {
        panic!("expected item-specific transform errors");
    };
    assert!(output[MAIN].is_empty());
    assert_eq!(errors.len(), cases.len());
    for (error, (_, expected)) in errors.iter().zip(cases) {
        assert!(error.error.contains(expected), "{}", error.error);
    }
}
