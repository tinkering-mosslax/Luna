//! Calendar-only operations. No generic HTTP requests or Google credentials in this model.
use super::{
    connection::Connection,
    grant::{Access, Binding, Caller, Grant},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Operation {
    ListEventsIn { start: String, end: String },
    CreateEvent { event_id: String },
    EditEvent { event_id: String, version: String },
    DeleteEvent { event_id: String, version: String },
}

impl Operation {
    fn access(&self) -> Access {
        match self {
            Self::ListEventsIn { .. } => Access::Read,
            _ => Access::Edit,
        }
    }

    fn has_precondition(&self) -> bool {
        match self {
            Self::ListEventsIn { start, end } => {
                let parse = chrono::DateTime::parse_from_rfc3339;
                matches!((parse(start), parse(end)), (Ok(start), Ok(end)) if start < end)
            }
            // The host allocates an event ID before dispatch so it can look up an uncertain create.
            Self::CreateEvent { event_id } => !event_id.is_empty(),
            Self::EditEvent { event_id, version } | Self::DeleteEvent { event_id, version } => {
                !event_id.is_empty() && !version.is_empty()
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Request {
    sequence: u64,
    binding: Binding,
    operation: Operation,
}

impl Request {
    pub(super) fn operation(&self) -> &Operation {
        &self.operation
    }
    pub(super) fn calendar(&self) -> &str {
        self.binding.calendar()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Outcome {
    Applied,
    Conflict,
    Failed,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Completion {
    Show(Outcome),
    /// Don't reveal the provider response to a caller whose grant changed in flight.
    NoLongerAuthorized,
    /// E.g. duplicate reply or a reply for an earlier operation.
    Stale,
}

struct Pending {
    request: Request,
    dispatched: bool,
}

#[derive(Default)]
pub(super) struct Sync {
    sequence: u64,
    read: Option<Pending>,
    write: Option<Pending>,
    uncertain_write: Option<Request>,
}

impl Sync {
    /// Admission is separate from dispatch: a future adapter must run `dispatch`
    /// at the last cancellable point, under the same host serialization as revocation.
    pub(super) fn begin(
        &mut self,
        connection: &Connection,
        grant: &Grant,
        caller: Caller<'_>,
        calendar: &str,
        operation: Operation,
    ) -> Option<Request> {
        if !operation.has_precondition() {
            return None;
        }
        let binding = grant.authorize(
            connection.ready_session()?,
            caller,
            calendar,
            operation.access(),
        )?;
        let slot = match operation.access() {
            Access::Read => &mut self.read,
            Access::Edit if self.uncertain_write.is_none() => &mut self.write,
            Access::Edit => return None,
        };
        if slot.is_some() {
            return None;
        }
        self.sequence = self
            .sequence
            .checked_add(1)
            .expect("calendar operation counter exhausted");
        let request = Request {
            sequence: self.sequence,
            binding: binding.clone(),
            operation,
        };
        *slot = Some(Pending {
            request: request.clone(),
            dispatched: false,
        });
        Some(request)
    }

    fn slot(&mut self, request: &Request) -> &mut Option<Pending> {
        match request.operation.access() {
            Access::Read => &mut self.read,
            Access::Edit => &mut self.write,
        }
    }

    pub(super) fn dispatch(
        &mut self,
        connection: &Connection,
        grant: &Grant,
        request: &Request,
    ) -> bool {
        let Some(pending) = self.slot(request).as_mut() else {
            return false;
        };
        if pending.request != *request
            || pending.dispatched
            || !grant.still_current(&request.binding, connection.ready_session())
        {
            return false;
        }
        pending.dispatched = true;
        true
    }

    pub(super) fn cancel_unsent(&mut self, request: &Request) -> bool {
        self.settle(request, false)
    }

    fn settle(&mut self, request: &Request, dispatched: bool) -> bool {
        let slot = self.slot(request);
        if !slot
            .as_ref()
            .is_some_and(|p| p.request == *request && p.dispatched == dispatched)
        {
            return false;
        }
        *slot = None;
        true
    }

    pub(super) fn complete(
        &mut self,
        connection: &Connection,
        grant: &Grant,
        request: &Request,
        outcome: Outcome,
    ) -> Completion {
        if !self.settle(request, true) {
            return Completion::Stale;
        }
        if outcome == Outcome::Unknown && request.operation.access() == Access::Edit {
            self.uncertain_write = Some(request.clone());
        }
        if !grant.still_current(&request.binding, connection.current_session()) {
            return Completion::NoLongerAuthorized;
        }
        Completion::Show(outcome)
    }

    /// Only a verified result for this operation can clear the block. The live adapter
    /// will reconcile via a host-side read, not accept a widget's assertion or auto-retry.
    pub(super) fn reconcile(
        &mut self,
        connection: &Connection,
        grant: &Grant,
        request: &Request,
        outcome: Outcome,
    ) -> bool {
        if outcome == Outcome::Unknown
            || self.uncertain_write.as_ref() != Some(request)
            || !grant.still_current(&request.binding, connection.ready_session())
        {
            return false;
        }
        self.uncertain_write = None;
        true
    }
}
