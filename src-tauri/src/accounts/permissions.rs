//! Everything a widget can be allowed to do with an account, in one list. All of it is off at first.
//!
//! To add something ("see your calendar"), add it to `Can` and to `ALL`: signing in, asking for
//! the least that covers it, saving it, and its switch in Settings then work by themselves. What
//! it does goes beside google_connections/inbox.rs, which does the same for mail. A new provider
//! adds its own names for the rights here.
use super::Provider;
use serde::{Deserialize, Serialize};

/// (Saved by `id`, so the order here is free to change.)
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Can {
    MailSee,
    MailOpen,
    MailSend,
    MailDelete,
    MailChange,
    CalendarSee,
    CalendarChange,
    CalendarDelete,
    TasksSee,
    TasksChange,
    TasksDelete,
}

pub(crate) struct Permission {
    pub(crate) can: Can,
    /// Its service, then what it does.
    pub(crate) id: &'static str,
    /// The heading its switch is under.
    pub(crate) service: &'static str,
    pub(crate) name: &'static str,
    pub(crate) words: &'static str,
    /// Allowed along with it: it's no use without.
    pub(crate) needs: Option<Can>,
    /// The rights that cover it, at each provider that has such a thing: the narrowest first.
    rights: &'static [(Provider, &'static [&'static str])],
    /// Asked for as well, wherever it has one of those.
    with: &'static [&'static str],
}

const GMAIL_LIST: &str = "https://www.googleapis.com/auth/gmail.metadata";
const GMAIL_READ: &str = "https://www.googleapis.com/auth/gmail.readonly";
const GMAIL_SEND: &str = "https://www.googleapis.com/auth/gmail.send";
const GMAIL_CHANGE: &str = "https://www.googleapis.com/auth/gmail.modify";
const CALENDAR_EVENTS: &str = "https://www.googleapis.com/auth/calendar.events.owned.readonly";
const CALENDAR_CHANGE: &str = "https://www.googleapis.com/auth/calendar.events.owned";
/// (only their names, for you to choose from)
const CALENDAR_LIST: &str = "https://www.googleapis.com/auth/calendar.calendarlist.readonly";

const TASKS_READ: &str = "https://www.googleapis.com/auth/tasks.readonly";
const TASKS_CHANGE: &str = "https://www.googleapis.com/auth/tasks";

pub(crate) const ALL: &[Permission] = &[
    Permission {
        can: Can::MailSee, id: "mail.see", service: "Email", name: "See your inbox",
        words: "Who wrote, the subject and when, also in your other folders", needs: None,
        rights: &[(Provider::Google, &[GMAIL_LIST, GMAIL_READ, GMAIL_CHANGE]), (Provider::Microsoft, &["Mail.ReadBasic", "Mail.Read", "Mail.ReadWrite"])], with: &[],
    },
    Permission {
        can: Can::MailOpen, id: "mail.open", service: "Email", name: "Open emails",
        words: "Read one you click, save its files, and search", needs: Some(Can::MailSee),
        rights: &[(Provider::Google, &[GMAIL_READ, GMAIL_CHANGE]), (Provider::Microsoft, &["Mail.Read", "Mail.ReadWrite"])], with: &[],
    },
    Permission {
        can: Can::MailSend, id: "mail.send", service: "Email", name: "Send emails",
        words: "Luna shows you each one first", needs: None,
        rights: &[(Provider::Google, &[GMAIL_SEND, GMAIL_CHANGE]), (Provider::Microsoft, &["Mail.Send"])], with: &[],
    },
    Permission {
        can: Can::MailChange, id: "mail.change", service: "Email", name: "Sort emails",
        words: "Mark as read, star, archive and move them", needs: Some(Can::MailSee),
        rights: &[(Provider::Google, &[GMAIL_CHANGE]), (Provider::Microsoft, &["Mail.ReadWrite"])], with: &[],
    },
    Permission {
        can: Can::MailDelete, id: "mail.delete", service: "Email", name: "Delete emails",
        words: "To the trash. Luna asks you each time", needs: Some(Can::MailSee),
        rights: &[(Provider::Google, &[GMAIL_CHANGE]), (Provider::Microsoft, &["Mail.ReadWrite"])], with: &[],
    },
    Permission {
        can: Can::CalendarSee, id: "calendar.see", service: "Calendar", name: "See your events",
        words: "Titles, times, places and notes in the calendars you choose", needs: None,
        rights: &[(Provider::Google, &[CALENDAR_EVENTS, CALENDAR_CHANGE])], with: &[CALENDAR_LIST],
    },
    Permission {
        can: Can::CalendarChange, id: "calendar.change", service: "Calendar", name: "Add and edit events",
        words: "Also move them to another of these calendars", needs: Some(Can::CalendarSee),
        rights: &[(Provider::Google, &[CALENDAR_CHANGE])], with: &[],
    },
    Permission {
        can: Can::CalendarDelete, id: "calendar.delete", service: "Calendar", name: "Delete events",
        words: "Luna asks you each time", needs: Some(Can::CalendarSee),
        rights: &[(Provider::Google, &[CALENDAR_CHANGE])], with: &[],
    },
    Permission {
        can: Can::TasksSee, id: "tasks.see", service: "Tasks", name: "See your tasks",
        words: "Titles, notes and dates in the lists you choose", needs: None,
        rights: &[(Provider::Google, &[TASKS_READ, TASKS_CHANGE])], with: &[],
    },
    Permission {
        can: Can::TasksChange, id: "tasks.change", service: "Tasks", name: "Add and edit tasks",
        words: "Also complete, move and reorder them, and add or rename lists", needs: Some(Can::TasksSee),
        rights: &[(Provider::Google, &[TASKS_CHANGE])], with: &[],
    },
    Permission {
        can: Can::TasksDelete, id: "tasks.delete", service: "Tasks", name: "Delete tasks",
        words: "Also whole lists. Luna asks you each time", needs: Some(Can::TasksSee),
        rights: &[(Provider::Google, &[TASKS_CHANGE])], with: &[],
    },
];

impl Permission {
    /// Empty: this provider has no such thing.
    pub(crate) fn rights(&self, provider: Provider) -> &'static [&'static str] {
        match self.rights.iter().find(|(p, _)| *p == provider) {
            Some((_, rights)) => *rights,
            None => &[],
        }
    }
    fn covered(&self, provider: Provider, given: &[&str]) -> bool {
        self.rights(provider).iter().any(|r| given.contains(r)) && self.with.iter().all(|r| given.contains(r))
    }
}

/// What you allow: for an account, the most any widget may do with it; for a widget, its part.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(from = "Vec<String>", into = "Vec<String>")]
pub(crate) struct May(u64);

/// (one this Luna doesn't know, from a newer one, allows nothing)
impl From<Vec<String>> for May {
    fn from(ids: Vec<String>) -> Self {
        ALL.iter().filter(|p| ids.iter().any(|id| id == p.id)).fold(Self::default(), |may, p| may.and(p.can))
    }
}
impl From<May> for Vec<String> {
    fn from(may: May) -> Self { may.each().map(|p| p.id.to_string()).collect() }
}

impl May {
    pub(crate) fn of(some: &[Can]) -> Self { some.iter().fold(Self::default(), |may, can| may.and(*can)) }
    pub(crate) fn and(self, can: Can) -> Self { Self(self.0 | 1 << can as u64) }
    pub(crate) fn has(self, can: Can) -> bool { self.0 & (1 << can as u64) != 0 }
    pub(crate) fn none(self) -> bool { self.0 == 0 }
    pub(crate) fn or(self, other: Self) -> Self { Self(self.0 | other.0) }
    pub(crate) fn both(self, other: Self) -> Self { Self(self.0 & other.0) }
    pub(crate) fn within(self, other: Self) -> bool { self.0 & !other.0 == 0 }
    pub(crate) fn each(self) -> impl Iterator<Item = &'static Permission> { ALL.iter().filter(move |p| self.has(p.can)) }
    /// With what each of them needs.
    pub(crate) fn sound(self) -> Self {
        let more = self.each().filter_map(|p| p.needs).fold(self, Self::and);
        if more == self { self } else { more.sound() }
    }

    /// The fewest rights that cover all of it. A right that another one here covers is left out:
    /// beside its narrowest right, Gmail gives no emails at all.
    pub(crate) fn rights(self, provider: Provider) -> Vec<&'static str> {
        let mut ask: Vec<&'static str> = vec![];
        for p in self.each() {
            let Some(first) = p.rights(provider).first() else { continue };
            for right in std::iter::once(first).chain(p.with) {
                if !ask.contains(right) { ask.push(*right); }
            }
        }
        for right in ask.clone() {
            let others: Vec<_> = ask.iter().copied().filter(|r| *r != right).collect();
            if self.each().all(|p| p.covered(provider, &others)) { ask = others; }
        }
        ask
    }

    /// Everything these rights could be used for.
    pub(crate) fn from_rights(provider: Provider, given: &[&str]) -> Self {
        ALL.iter().filter(|p| p.covered(provider, given)).fold(Self::default(), |may, p| may.and(p.can))
    }
}

/// Is it a right Luna ever asks for?
pub(crate) fn known(provider: Provider, right: &str) -> bool {
    ALL.iter().any(|p| { let theirs = p.rights(provider); theirs.contains(&right) || (!theirs.is_empty() && p.with.contains(&right)) })
}

/// For Settings: every switch there is, and where.
pub(crate) fn catalogue() -> serde_json::Value {
    ALL.iter().map(|p| serde_json::json!({ "id": p.id, "service": p.service, "name": p.name, "words": p.words,
        "needs": p.needs.and_then(|can| ALL.iter().find(|p| p.can == can)).map(|p| p.id),
        "providers": p.rights.iter().map(|(provider, _)| provider.id()).collect::<Vec<_>>() })).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use Can::*;

    #[test]
    fn the_list_holds_together() {
        for (n, p) in ALL.iter().enumerate() {
            assert!(ALL.iter().skip(n + 1).all(|q| q.id != p.id && q.can != p.can), "{} is there twice", p.id);
            assert!(!p.rights.is_empty() && p.rights.iter().all(|(_, r)| !r.is_empty()), "{}", p.id);
            assert!(!p.name.is_empty() && !p.words.is_empty() && !p.service.is_empty() && p.id.contains('.'));
            for (provider, _) in p.rights {
                // allowed alone, it gets what covers it and what it needs
                let may = May::of(&[p.can]).sound();
                assert!(may.within(May::from_rights(*provider, &may.rights(*provider))), "{}", p.id);
            }
        }
        assert!(May::default().each().next().is_none() && May::default().rights(Provider::Google).is_empty());
    }

    #[test]
    fn only_the_least_is_asked_for() {
        let ask = |some: &[Can], provider| May::of(some).sound().rights(provider);
        assert_eq!(ask(&[MailSee], Provider::Google), [GMAIL_LIST]);
        assert_eq!(ask(&[MailOpen], Provider::Google), [GMAIL_READ]);
        assert_eq!(ask(&[MailSee, MailSend], Provider::Google), [GMAIL_LIST, GMAIL_SEND]);
        assert_eq!(ask(&[MailSend], Provider::Google), [GMAIL_SEND]);
        assert_eq!(ask(&[MailOpen, MailSend, MailDelete], Provider::Google), [GMAIL_CHANGE]);
        assert_eq!((ask(&[MailChange], Provider::Google), ask(&[MailChange], Provider::Microsoft)), (vec![GMAIL_CHANGE], vec!["Mail.ReadWrite"]));
        assert_eq!(ask(&[MailOpen], Provider::Microsoft), ["Mail.Read"]);
        assert_eq!(ask(&[MailOpen, MailSend, MailDelete], Provider::Microsoft), ["Mail.Send", "Mail.ReadWrite"]);
        assert!(!May::from_rights(Provider::Microsoft, &["Mail.ReadWrite"]).has(MailSend));
        // a calendar takes both of its rights; neither is any use for mail, nor the other way round
        assert_eq!(ask(&[CalendarSee], Provider::Google), [CALENDAR_EVENTS, CALENDAR_LIST]);
        assert_eq!(ask(&[MailSee, CalendarSee], Provider::Google), [GMAIL_LIST, CALENDAR_EVENTS, CALENDAR_LIST]);
        assert_eq!(ask(&[CalendarChange], Provider::Google), [CALENDAR_LIST, CALENDAR_CHANGE]);
        assert_eq!(ask(&[CalendarDelete], Provider::Google), [CALENDAR_LIST, CALENDAR_CHANGE]);
        assert!(May::from_rights(Provider::Google, &[CALENDAR_EVENTS]).none() && May::from_rights(Provider::Google, &[CALENDAR_LIST]).none());
        assert!(!May::from_rights(Provider::Google, &[GMAIL_CHANGE]).has(CalendarSee));
        assert!(known(Provider::Google, CALENDAR_LIST) && !known(Provider::Microsoft, CALENDAR_LIST));
        assert!(ask(&[CalendarSee], Provider::Microsoft).is_empty());
        assert_eq!(ask(&[TasksSee], Provider::Google), [TASKS_READ]);
        assert!(ask(&[TasksSee], Provider::Microsoft).is_empty());
        assert_eq!(May::from_rights(Provider::Google, &[TASKS_READ]), May::of(&[TasksSee]));
        assert_eq!(ask(&[TasksChange], Provider::Google), [TASKS_CHANGE]);
        assert_eq!(ask(&[TasksSee, TasksDelete], Provider::Google), [TASKS_CHANGE]);
    }

    #[test]
    fn it_is_saved_by_name_and_an_unknown_one_allows_nothing() {
        let may = May::of(&[MailDelete, MailSee]);
        assert_eq!(serde_json::to_value(may).unwrap(), serde_json::json!(["mail.see", "mail.delete"]));
        assert_eq!(serde_json::from_value::<May>(serde_json::json!(["mail.delete", "mail.see", "mail.everything"])).unwrap(), may);
        assert_eq!(May::of(&[MailOpen]).sound(), May::of(&[MailSee, MailOpen]));
        assert!(May::of(&[MailSee]).within(may) && !may.within(May::of(&[MailSee])));
    }
}
