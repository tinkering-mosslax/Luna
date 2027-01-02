//! Changes to events in the Google calendars you chose for a widget.
use super::{agenda, Capability, Method, Resource, Route, Scope};
use crate::accounts::permissions::Can;
use chrono::{NaiveDate, NaiveDateTime};
use serde::Deserialize;
use serde_json::{json, Map, Value};

const ROOT: &str = "https://www.googleapis.com/calendar/v3/";
const WRITE: &[Scope] = &[Scope::CalendarWrite];

/// What an event says. Only what's given changes; an empty `location` or `notes` takes it away.
/// `start` and `end` go together: two dates (all day; the end is the day after the last), or two
/// times as a clock in `zone` shows them (2030-04-15T10:00).
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Fields {
    pub(crate) title: Option<String>,
    pub(crate) location: Option<String>,
    pub(crate) notes: Option<String>,
    pub(crate) start: Option<String>,
    pub(crate) end: Option<String>,
    pub(crate) zone: Option<String>,
    pub(crate) repeat: Option<Repeat>,
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Every { Day, Weekday, Week, Month, Year }

/// For a new event only.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Repeat {
    every: Every,
    /// How often in all. None: for ever.
    #[serde(default)]
    times: Option<u16>,
}

fn words(text: &str, most: usize, lines: bool) -> Option<String> {
    let text = text.replace("\r\n", "\n");
    (text.chars().count() <= most && !text.chars().any(|c| c.is_control() && !(lines && matches!(c, '\n' | '\t')))).then_some(text)
}

/// `new`: nothing was there before, so there's nothing to take away.
fn times(start: &str, end: &str, zone: Option<&str>, new: bool) -> Option<(Value, Value)> {
    let day = |s: &str| NaiveDate::parse_from_str(s, "%Y-%m-%d").ok().filter(|_| s.len() == 10);
    if let (Some(a), Some(b)) = (day(start), day(end)) {
        if a >= b { return None; }
        let one = |s: &str| if new { json!({ "date": s }) } else { json!({ "date": s, "dateTime": null, "timeZone": null }) };
        return Some((one(start), one(end)));
    }
    let time = |s: &str| NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M").ok().filter(|_| s.len() == 16);
    if time(start)? > time(end)? { return None; }
    let zone = zone.filter(|z| !z.is_empty() && z.len() <= 64 && z.bytes().all(|b| b.is_ascii_alphanumeric() || b"/_+-".contains(&b)))?;
    let one = |s: &str| {
        let s = format!("{s}:00");
        if new { json!({ "dateTime": s, "timeZone": zone }) } else { json!({ "date": null, "dateTime": s, "timeZone": zone }) }
    };
    Some((one(start), one(end)))
}

impl Fields {
    fn body(&self, new: bool) -> Option<Value> {
        let mut body = Map::new();
        if let Some(title) = &self.title {
            let title = words(title, 1024, false).filter(|t| !t.trim().is_empty())?;
            body.insert("summary".into(), title.into());
        }
        if let Some(location) = &self.location { body.insert("location".into(), words(location, 1024, false)?.into()); }
        if let Some(notes) = &self.notes { body.insert("description".into(), words(notes, 8192, true)?.into()); }
        match (&self.start, &self.end) {
            (Some(start), Some(end)) => {
                let (start, end) = times(start, end, self.zone.as_deref(), new)?;
                body.insert("start".into(), start);
                body.insert("end".into(), end);
            }
            (None, None) if !new && self.zone.is_none() => {}
            _ => return None,
        }
        if let Some(Repeat { every, times }) = &self.repeat {
            if !new || times.is_some_and(|n| !(2..=730).contains(&n)) { return None; }
            let every = match every { Every::Day => "DAILY", Every::Weekday => "WEEKLY;BYDAY=MO,TU,WE,TH,FR", Every::Week => "WEEKLY", Every::Month => "MONTHLY", Every::Year => "YEARLY" };
            let times = times.map(|n| format!(";COUNT={n}")).unwrap_or_default();
            body.insert("recurrence".into(), json!([format!("RRULE:FREQ={every}{times}")]));
        }
        if new && !body.contains_key("summary") { return None; }
        (!body.is_empty()).then_some(Value::Object(body))
    }
    /// It changes when the event is.
    pub(crate) fn moves(&self) -> bool { self.start.is_some() || self.end.is_some() }
}

/// One change you make. `all`: to every event of one that repeats.
#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "do", rename_all = "kebab-case", deny_unknown_fields)]
pub(crate) enum Change {
    Create { fields: Fields },
    Edit { event: String, fields: Fields, #[serde(default)] all: bool },
    /// `to`: another calendar you chose for the same widget.
    Move { event: String, to: String },
    Delete { event: String, #[serde(default)] all: bool },
}

impl Change {
    pub(crate) fn needs(&self) -> Can {
        match self { Self::Delete { .. } => Can::CalendarDelete, _ => Can::CalendarChange }
    }
    pub(crate) fn destination(&self) -> Option<&str> {
        match self { Self::Move { to, .. } => Some(to), _ => None }
    }
    /// The event it names, and whether it's for all of a series.
    pub(crate) fn names(&self) -> Option<(&str, bool)> {
        match self {
            Self::Create { .. } => None,
            Self::Edit { event, all, .. } | Self::Delete { event, all } => Some((event, *all)),
            Self::Move { event, .. } => Some((event, false)),
        }
    }
    /// The same for the event Google knows by `id`.
    pub(crate) fn to(&self, id: &str) -> Self {
        let mut change = self.clone();
        match &mut change {
            Self::Create { .. } => {}
            Self::Edit { event, .. } | Self::Delete { event, .. } | Self::Move { event, .. } => *event = id.into(),
        }
        change
    }

    /// (Luna has Google email nobody: inviting people isn't something she does yet)
    pub(super) fn route(&self, resource: &Resource) -> Option<Route> {
        let Resource::Calendar(calendar) = resource else { return None };
        if !agenda::choosable(calendar) { return None; }
        let route = match self {
            Self::Create { fields } => Route::new(ROOT, &["calendars", calendar, "events"], Method::Post, Capability::Modify, WRITE)?.json(fields.body(true)?),
            Self::Edit { event, fields, all } => {
                // (a series starts on its own first day: one event's times would move all of it there)
                if *all && fields.moves() { return None; }
                Route::new(ROOT, &["calendars", calendar, "events", event], Method::Patch, Capability::Modify, WRITE)?.json(fields.body(false)?)
            }
            Self::Move { event, to } => {
                if !agenda::choosable(to) { return None; }
                Route::new(ROOT, &["calendars", calendar, "events", event, "move"], Method::Post, Capability::Modify, WRITE)?.query("destination", to)
            }
            Self::Delete { event, .. } => Route::new(ROOT, &["calendars", calendar, "events", event], Method::Delete, Capability::Trash, WRITE)?,
        };
        Some(route.query("sendUpdates", "none"))
    }
}
