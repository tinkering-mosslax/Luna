//! Offline Google Calendar policy core. Compiled only for tests until the trusted host,
//! Windows credential vault and fixed Google endpoints are wired up and verified.
mod google;
mod grant;
mod sync;

use crate::accounts::connection;
use connection::{Connection, Consent, EffectResult, State};
use grant::{Access, Caller, Grant};
use sync::{Completion, Operation, Outcome, Request, Sync};

const WIDGET: &str = "synthetic-widget";
const CALENDAR: &str = "synthetic-calendar@example.invalid";

fn connected() -> Connection {
    let mut connection = Connection::default();
    let attempt = connection.start().unwrap();
    assert!(connection.consent(attempt, Consent::Verified));
    assert!(connection.exchange_finished(attempt, EffectResult::Ok));
    connection
}

#[derive(Default)]
struct FakeCalendar {
    calls: Vec<(google::Target, Operation)>,
}

impl FakeCalendar {
    fn send(
        &mut self,
        sync: &mut Sync,
        connection: &Connection,
        grant: &Grant,
        request: &Request,
        outcome: Outcome,
    ) -> Completion {
        let Some(target) = google::target(request) else {
            sync.cancel_unsent(request);
            return Completion::NoLongerAuthorized;
        };
        if !sync.dispatch(connection, grant, request) {
            sync.cancel_unsent(request);
            return Completion::NoLongerAuthorized;
        }
        self.calls.push((target, request.operation().clone()));
        sync.complete(connection, grant, request, outcome)
    }
}

fn list_events() -> Operation {
    Operation::ListEventsIn {
        start: "2026-04-01T00:00:00Z".into(),
        end: "2026-04-08T00:00:00Z".into(),
    }
}

fn edit() -> Operation {
    Operation::EditEvent {
        event_id: "test-event".into(),
        version: "v1".into(),
    }
}

#[test]
fn consent_rejects_unmatched_callbacks_and_disconnect_cannot_be_undone_by_late_exchange() {
    let mut connection = Connection::default();
    let denied = connection.start().unwrap();
    assert!(!connection.consent(denied, Consent::Denied));
    assert_eq!(connection.state(), State::Disconnected);
    let attempt = connection.start().unwrap();
    assert!(connection.start().is_none());
    assert!(!connection.consent(denied, Consent::Verified));
    assert!(!connection.consent(attempt, Consent::Unmatched));
    assert_eq!(connection.state(), State::AwaitingConsent(attempt));
    assert!(connection.consent(attempt, Consent::Verified));
    let cleanup = connection.disconnect().unwrap();
    assert!(connection.ready_session().is_none());
    assert!(!connection.exchange_finished(attempt, EffectResult::Ok));
    assert!(connection.start().is_none());
    assert!(connection.local_credentials_cleared(cleanup));
    assert_eq!(connection.state(), State::Disconnected);
}

#[test]
fn connection_fails_closed_on_vault_failure_or_refresh_expiry() {
    let mut connection = Connection::default();
    let attempt = connection.start().unwrap();
    assert!(connection.consent(attempt, Consent::Verified));
    assert!(connection.exchange_finished(attempt, EffectResult::Unusable));
    assert_eq!(connection.state(), State::ReconnectRequired);
    assert!(connection.ready_session().is_none());

    let mut connection = connected();
    let original = connection.ready_session();
    let refresh = connection.refresh().unwrap();
    assert!(connection.ready_session().is_none());
    assert_eq!(connection.current_session(), original);
    assert!(connection.refresh().is_none());
    assert!(connection.refresh_finished(refresh, EffectResult::Ok));
    assert_eq!(connection.ready_session(), original);
    let expired = connection.refresh().unwrap();
    assert!(!connection.refresh_finished(refresh, EffectResult::Ok));
    assert!(connection.refresh_finished(expired, EffectResult::Unusable));
    assert_eq!(connection.state(), State::ReconnectRequired);
    assert!(connection.current_session().is_none());
    assert!(!connection.refresh_finished(expired, EffectResult::Ok));
}

#[test]
fn only_the_granted_widget_and_calendar_can_read_and_only_trusted_ui_can_write() {
    let connection = connected();
    let session = connection.ready_session().unwrap();
    let mut grant = Grant::default();
    let mut sync = Sync::default();
    let mut provider = FakeCalendar::default();
    for invalid in [
        "primary",
        "",
        "../calendars",
        "https://example.invalid",
        "calendar\n",
    ] {
        assert!(!grant.allow(session, WIDGET, invalid, Access::Edit));
    }
    assert!(grant.allow(session, WIDGET, CALENDAR, Access::Read));
    assert!(sync
        .begin(
            &connection,
            &grant,
            Caller::TrustedEdit(WIDGET),
            CALENDAR,
            edit()
        )
        .is_none());
    assert!(grant.allow(session, WIDGET, CALENDAR, Access::Edit));
    for caller in [
        Caller::LiveWidget("other"),
        Caller::BackgroundWidget("other"),
        Caller::ArchivedWidget,
        Caller::Draft,
        Caller::Preview,
        Caller::Chat,
    ] {
        assert!(sync
            .begin(&connection, &grant, caller, CALENDAR, list_events())
            .is_none());
    }
    for caller in [
        Caller::LiveWidget(WIDGET),
        Caller::BackgroundWidget(WIDGET),
        Caller::TrustedEdit("other"),
        Caller::ArchivedWidget,
        Caller::Draft,
        Caller::Preview,
        Caller::Chat,
    ] {
        assert!(sync
            .begin(&connection, &grant, caller, CALENDAR, edit())
            .is_none());
    }
    assert!(sync
        .begin(
            &connection,
            &grant,
            Caller::LiveWidget(WIDGET),
            "other@example.invalid",
            list_events()
        )
        .is_none());
    assert!(sync
        .begin(
            &connection,
            &grant,
            Caller::TrustedEdit(WIDGET),
            "other@example.invalid",
            edit()
        )
        .is_none());
    assert!(provider.calls.is_empty());

    for caller in [Caller::LiveWidget(WIDGET), Caller::BackgroundWidget(WIDGET)] {
        let list = sync
            .begin(&connection, &grant, caller, CALENDAR, list_events())
            .unwrap();
        assert_eq!(
            provider.send(&mut sync, &connection, &grant, &list, Outcome::Applied),
            Completion::Show(Outcome::Applied)
        );
    }
    let operations = [
        Operation::CreateEvent {
            event_id: "test-event".into(),
        },
        edit(),
        Operation::DeleteEvent {
            event_id: "test-event".into(),
            version: "v2".into(),
        },
    ];
    for operation in operations.iter().cloned() {
        let write = sync
            .begin(
                &connection,
                &grant,
                Caller::TrustedEdit(WIDGET),
                CALENDAR,
                operation,
            )
            .unwrap();
        assert_eq!(
            provider.send(&mut sync, &connection, &grant, &write, Outcome::Applied),
            Completion::Show(Outcome::Applied)
        );
    }
    use google::Method::*;
    assert!(provider.calls.iter().all(|(target, _)| target.url.starts_with(
        "https://www.googleapis.com/calendar/v3/calendars/synthetic-calendar%40example.invalid/events")));
    assert_eq!(
        provider
            .calls
            .iter()
            .map(|(target, _)| target.method)
            .collect::<Vec<_>>(),
        [Get, Get, Post, Patch, Delete]
    );
    assert!(provider.calls[2..]
        .iter()
        .map(|(_, operation)| operation)
        .eq(operations.iter()));
}

#[test]
fn revoke_regrant_and_disconnect_cannot_reuse_an_earlier_request() {
    let mut connection = connected();
    let session = connection.ready_session().unwrap();
    let mut grant = Grant::default();
    assert!(grant.allow(session, WIDGET, CALENDAR, Access::Edit));
    let mut sync = Sync::default();
    let mut provider = FakeCalendar::default();
    let edit_request = sync
        .begin(
            &connection,
            &grant,
            Caller::TrustedEdit(WIDGET),
            CALENDAR,
            edit(),
        )
        .unwrap();
    grant.revoke(WIDGET);
    assert!(grant.allow(session, WIDGET, CALENDAR, Access::Edit));
    assert_eq!(
        provider.send(
            &mut sync,
            &connection,
            &grant,
            &edit_request,
            Outcome::Applied
        ),
        Completion::NoLongerAuthorized
    );
    assert!(provider.calls.is_empty());

    let pending = sync
        .begin(
            &connection,
            &grant,
            Caller::LiveWidget(WIDGET),
            CALENDAR,
            list_events(),
        )
        .unwrap();
    assert!(sync.dispatch(&connection, &grant, &pending));
    assert!(!sync.dispatch(&connection, &grant, &pending));
    assert!(!sync.cancel_unsent(&pending));
    let cleanup = connection.disconnect().unwrap();
    assert_eq!(
        sync.complete(&connection, &grant, &pending, Outcome::Applied),
        Completion::NoLongerAuthorized
    );
    assert!(connection.local_credentials_cleared(cleanup));
    let second = connection.start().unwrap();
    assert!(connection.consent(second, Consent::Verified));
    assert!(connection.exchange_finished(second, EffectResult::Ok));
    assert!(sync
        .begin(
            &connection,
            &grant,
            Caller::LiveWidget(WIDGET),
            CALENDAR,
            list_events()
        )
        .is_none());
}

#[test]
fn endpoint_and_scope_cannot_be_redirected_by_an_event_identifier() {
    assert_eq!(
        google::SCOPE,
        "https://www.googleapis.com/auth/calendar.events.owned"
    );
    let connection = connected();
    let mut grant = Grant::default();
    assert!(grant.allow(
        connection.ready_session().unwrap(),
        WIDGET,
        CALENDAR,
        Access::Edit
    ));
    let mut sync = Sync::default();
    let mut provider = FakeCalendar::default();
    for id in [
        "..",
        "../other",
        "%2e%2e",
        "another?calendar=other",
        "https://example.invalid/event",
    ] {
        let op = Operation::DeleteEvent {
            event_id: id.into(),
            version: "v1".into(),
        };
        let request = sync
            .begin(
                &connection,
                &grant,
                Caller::TrustedEdit(WIDGET),
                CALENDAR,
                op,
            )
            .unwrap();
        assert_eq!(
            provider.send(&mut sync, &connection, &grant, &request, Outcome::Applied),
            Completion::NoLongerAuthorized
        );
    }
    assert!(provider.calls.is_empty());
}

#[test]
fn two_calendar_views_can_share_a_calendar_and_revoke_independently() {
    let connection = connected();
    let session = connection.ready_session().unwrap();
    let mut grant = Grant::default();
    let mut sync = Sync::default();
    assert!(grant.allow(session, WIDGET, CALENDAR, Access::Edit));
    assert!(grant.allow(session, "agenda", CALENDAR, Access::Read));
    let read = sync
        .begin(
            &connection,
            &grant,
            Caller::LiveWidget("agenda"),
            CALENDAR,
            list_events(),
        )
        .unwrap();
    let url = tauri::Url::parse(&google::target(&read).unwrap().url).unwrap();
    assert!(url
        .query_pairs()
        .any(|(k, v)| k == "timeMin" && v == "2026-04-01T00:00:00Z"));
    assert!(url
        .query_pairs()
        .any(|(k, v)| k == "timeMax" && v == "2026-04-08T00:00:00Z"));
    assert!(url
        .query_pairs()
        .any(|(k, v)| k == "maxResults" && v == "100"));
    assert!(sync
        .begin(
            &connection,
            &grant,
            Caller::TrustedEdit("agenda"),
            CALENDAR,
            edit()
        )
        .is_none());
    let pending_write = sync
        .begin(
            &connection,
            &grant,
            Caller::TrustedEdit(WIDGET),
            CALENDAR,
            edit(),
        )
        .unwrap();
    grant.revoke(WIDGET);
    assert!(!sync.dispatch(&connection, &grant, &pending_write));
    assert!(sync.dispatch(&connection, &grant, &read));
    assert_eq!(
        sync.complete(&connection, &grant, &read, Outcome::Applied),
        Completion::Show(Outcome::Applied)
    );
    assert!(sync
        .begin(
            &connection,
            &grant,
            Caller::LiveWidget("agenda"),
            CALENDAR,
            Operation::ListEventsIn {
                start: "not-a-date".into(),
                end: "2026-04-08T00:00:00Z".into()
            }
        )
        .is_none());
}

#[test]
fn conflicts_are_visible_and_an_uncertain_write_is_not_retried() {
    let connection = connected();
    let mut grant = Grant::default();
    assert!(grant.allow(
        connection.ready_session().unwrap(),
        WIDGET,
        CALENDAR,
        Access::Edit
    ));
    let mut sync = Sync::default();
    let mut provider = FakeCalendar::default();
    let writer = Caller::TrustedEdit(WIDGET);
    let unversioned = Operation::DeleteEvent {
        event_id: "test-event".into(),
        version: "".into(),
    };
    assert!(sync
        .begin(&connection, &grant, writer, CALENDAR, unversioned)
        .is_none());

    let conflict = sync
        .begin(&connection, &grant, writer, CALENDAR, edit())
        .unwrap();
    assert_eq!(
        provider.send(&mut sync, &connection, &grant, &conflict, Outcome::Conflict),
        Completion::Show(Outcome::Conflict)
    );
    let unknown = sync
        .begin(&connection, &grant, writer, CALENDAR, edit())
        .unwrap();
    assert_eq!(
        provider.send(&mut sync, &connection, &grant, &unknown, Outcome::Unknown),
        Completion::Show(Outcome::Unknown)
    );
    assert_eq!(
        sync.complete(&connection, &grant, &unknown, Outcome::Applied),
        Completion::Stale
    );
    assert!(sync
        .begin(&connection, &grant, writer, CALENDAR, edit())
        .is_none());
    assert!(!sync.reconcile(&connection, &grant, &conflict, Outcome::Applied));
    assert!(!sync.reconcile(&connection, &grant, &unknown, Outcome::Unknown));
    assert_eq!(provider.calls.len(), 2);
    assert!(sync.reconcile(&connection, &grant, &unknown, Outcome::Failed));
    assert!(sync
        .begin(&connection, &grant, writer, CALENDAR, edit())
        .is_some());
}
