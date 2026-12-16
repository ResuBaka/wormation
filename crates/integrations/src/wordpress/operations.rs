use super::*;
use wormation_db::Uuid;
use wormation_expr::render;

#[derive(Clone, Copy, PartialEq)]
enum Resource {
    Posts,
    Pages,
    Users,
    Categories,
    Tags,
}
#[derive(Clone, Copy, PartialEq)]
enum Action {
    List,
    Get,
    Create,
    Update,
}

pub(super) struct Plan<'a> {
    name: &'a str,
    config: &'a Value,
    resource: Resource,
    action: Action,
    all: bool,
    size: u64,
}

const LARGE: &str = "collection exceeds limits; choose One page and follow nextPage";
const UNCERTAIN: &str = "write may have succeeded; check WordPress before retrying";
const INVALID: &str = "invalid WordPress response";

impl Resource {
    fn path(self) -> &'static str {
        match self {
            Self::Posts => "posts",
            Self::Pages => "pages",
            Self::Users => "users",
            Self::Categories => "categories",
            Self::Tags => "tags",
        }
    }
    fn fields(self, write: bool) -> &'static str {
        match self {
            Self::Users => "id,name,slug,link",
            Self::Categories | Self::Tags => "id,name,slug",
            _ if write => "id,link,status,slug",
            _ => "id,link,title,content",
        }
    }
    fn project(self, row: Value, write: bool, expected: Option<u64>) -> Result<Value, String> {
        let id = row["id"]
            .as_u64()
            .filter(|v| *v > 0 && expected.is_none_or(|e| e == *v))
            .ok_or(INVALID)?;
        let string = |key: &str| row[key].as_str().ok_or(INVALID);
        if matches!(self, Self::Categories | Self::Tags) {
            return Ok(json!({"id":id,"name":plain_text(string("name")?),"slug":string("slug")?}));
        }
        if !write && self != Self::Users {
            return serde_json::from_value::<Post>(row)
                .map_err(|_| INVALID)?
                .into_item();
        }
        let link = string("link")?;
        let url = Url::parse(link).map_err(|_| INVALID)?;
        if !matches!(url.scheme(), "http" | "https")
            || !url.username().is_empty()
            || url.password().is_some()
        {
            return Err(INVALID.into());
        }
        let mut result = json!({"id":id,"slug":string("slug")?,"link":link});
        if self == Self::Users {
            result["name"] = json!(plain_text(string("name")?));
        } else {
            let status = string("status")?;
            if status.trim().is_empty() {
                return Err(INVALID.into());
            }
            result["status"] = json!(status);
        }
        Ok(result)
    }
}

fn setting<'a>(config: &'a Value, key: &str, default: &'a str) -> Result<&'a str, String> {
    config.get(key).map_or(Ok(default), |v| {
        v.as_str().ok_or_else(|| format!("invalid {key}"))
    })
}

impl<'a> Plan<'a> {
    pub(super) fn new(name: &'a str, config: &'a Value, origin: &Url) -> Result<Self, String> {
        use Action::*;
        use Resource::*;
        let (resource, action) = match name {
            "find" => (Posts, List),
            "findPages" => (Pages, List),
            "findUsers" => (Users, List),
            "findTags" => (Tags, List),
            "findCategories" => (Categories, List),
            "getPage" => (Pages, Get),
            "getUser" => (Users, Get),
            "createPost" => (Posts, Create),
            "updatePost" => (Posts, Update),
            "createPage" => (Pages, Create),
            "updatePage" => (Pages, Update),
            "createUser" => (Users, Create),
            "updateUser" => (Users, Update),
            _ => return Err("select a WordPress operation".into()),
        };
        let mut plan = Self {
            name,
            config,
            resource,
            action,
            all: false,
            size: 10,
        };
        if action == List {
            if !matches!(resource, Tags | Categories) {
                plan.all = match setting(config, "pagination", "one")? {
                    "one" => false,
                    "all" => true,
                    _ => return Err("choose One page or All pages".into()),
                };
            }
            if let Some(size) = config.get("pageSize") {
                plan.size = size
                    .as_u64()
                    .filter(|v| (1..=25).contains(v))
                    .ok_or("page size must be an integer from 1 to 25")?;
            }
        }
        if matches!(action, Get | Update) && setting(config, plan.id_key(), "")?.trim().is_empty() {
            return Err(format!("enter {}", plan.id_key()));
        }
        if plan.write() {
            if origin.scheme() != "https" {
                return Err("WordPress writes require HTTPS".into());
            }
            setting(config, "credential", "")?
                .parse::<Uuid>()
                .map_err(|_| "select an HTTP credential for WordPress writes")?;
            if resource == Users {
                if !matches!(
                    setting(config, "role", "default")?,
                    "default" | "subscriber" | "contributor" | "author" | "editor"
                ) {
                    return Err("unsupported WordPress role".into());
                }
            } else if !matches!(
                setting(config, "status", "default")?,
                "default" | "draft" | "pending" | "private" | "publish"
            ) {
                return Err("unsupported WordPress status".into());
            }
        }
        Ok(plan)
    }
    fn write(&self) -> bool {
        matches!(self.action, Action::Create | Action::Update)
    }
    fn id_key(&self) -> &'static str {
        match self.resource {
            Resource::Users => "userId",
            Resource::Pages => "pageId",
            _ => "postId",
        }
    }

    fn text(&self, key: &str, scope: &Scope<'_>) -> Result<String, String> {
        let template = setting(self.config, key, "")?;
        match render(template, scope) {
            Ok(Value::String(s)) => Ok(s),
            _ => Err(format!("{key} must resolve to text")),
        }
    }

    fn body(&self, scope: &Scope<'_>) -> Result<Value, String> {
        let mut body = json!({});
        let create = self.action == Action::Create;
        if self.resource == Resource::Users {
            for (key, field) in [
                ("username", "username"),
                ("email", "email"),
                ("name", "name"),
                ("firstName", "first_name"),
                ("lastName", "last_name"),
                ("description", "description"),
                ("url", "url"),
            ] {
                if key == "username" && !create {
                    continue;
                }
                let value = self.text(key, scope)?;
                if !value.trim().is_empty() {
                    body[field] = Value::String(value);
                }
            }
            if create && (body["username"].is_null() || body["email"].is_null()) {
                return Err("enter a username and email".into());
            }
            let role = setting(self.config, "role", "default")?;
            if create || role != "default" {
                body["roles"] = json!([if role == "default" {
                    "subscriber"
                } else {
                    role
                }]);
            }
            if create {
                // Two independent v4 UUIDs provide 244 random bits.
                body["password"] = json!(format!(
                    "{}{}",
                    Uuid::new_v4().simple(),
                    Uuid::new_v4().simple()
                ));
            }
        } else {
            for key in ["title", "content", "slug"] {
                let value = self.text(key, scope)?;
                if !value.trim().is_empty() {
                    body[key] = Value::String(value);
                }
            }
            if create && body["title"].is_null() && body["content"].is_null() {
                return Err("enter a title or content".into());
            }
            let status = setting(self.config, "status", "default")?;
            if create || status != "default" {
                body["status"] = json!(if status == "default" { "draft" } else { status });
            }
            if self.resource == Resource::Posts {
                for (key, field) in [("categoryIds", "categories"), ("tagIds", "tags")] {
                    let Some(raw) = self.config.get(key) else {
                        continue;
                    };
                    let ids = match raw {
                        Value::String(s) if s.trim().is_empty() => continue,
                        Value::String(s) if wormation_expr::is_template(s) => {
                            render(s, scope).map_err(|_| format!("invalid {key}"))?
                        }
                        Value::String(s) => {
                            serde_json::from_str(s).map_err(|_| format!("invalid {key}"))?
                        }
                        _ => raw.clone(),
                    };
                    if !ids.as_array().is_some_and(|a| {
                        a.len() <= 100 && a.iter().all(|id| id.as_u64().is_some_and(|v| v > 0))
                    }) {
                        return Err(format!("{key} needs up to 100 positive integers"));
                    }
                    body[field] = ids;
                }
            }
        }
        if body == json!({}) {
            return Err("provide at least one change".into());
        }
        Ok(body)
    }

    pub(super) async fn run(
        &self,
        client: &Client,
        origin: &Url,
        scope: &Scope<'_>,
        credential: Option<&Resolved>,
    ) -> Result<Value, String> {
        self.request(client, origin, scope, credential)
            .await
            .map_err(|error| format!("WordPress {}: {error}", self.name))
    }

    async fn request(
        &self,
        client: &Client,
        origin: &Url,
        scope: &Scope<'_>,
        credential: Option<&Resolved>,
    ) -> Result<Value, String> {
        let write = self.write();
        let mut url = origin.clone();
        let path = format!("/wp-json/wp/v2/{}", self.resource.path());
        let mut expected = None;
        if matches!(self.action, Action::Get | Action::Update) {
            let key = self.id_key();
            let id = render_positive(setting(self.config, key, "")?, scope, key)
                .map_err(|_| format!("invalid {key}"))?;
            url.set_path(&format!("{path}/{id}"));
            expected = Some(id);
        } else {
            url.set_path(&path);
        }
        url.query_pairs_mut()
            .append_pair("_fields", self.resource.fields(write));
        if self.action == Action::List {
            return self.list(client, url, scope, credential).await;
        }
        let mut password = None;
        let builder = if write {
            if credential.is_none() {
                return Err("select an HTTP credential".into());
            }
            let body = self.body(scope)?;
            password = body["password"].as_str().map(str::to_owned);
            let bytes = serde_json::to_vec(&body).map_err(|_| "invalid WordPress write")?;
            if bytes.len() > MAX_REPLY_BYTES {
                return Err("write exceeds 2 MiB".into());
            }
            client
                .http
                .post(url)
                .header("content-type", "application/json")
                .body(bytes)
        } else {
            client.http.get(url)
        };
        let reply = send(client, builder, credential, write).await?;
        let result = self
            .resource
            .project(reply.body, write, expected)
            .map_err(|e| {
                if write {
                    format!("{e}; {UNCERTAIN}")
                } else {
                    e
                }
            })?;
        if password.is_some_and(|secret| result.to_string().contains(&secret)) {
            return Err(UNCERTAIN.into());
        }
        Ok(result)
    }

    async fn list(
        &self,
        client: &Client,
        mut url: Url,
        scope: &Scope<'_>,
        credential: Option<&Resolved>,
    ) -> Result<Value, String> {
        let search = self.text("search", scope)?;
        if search.len() > 1024 {
            return Err("search exceeds 1024 bytes".into());
        }
        url.query_pairs_mut()
            .append_pair("per_page", &self.size.to_string());
        if !search.trim().is_empty() {
            url.query_pairs_mut().append_pair("search", search.trim());
        }
        let mut page = if self.all {
            1
        } else {
            render_positive(setting(self.config, "page", "1")?, scope, "page")
                .map_err(|_| "invalid page")?
        };
        let mut rows = Vec::new();
        let mut bytes = json!({(self.resource.path()):[],"nextPage":null})
            .to_string()
            .len();
        loop {
            let mut request = url.clone();
            request
                .query_pairs_mut()
                .append_pair("page", &page.to_string());
            let reply = send(client, client.http.get(request), credential, false).await?;
            let Value::Array(values) = reply.body else {
                return Err(INVALID.into());
            };
            if values.len() as u64 > self.size {
                return Err("more records than requested".into());
            }
            let total = reply
                .headers
                .get("x-wp-totalpages")
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.parse::<u64>().ok());
            if self.all {
                let last = total.ok_or("invalid or missing X-WP-TotalPages")?;
                if last > 100 || rows.len() + values.len() > 1000 {
                    return Err(LARGE.into());
                }
                if !(last == 0 && page == 1 && values.is_empty())
                    && (last < page || values.is_empty())
                {
                    return Err("inconsistent X-WP-TotalPages".into());
                }
            }
            for value in values {
                let row = self.resource.project(value, false, None)?;
                bytes += row.to_string().len() + usize::from(!rows.is_empty());
                if self.all && bytes > MAX_REPLY_BYTES {
                    return Err(LARGE.into());
                }
                rows.push(row);
            }
            let next = total.filter(|last| page < *last).map(|_| page + 1);
            if !self.all || next.is_none() {
                return Ok(json!({(self.resource.path()):rows,"nextPage":next}));
            }
            if rows.len() >= 1000 {
                return Err(LARGE.into());
            }
            page += 1;
        }
    }
}

async fn send(
    client: &Client,
    builder: reqwest::RequestBuilder,
    credential: Option<&Resolved>,
    write: bool,
) -> Result<crate::fixed_http::Reply, String> {
    let request = builder
        .timeout(super::super::TIMEOUT)
        .build()
        .map_err(|_| "invalid request")?;
    let reply = client
        .send_json(request, credential, MAX_REPLY_BYTES)
        .await
        .map_err(|e| {
            if write {
                format!("{e}; {UNCERTAIN}")
            } else {
                e
            }
        })?;
    if !reply.status.is_success() {
        let message = match reply.status.as_u16() {
            401 => "authentication failed",
            403 => "permission denied",
            404 => "resource not found",
            429 => "throttled",
            500..=599 if write => UNCERTAIN,
            _ => "request rejected",
        };
        return Err(format!("{message} (HTTP {})", reply.status.as_u16()));
    }
    Ok(reply)
}
