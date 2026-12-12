use std::sync::Arc;

use async_trait::async_trait;
use reqwest::{RequestBuilder, StatusCode, Url};
use serde::Deserialize;
use serde_json::{Value, json};
use wormation_credentials::Resolved;
use wormation_expr::{Scope, render, render_bounded_value, value_size};
use wormation_nodes::{
    CredentialField, HttpOptions, MAIN, Node, NodeContext, NodeDescriptor, NodeError, NodeResult,
    PortItems, Registry,
};

use crate::{
    TIMEOUT,
    fixed_http::{Client, fixed_url},
};

#[cfg(test)]
mod tests;

const KIND: &str = "integration.nocoDb";
const BASE: &str = "https://app.nocodb.com";
const MAX_REPLY: usize = 512 * 1024;
const MAX_OUTPUT: usize = 2 * 1024 * 1024;
const MAX_DATA: usize = 64 * 1024;
const MAX_PAGE: usize = 10_000;
const MAX_PAGES: usize = 10;

pub(super) fn register(registry: &mut Registry, network: &HttpOptions) {
    registry.register(Arc::new(NocoDb(Client::new(network))));
}

struct NocoDb(Client);

#[derive(Clone, Copy, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Operation {
    #[default]
    List,
    Get,
    Create,
    Update,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Fields {
    operation: Operation,
    base_url: Option<String>,
    base_id: String,
    table_id: String,
    record_id: Option<String>,
    field_names: String,
    record_fields: Value,
    filter_field: String,
    filter_operator: Option<String>,
    filter_value: Option<String>,
    page: Option<usize>,
    page_size: Option<usize>,
    max_pages: Option<usize>,
}

struct Config {
    endpoint: Url,
    fields: Fields,
}

fn target_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

fn filter_text(text: &str) -> bool {
    text.len() <= 2048
        && !text
            .chars()
            .any(|ch| ch.is_control() || matches!(ch, '"' | '\\'))
}

impl Config {
    fn parse(config: &Value) -> Result<Self, String> {
        let fields = Fields::deserialize(config).map_err(|_| "invalid NocoDB configuration")?;
        if !target_id(fields.base_id.trim()) || !target_id(fields.table_id.trim()) {
            return Err("enter the fixed NocoDB base and table IDs".into());
        }
        let mut endpoint = fixed_url(fields.base_url.as_deref().unwrap_or(BASE))?;
        endpoint
            .path_segments_mut()
            .expect("fixed HTTP URL supports paths")
            .pop_if_empty()
            .extend([
                "api",
                "v3",
                "data",
                fields.base_id.trim(),
                fields.table_id.trim(),
                "records",
            ]);
        match fields.operation {
            Operation::List => {
                if !(1..=MAX_PAGE).contains(&fields.page.unwrap_or(1))
                    || !(1..=100).contains(&fields.page_size.unwrap_or(25))
                    || !(1..=MAX_PAGES).contains(&fields.max_pages.unwrap_or(1))
                {
                    return Err("use page 1–10000, 1–100 records per page, and 1–10 pages".into());
                }
                if fields.filter_field.len() > 128
                    || !filter_text(&fields.filter_field)
                    || fields.filter_field.contains("{{")
                {
                    return Err("enter a fixed filter field without double quotes, backslashes, or control characters".into());
                }
                if !matches!(
                    fields.filter_operator.as_deref().unwrap_or("eq"),
                    "eq" | "neq" | "gt" | "ge" | "lt" | "le"
                ) {
                    return Err("select a supported NocoDB filter comparison".into());
                }
            }
            Operation::Create | Operation::Update => {
                if fields.field_names.trim().is_empty()
                    || fields.field_names.len() > 4096
                    || fields.field_names.split(',').count() > 32
                    || fields
                        .field_names
                        .split(',')
                        .any(|name| name.trim().is_empty() || name.contains("{{"))
                {
                    return Err("list 1–32 fixed writable field names separated by commas".into());
                }
            }
            Operation::Get => {}
        }
        Ok(Self { endpoint, fields })
    }

    fn record_id(&self, scope: &Scope<'_>) -> Result<Value, String> {
        let id = render(
            self.fields.record_id.as_deref().unwrap_or("{{ $json.id }}"),
            scope,
        )
        .map_err(|error| error.to_string())?;
        match &id {
            Value::String(value)
                if !value.trim().is_empty()
                    && value.len() <= 512
                    && !matches!(value.as_str(), "." | "..")
                    && !value
                        .chars()
                        .any(|ch| ch.is_control() || matches!(ch, '/' | '\\' | '%')) =>
            {
                Ok(id)
            }
            Value::Number(_) => Ok(id),
            _ => Err("enter a single NocoDB record ID".into()),
        }
    }

    fn filter(&self, scope: &Scope<'_>) -> Result<Option<String>, String> {
        let field = self.fields.filter_field.trim();
        if field.is_empty() {
            return Ok(None);
        }
        let operator = self.fields.filter_operator.as_deref().unwrap_or("eq");
        let template = self
            .fields
            .filter_value
            .as_deref()
            .unwrap_or("{{ $json.value }}");
        let value = render(template, scope).map_err(|error| error.to_string())?;
        match &value {
            Value::String(text) if filter_text(text) => {}
            Value::Number(_) | Value::Bool(_) => {}
            _ => return Err("use a scalar filter value without double quotes, backslashes, or control characters".into()),
        }
        Ok(Some(format!("(\"{field}\",{operator},{value})")))
    }

    fn record_data(&self, scope: &Scope<'_>) -> Result<Value, String> {
        let configured = &self.fields.record_fields;
        if !value_size(configured).is_ok_and(|size| size <= MAX_DATA) {
            return Err("NocoDB record fields may contain at most 64 KiB".into());
        }
        let parsed;
        let source = match configured {
            Value::Null => {
                parsed = Value::String("{{ $json.fields }}".into());
                &parsed
            }
            Value::String(text) if !text.trim().starts_with("{{") => {
                parsed = serde_json::from_str(text)
                    .map_err(|_| "enter a JSON object or a record fields expression")?;
                &parsed
            }
            _ => configured,
        };
        let fields =
            render_bounded_value(source, scope, MAX_DATA).map_err(|error| error.to_string())?;
        let object = fields
            .as_object()
            .filter(|object| !object.is_empty())
            .ok_or("NocoDB record fields must be a non-empty object")?;
        let allowed: Vec<_> = self.fields.field_names.split(',').map(str::trim).collect();
        if object.keys().any(|name| !allowed.contains(&name.as_str())) {
            return Err("NocoDB write includes a field that is not listed as writable".into());
        }
        if !value_size(&fields).is_ok_and(|size| size <= MAX_DATA) {
            return Err("NocoDB record fields may contain at most 64 KiB".into());
        }
        Ok(fields)
    }
}

#[derive(Deserialize)]
struct Page {
    records: Vec<Value>,
    next: Option<String>,
}

fn check_record(record: &Value) -> Result<(), String> {
    if !matches!(record["id"], Value::String(_) | Value::Number(_))
        || record
            .get("fields")
            .is_some_and(|fields| !fields.is_object())
    {
        return Err("NocoDB returned an invalid record".into());
    }
    Ok(())
}

impl NocoDb {
    async fn request(
        &self,
        request: RequestBuilder,
        credential: &Resolved,
        operation: Operation,
    ) -> Result<Value, String> {
        let request = request
            .timeout(TIMEOUT)
            .build()
            .map_err(|_| "invalid NocoDB request")?;
        let reply = self
            .0
            .send_json(request, Some(credential), MAX_REPLY)
            .await?;
        match reply.status {
            status if status.is_success() => Ok(reply.body),
            StatusCode::NOT_FOUND => {
                Err("the NocoDB record or table was not found (HTTP 404)".into())
            }
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => Err(format!(
                "NocoDB denied the request (HTTP {}); check the token and base permissions",
                reply.status.as_u16()
            )),
            StatusCode::BAD_REQUEST | StatusCode::UNPROCESSABLE_ENTITY
                if operation == Operation::List =>
            {
                Err(format!(
                    "NocoDB rejected the list query (HTTP {}); check the filter field, comparison, value, and page",
                    reply.status.as_u16()
                ))
            }
            status => Err(format!("NocoDB returned HTTP {status}")),
        }
    }

    async fn get(
        &self,
        config: &Config,
        scope: &Scope<'_>,
        credential: &Resolved,
    ) -> Result<Value, String> {
        let id = config.record_id(scope)?;
        let written;
        let segment = match &id {
            Value::String(id) => id.as_str(),
            _ => {
                written = id.to_string();
                &written
            }
        };
        let mut url = config.endpoint.clone();
        url.path_segments_mut()
            .expect("fixed HTTP URL supports paths")
            .push(segment);
        let record = self
            .request(self.0.http.get(url), credential, Operation::Get)
            .await?;
        check_record(&record)?;
        Ok(record)
    }

    async fn list(
        &self,
        config: &Config,
        scope: &Scope<'_>,
        credential: &Resolved,
    ) -> Result<Value, String> {
        let fields = &config.fields;
        let mut base = config.endpoint.clone();
        let page_size = fields.page_size.unwrap_or(25);
        base.query_pairs_mut()
            .append_pair("pageSize", &page_size.to_string());
        if let Some(filter) = config.filter(scope)? {
            base.query_pairs_mut().append_pair("where", &filter);
        }
        let mut records = Vec::new();
        let mut next = None;
        let mut remaining = MAX_OUTPUT;
        let first = fields.page.unwrap_or(1);
        for number in (first..)
            .take(fields.max_pages.unwrap_or(1))
            .take_while(|number| *number <= MAX_PAGE)
        {
            let mut url = base.clone();
            url.query_pairs_mut()
                .append_pair("page", &number.to_string());
            let body = self
                .request(self.0.http.get(url), credential, Operation::List)
                .await?;
            let page: Page =
                serde_json::from_value(body).map_err(|_| "invalid NocoDB record page")?;
            if page.records.len() > page_size {
                return Err("NocoDB exceeded the requested page size".into());
            }
            for record in page.records {
                check_record(&record)?;
                remaining = remaining
                    .checked_sub(value_size(&record).map_err(|_| "NocoDB record is too large")?)
                    .ok_or("NocoDB records exceeded the output byte limit")?;
                records.push(record);
            }
            next = page.next.filter(|url| !url.is_empty()).map(|_| number + 1);
            if next.is_none() {
                break;
            }
        }
        Ok(json!({"records":records, "nextPage":next.filter(|number| *number <= MAX_PAGE)}))
    }

    async fn write(
        &self,
        config: &Config,
        scope: &Scope<'_>,
        credential: &Resolved,
    ) -> Result<Value, String> {
        let operation = config.fields.operation;
        let mut record = json!({"fields":config.record_data(scope)?});
        let request = if operation == Operation::Update {
            record["id"] = config.record_id(scope)?;
            self.0.http.patch(config.endpoint.clone())
        } else {
            self.0.http.post(config.endpoint.clone())
        };
        let body = self
            .request(request.json(&record), credential, operation)
            .await?;
        let Some([result]) = body["records"].as_array().map(Vec::as_slice) else {
            return Err(
                "NocoDB did not confirm one record; check the table before repeating the write"
                    .into(),
            );
        };
        check_record(result)?;
        Ok(json!({
            "record":result,
            "warnings":body.get("warnings").cloned().unwrap_or_else(|| json!([])),
            "ignoredFields":body.get("ignored_fields").cloned().unwrap_or_else(|| json!([]))
        }))
    }
}

#[async_trait]
impl Node for NocoDb {
    fn descriptor(&self) -> NodeDescriptor {
        NodeDescriptor {
            kind: KIND.into(),
            display_name: "NocoDB".into(),
            description: "Get, list, create, or update records in a fixed NocoDB table.".into(),
            category: "Integrations".into(),
            icon: "table-properties".into(),
            inputs: vec![MAIN.into()],
            outputs: vec![MAIN.into()],
            dynamic_outputs: false,
            trigger: false,
            credentials: &[CredentialField {
                field: "credential",
                types: &["httpHeader"],
                required: true,
            }],
            config_schema: json!({"fields":[
                {"name":"operation","label":"Operation","type":"select","default":"list","runtimeExpression":false,"options":[
                    {"value":"list","label":"List Records"}, {"value":"get","label":"Get Record"},
                    {"value":"create","label":"Create Record"}, {"value":"update","label":"Update Record"}
                ]},
                {"name":"baseUrl","label":"API origin","type":"string","default":BASE,"runtimeExpression":false},
                {"name":"credential","label":"NocoDB HTTP Header credential","type":"credential","required":true},
                {"name":"baseId","label":"Base ID","type":"string","runtimeExpression":false,"required":true},
                {"name":"tableId","label":"Table ID","type":"string","runtimeExpression":false,"required":true},
                {"name":"recordId","label":"Record ID","type":"string","default":"{{ $json.id }}","expression":true,"required":true,"showIf":{"field":"operation","values":["get","update"]}},
                {"name":"fieldNames","label":"Writable fields (comma-separated)","type":"string","runtimeExpression":false,"required":true,"showIf":{"field":"operation","values":["create","update"]}},
                {"name":"recordFields","label":"Record fields","type":"code","default":"{{ $json.fields }}","expression":true,"showIf":{"field":"operation","values":["create","update"]}},
                {"name":"filterField","label":"Filter field (optional)","type":"string","runtimeExpression":false,"showIf":{"field":"operation","values":["list"]}},
                {"name":"filterOperator","label":"Comparison","type":"select","default":"eq","runtimeExpression":false,"showIf":{"field":"operation","values":["list"]},
                  "options":[{"value":"eq","label":"Equals"},{"value":"neq","label":"Does not equal"},{"value":"gt","label":"Greater than"},
                    {"value":"ge","label":"At least"},{"value":"lt","label":"Less than"},{"value":"le","label":"At most"}]},
                {"name":"filterValue","label":"Filter value","type":"string","expression":true,"showIf":{"field":"operation","values":["list"]}},
                {"name":"page","label":"Starting page","type":"number","default":1,"min":1,"max":MAX_PAGE,"showIf":{"field":"operation","values":["list"]}},
                {"name":"pageSize","label":"Page size","type":"number","default":25,"min":1,"max":100,"showIf":{"field":"operation","values":["list"]}},
                {"name":"maxPages","label":"Maximum pages","type":"number","default":1,"min":1,"max":MAX_PAGES,"showIf":{"field":"operation","values":["list"]}}
            ]}),
        }
    }

    fn check_config(&self, config: &Value) -> Result<(), String> {
        Config::parse(config).map(drop)
    }

    fn allows_automatic_retry(&self) -> bool {
        false
    }

    async fn execute(&self, mut ctx: NodeContext<'_>) -> Result<NodeResult, NodeError> {
        let config = Config::parse(ctx.config).map_err(NodeError::Config)?;
        let credential = crate::credential(&ctx, "httpHeader").await?;
        if !credential
            .public
            .get("header")
            .is_some_and(|header| header.eq_ignore_ascii_case("xc-token"))
        {
            return Err(NodeError::Config(
                "set the NocoDB credential header to xc-token".into(),
            ));
        }
        let items = ctx.take_main();
        let scope = ctx.scope();
        let mut output = Vec::with_capacity(items.len());
        let mut errors = Vec::new();
        let mut sources = ctx.output_sources();
        for (index, item) in items.iter().enumerate() {
            let scope = scope.item(item, &items, index);
            let result = match config.fields.operation {
                Operation::List => self.list(&config, &scope, &credential).await,
                Operation::Get => self.get(&config, &scope, &credential).await,
                Operation::Create | Operation::Update => {
                    self.write(&config, &scope, &credential).await
                }
            };
            match result {
                Ok(result) => {
                    sources.record(MAIN, (0, index), None);
                    output.push(result);
                }
                Err(error) => {
                    ctx.item_error(&mut errors, index, item, credential.secrets.redact(&error))?;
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
