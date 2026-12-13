use rmcp::{
    ServiceExt,
    model::CallToolRequestParams,
    transport::{
        StreamableHttpClientTransport, streamable_http_client::StreamableHttpClientTransportConfig,
    },
};

#[tokio::main]
async fn main() {
    let mut args = std::env::args().skip(1);
    let url = args.next().unwrap();
    let expected = args.next().unwrap();
    let transport = StreamableHttpClientTransport::with_client(
        reqwest::Client::new(),
        StreamableHttpClientTransportConfig::with_uri(url)
            .auth_header(std::env::var("FIXTURE_TOKEN").unwrap()),
    );
    let client = ().serve(transport).await.unwrap();
    println!(
        "rmcp {}: {} ({})",
        env!("CARGO_PKG_VERSION"),
        expected,
        client.peer_info().unwrap().protocol_version
    );
    let page = client.list_tools(None).await.unwrap();
    assert!(page.tools.iter().any(|t| t.name == expected));
    let result = client
        .call_tool(CallToolRequestParams::new(expected.clone()))
        .await
        .unwrap();
    // Deliberately omit the required workflow argument to avoid starting a run.
    assert_eq!(result.is_error.unwrap_or(false), expected == "lookup_article");
    client.cancel().await.unwrap();
}
