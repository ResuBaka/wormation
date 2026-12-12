use chrono::{NaiveDate, NaiveDateTime};
use serde_json::{Map, Value, json};

use super::{EVENT_LIMIT, MAX_EVENTS, MAX_TEXT_BYTES, ParseResult};
use crate::builtin::parsers::{DEPTH_ERROR, ENTRY_ERROR, MAX_DEPTH, MAX_ENTRIES};

pub(super) fn parse(input: &[u8]) -> ParseResult<Vec<Value>> {
    if input.len() > MAX_TEXT_BYTES {
        return Err("calendar exceeds 1 MiB".into());
    }
    let mut calendar = Calendar::default();
    let mut unfolded = Vec::new();
    let mut line_number = 1;
    for (index, line) in input
        .strip_prefix(b"\xef\xbb\xbf")
        .unwrap_or(input)
        .split(|byte| *byte == b'\n')
        .enumerate()
    {
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        if let [b' ' | b'\t', rest @ ..] = line {
            if unfolded.is_empty() {
                return Err(format!(
                    "line {}: continuation has no content line",
                    index + 1
                ));
            }
            unfolded.extend_from_slice(rest);
        } else {
            if !unfolded.is_empty() {
                calendar
                    .line(&unfolded)
                    .map_err(|error| format!("line {line_number}: {error}"))?;
            }
            unfolded.clear();
            unfolded.extend_from_slice(line);
            line_number = index + 1;
        }
    }
    if !unfolded.is_empty() {
        calendar
            .line(&unfolded)
            .map_err(|error| format!("line {line_number}: {error}"))?;
    }
    if !calendar.closed {
        return Err("expected a complete VCALENDAR document".into());
    }
    Ok(calendar.events)
}

#[derive(Default)]
struct Calendar {
    components: Vec<String>,
    event: Map<String, Value>,
    events: Vec<Value>,
    closed: bool,
    entries: usize,
}

impl Calendar {
    fn line(&mut self, line: &[u8]) -> Result<(), &'static str> {
        self.entries += 1;
        if self.entries > MAX_ENTRIES {
            return Err(ENTRY_ERROR);
        }
        if self.closed {
            return Err("unexpected content after VCALENDAR");
        }
        let line = std::str::from_utf8(line).map_err(|_| "calendar is not valid UTF-8")?;
        if line
            .chars()
            .any(|character| character.is_control() && character != '\t')
        {
            return Err("calendar contains a control character");
        }
        let property = Property::parse(line)?;
        match property.name.to_ascii_uppercase().as_str() {
            "BEGIN" => self.begin(property.value),
            "END" => self.end(property.value),
            _ if self.components.is_empty() => Err("expected BEGIN:VCALENDAR"),
            _ if self.components.len() == 2 && self.components[1] == "VEVENT" => {
                self.event_property(property)
            }
            _ => Ok(()),
        }
    }

    fn begin(&mut self, kind: &str) -> Result<(), &'static str> {
        if self.components.len() >= MAX_DEPTH {
            return Err(DEPTH_ERROR);
        }
        if !identifier(kind) {
            return Err("invalid component name");
        }
        let kind = kind.to_ascii_uppercase();
        if self.components.is_empty() != (kind == "VCALENDAR") {
            return Err("expected one VCALENDAR root component");
        }
        if kind == "VEVENT" {
            if self.components.len() != 1 {
                return Err("VEVENT must be directly inside VCALENDAR");
            }
            if self.events.len() >= MAX_EVENTS {
                return Err(EVENT_LIMIT);
            }
        }
        self.components.push(kind);
        Ok(())
    }

    fn end(&mut self, kind: &str) -> Result<(), &'static str> {
        let component = self.components.pop().ok_or("unexpected END")?;
        if !component.eq_ignore_ascii_case(kind) {
            return Err("mismatched component END");
        }
        match component.as_str() {
            "VCALENDAR" => self.closed = true,
            "VEVENT" => {
                if self
                    .event
                    .get("uid")
                    .and_then(Value::as_str)
                    .is_none_or(str::is_empty)
                {
                    return Err("event requires a UID");
                }
                if self.event.contains_key("end") && self.event.contains_key("duration") {
                    return Err("event cannot have both DTEND and DURATION");
                }
                self.events
                    .push(Value::Object(std::mem::take(&mut self.event)));
            }
            _ => {}
        }
        Ok(())
    }

    fn event_property(&mut self, property: Property<'_>) -> Result<(), &'static str> {
        let raw = property.value;
        let (key, value) = match property.name.to_ascii_uppercase().as_str() {
            "UID" => ("uid", json!(unescape_text(raw)?)),
            "SUMMARY" => ("summary", json!(unescape_text(raw)?)),
            "DTSTART" => ("start", property.time()?),
            "DTEND" => ("end", property.time()?),
            "RECURRENCE-ID" => ("recurrenceId", property.time()?),
            "DURATION" if !raw.is_empty() => ("duration", json!(raw)),
            "DURATION" => return Err("empty DURATION"),
            "RRULE" if valid_rule(raw) => ("rrule", json!(raw)),
            "RRULE" => return Err("invalid RRULE"),
            _ => return Ok(()),
        };
        if self.event.insert(key.into(), value).is_some() {
            return Err("duplicate event property");
        }
        Ok(())
    }
}

fn identifier(text: &str) -> bool {
    !text.is_empty()
        && text
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
}

fn delimiter(text: &str, delimiter: u8) -> Option<usize> {
    let mut quoted = false;
    for (index, byte) in text.bytes().enumerate() {
        if byte == b'"' {
            quoted = !quoted;
        } else if byte == delimiter && !quoted {
            return Some(index);
        }
    }
    None
}

struct Property<'a> {
    name: &'a str,
    value: &'a str,
    value_type: Option<&'a str>,
    time_zone: Option<&'a str>,
}

impl<'a> Property<'a> {
    fn parse(line: &'a str) -> Result<Self, &'static str> {
        let separation = delimiter(line, b':').ok_or("expected an iCalendar content line")?;
        let (head, value) = (&line[..separation], &line[separation + 1..]);
        let (name, mut params) = head.split_once(';').unwrap_or((head, ""));
        if !identifier(name) || head.ends_with(';') {
            return Err("invalid property name or parameter");
        }
        let mut property = Self {
            name,
            value,
            value_type: None,
            time_zone: None,
        };
        while !params.is_empty() {
            let (parameter, rest) = delimiter(params, b';').map_or((params, ""), |index| {
                (&params[..index], &params[index + 1..])
            });
            params = rest;
            let (key, raw) = parameter
                .split_once('=')
                .ok_or("invalid property parameter")?;
            if !identifier(key) {
                return Err("invalid parameter name");
            }
            let slot = if key.eq_ignore_ascii_case("VALUE") {
                &mut property.value_type
            } else if key.eq_ignore_ascii_case("TZID") {
                &mut property.time_zone
            } else {
                continue;
            };
            // TZID and VALUE take one parameter value. Other properties can have
            // quoted lists, which are kept inert and ignored by the event extract.
            let decoded = raw
                .strip_prefix('"')
                .and_then(|value| value.strip_suffix('"'))
                .unwrap_or(raw);
            if decoded.is_empty()
                || decoded.contains('"')
                || (decoded == raw && decoded.contains(','))
            {
                return Err("invalid VALUE or TZID parameter");
            }
            if slot.replace(decoded).is_some() {
                return Err("duplicate VALUE or TZID parameter");
            }
        }
        Ok(property)
    }

    fn time(&self) -> Result<Value, &'static str> {
        let value_type = self.value_type.unwrap_or("DATE-TIME");
        if value_type.eq_ignore_ascii_case("DATE") {
            if self.time_zone.is_some() || !digits(self.value, 8) {
                return Err("invalid all-day date");
            }
            let date = NaiveDate::parse_from_str(self.value, "%Y%m%d")
                .map_err(|_| "invalid all-day date")?;
            return Ok(json!({"date": date.format("%Y-%m-%d").to_string()}));
        }
        let (value, utc) = self
            .value
            .strip_suffix('Z')
            .map_or((self.value, false), |value| (value, true));
        let valid = value
            .split_once('T')
            .is_some_and(|(date, time)| digits(date, 8) && digits(time, 6));
        if !value_type.eq_ignore_ascii_case("DATE-TIME")
            || !valid
            || (utc && self.time_zone.is_some())
        {
            return Err("invalid date-time or time zone");
        }
        let time = NaiveDateTime::parse_from_str(value, "%Y%m%dT%H%M%S")
            .map_err(|_| "invalid date-time")?;
        let mut formatted = time.format("%Y-%m-%dT%H:%M:%S").to_string();
        if utc {
            formatted.push('Z');
        }
        Ok(match self.time_zone {
            Some(zone) => json!({"dateTime": formatted, "timeZone": zone}),
            None => json!({"dateTime": formatted}),
        })
    }
}

fn digits(text: &str, length: usize) -> bool {
    text.len() == length && text.bytes().all(|byte| byte.is_ascii_digit())
}

fn unescape_text(text: &str) -> Result<String, &'static str> {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(character) = chars.next() {
        out.push(if character == '\\' {
            match chars.next() {
                Some('N' | 'n') => '\n',
                Some(character @ ('\\' | ';' | ',')) => character,
                _ => return Err("invalid text escape"),
            }
        } else {
            character
        });
    }
    Ok(out)
}

fn valid_rule(rule: &str) -> bool {
    let mut frequency = None;
    for part in rule.split(';') {
        let Some((key, value)) = part.split_once('=') else {
            return false;
        };
        if !identifier(key) || value.is_empty() {
            return false;
        }
        if key.eq_ignore_ascii_case("FREQ") && frequency.replace(value).is_some() {
            return false;
        }
    }
    frequency.is_some_and(|value| {
        [
            "SECONDLY", "MINUTELY", "HOURLY", "DAILY", "WEEKLY", "MONTHLY", "YEARLY",
        ]
        .iter()
        .any(|frequency| frequency.eq_ignore_ascii_case(value))
    })
}
