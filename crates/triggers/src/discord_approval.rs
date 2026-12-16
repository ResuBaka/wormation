use uuid::Uuid;

pub fn response_id(tenant: Uuid, reference: Uuid, action: &str) -> String {
    format!("wr1:{}:{}:{action}", tenant.simple(), reference.simple())
}

pub fn parse_response_id(id: &str) -> Option<(Uuid, Uuid, &str)> {
    let mut parts = id.strip_prefix("wr1:")?.split(':');
    let tenant = parts.next()?.parse().ok()?;
    let reference = parts.next()?.parse().ok()?;
    let action = parts.next()?;
    (parts.next().is_none() && matches!(action, "yes" | "no" | "open" | "submit"))
        .then_some((tenant, reference, action))
}

pub fn valid_id(id: &str) -> bool {
    !id.starts_with('0')
        && id.bytes().all(|byte| byte.is_ascii_digit())
        && id.parse::<u64>().is_ok()
}

pub fn button_id(tenant: Uuid, button: Uuid, approve: bool) -> String {
    let action = if approve { "a" } else { "r" };
    format!("wa1:{}:{}:{action}", tenant.simple(), button.simple())
}

pub fn parse_button_id(id: &str) -> Option<(Uuid, Uuid, bool)> {
    let mut parts = id.split(':');
    let (Some("wa1"), Some(tenant), Some(button), Some(action), None) = (
        parts.next(),
        parts.next(),
        parts.next(),
        parts.next(),
        parts.next(),
    ) else {
        return None;
    };
    let approve = match action {
        "a" => true,
        "r" => false,
        _ => return None,
    };
    Some((tenant.parse().ok()?, button.parse().ok()?, approve))
}
