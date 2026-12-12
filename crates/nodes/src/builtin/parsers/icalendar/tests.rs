use serde_json::json;

use super::{ParseCalendar, syntax};
use crate::{
    MAIN, Node,
    builtin::test_support::{ctx, port},
};

#[test]
fn unfolds_utf8_and_keeps_dates_zones_and_recurrence_without_fetching_urls() {
    let data = b"\xef\xbb\xbfBEGIN:VCALENDAR\r\nVERSION:2.0\r\n\
BEGIN:VTIMEZONE\r\nTZID:Custom:East\r\nTZURL:https://does-not-resolve.invalid/zone\r\n\
END:VTIMEZONE\r\nBEGIN:VEVENT\r\nUID:worms\r\nSUMMARY:W\xc3\r\n \xb6rms\\, rain\\nplan\r\n\
DTSTART;VALUE=DATE:20260207\r\nDTEND;VALUE=DATE:20260208\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nUID:recurring\r\nDTSTART;TZID=\"Custom:East\":20260326T141500\r\n\
DTEND:20260326T151500Z\r\nRRULE:FREQ=WEEKLY;\r\n\tCOUNT=2\r\n\
BEGIN:VALARM\r\nSUMMARY:Not the event summary\r\nEND:VALARM\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nUID:recurring\r\nRECURRENCE-ID;TZID=\"Custom:East\":20260402T141500\r\n\
DTSTART:20260402T150000\r\nDURATION:PT1H\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";

    let events = syntax::parse(data).unwrap();
    assert_eq!(
        events,
        [
            json!({"uid":"worms", "summary":"Wörms, rain\nplan", "start":{"date":"2026-02-07"}, "end":{"date":"2026-02-08"}}),
            json!({"uid":"recurring", "start":{"dateTime":"2026-03-26T14:15:00","timeZone":"Custom:East"}, "end":{"dateTime":"2026-03-26T15:15:00Z"}, "rrule":"FREQ=WEEKLY;COUNT=2"}),
            json!({"uid":"recurring", "recurrenceId":{"dateTime":"2026-04-02T14:15:00","timeZone":"Custom:East"}, "start":{"dateTime":"2026-04-02T15:00:00"}, "duration":"PT1H"}),
        ]
    );
}

#[test]
fn rejects_malformed_documents_and_stops_at_event_and_byte_limits() {
    for (input, message) in [
        (
            "BEGIN:VCALENDAR\nBEGIN:VEVENT\nUID:a\nEND:VCALENDAR",
            "mismatched",
        ),
        (
            "BEGIN:VCALENDAR\nBEGIN:VEVENT\nDTSTART;VALUE=DATE:20260230\nEND:VEVENT\nEND:VCALENDAR",
            "all-day",
        ),
        (
            "BEGIN:VCALENDAR\nBEGIN:VEVENT\nSUMMARY:Secret\nEND:VEVENT\nEND:VCALENDAR",
            "requires a UID",
        ),
        (
            "BEGIN:VCALENDAR\nEND:VCALENDAR\nBEGIN:VCALENDAR\nEND:VCALENDAR",
            "unexpected content",
        ),
        (" BEGIN:VCALENDAR\nEND:VCALENDAR", "continuation"),
    ] {
        let error = syntax::parse(input.as_bytes()).unwrap_err();
        assert!(error.contains(message), "{error}");
        assert!(!error.contains("Secret"));
    }

    let events =
        "BEGIN:VEVENT\nUID:a\nDTSTART:20260207T110000Z\nEND:VEVENT\n".repeat(super::MAX_EVENTS);
    let calendar = format!("BEGIN:VCALENDAR\n{events}END:VCALENDAR");
    assert_eq!(
        syntax::parse(calendar.as_bytes()).unwrap().len(),
        super::MAX_EVENTS
    );
    let overflow = calendar.replacen(
        "END:VCALENDAR",
        "BEGIN:VEVENT\nUID:b\nEND:VEVENT\nEND:VCALENDAR",
        1,
    );
    assert!(
        syntax::parse(overflow.as_bytes())
            .unwrap_err()
            .contains("1,000 events")
    );
    assert!(
        syntax::parse(&vec![b'a'; super::MAX_TEXT_BYTES + 1])
            .unwrap_err()
            .contains("1 MiB")
    );
}

#[tokio::test]
async fn emits_each_event_as_an_item_from_the_text_expression() {
    let calendar = "BEGIN:VCALENDAR\nBEGIN:VEVENT\nUID:one\nEND:VEVENT\nBEGIN:VEVENT\nUID:two\nEND:VEVENT\nEND:VCALENDAR";
    let config = json!({"text":"{{ $json.calendar }}"});
    let input = vec![json!({"calendar":calendar})];
    let output = ParseCalendar(None)
        .execute(ctx(&config, input))
        .await
        .unwrap();
    assert_eq!(
        port(output, MAIN),
        [json!({"uid":"one"}), json!({"uid":"two"})]
    );
}
