//! Each grant binds one active widget to one owned calendar on one connection.
use super::connection::Session;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Access {
    Read,
    Edit,
}

/// These identities are resolved in native code, never decoded from widget IPC arguments.
#[derive(Clone, Copy)]
pub(super) enum Caller<'a> {
    LiveWidget(&'a str),
    BackgroundWidget(&'a str),
    /// A confirmed action in Luna's trusted UI. A package page does not construct this.
    TrustedEdit(&'a str),
    ArchivedWidget,
    Draft,
    Preview,
    Chat,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Binding {
    session: Session,
    revision: u64,
    widget: String,
    calendar: String,
    access: Access,
}

impl Binding {
    pub(super) fn calendar(&self) -> &str {
        &self.calendar
    }
}

#[derive(Default)]
pub(super) struct Grant {
    bindings: BTreeMap<String, Binding>,
    revision: u64,
}

impl Grant {
    /// `calendar` must be an owned-calendar ID resolved by the host after the user selects it.
    /// Never accept `primary` as an alias; the binding must remain pinned to a concrete ID.
    pub(super) fn allow(
        &mut self,
        session: Session,
        widget: &str,
        calendar: &str,
        access: Access,
    ) -> bool {
        if widget.trim().is_empty()
            || calendar.trim().is_empty()
            || calendar.eq_ignore_ascii_case("primary")
            || calendar
                .chars()
                .any(|c| c.is_whitespace() || c.is_control() || "/\\?#".contains(c))
        {
            return false;
        }
        self.revision = self
            .revision
            .checked_add(1)
            .expect("calendar grant counter exhausted");
        self.bindings.insert(
            widget.into(),
            Binding {
                session,
                revision: self.revision,
                widget: widget.into(),
                calendar: calendar.into(),
                access,
            },
        );
        true
    }

    pub(super) fn revoke(&mut self, widget: &str) {
        self.bindings.remove(widget);
    }

    pub(super) fn authorize(
        &self,
        session: Session,
        caller: Caller<'_>,
        calendar: &str,
        access: Access,
    ) -> Option<&Binding> {
        let widget = match (caller, access) {
            (Caller::LiveWidget(widget) | Caller::BackgroundWidget(widget), Access::Read) => widget,
            (Caller::TrustedEdit(widget), Access::Edit) => widget,
            _ => return None,
        };
        let binding = self.bindings.get(widget)?;
        (binding.session == session
            && binding.calendar == calendar
            && (access == Access::Read || binding.access == Access::Edit))
            .then_some(binding)
    }

    pub(super) fn still_current(&self, binding: &Binding, session: Option<Session>) -> bool {
        session == Some(binding.session) && self.bindings.get(&binding.widget) == Some(binding)
    }
}
