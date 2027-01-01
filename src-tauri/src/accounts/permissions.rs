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
}

const GMAIL_LIST: &str = "https://www.googleapis.com/auth/gmail.metadata";
const GMAIL_READ: &str = "https://www.googleapis.com/auth/gmail.readonly";
const GMAIL_SEND: &str = "https://www.googleapis.com/auth/gmail.send";
const GMAIL_CHANGE: &str = "https://www.googleapis.com/auth/gmail.modify";

pub(crate) const ALL: &[Permission] = &[
    Permission {
        can: Can::MailSee, id: "mail.see", service: "Email", name: "See your inbox",
        words: "Who wrote, the subject and when", needs: None,
        rights: &[(Provider::Google, &[GMAIL_LIST, GMAIL_READ, GMAIL_CHANGE]), (Provider::Microsoft, &["Mail.ReadBasic", "Mail.Read", "Mail.ReadWrite"])],
    },
    Permission {
        can: Can::MailOpen, id: "mail.open", service: "Email", name: "Open emails",
        words: "Read the text of an email you click", needs: Some(Can::MailSee),
        rights: &[(Provider::Google, &[GMAIL_READ, GMAIL_CHANGE]), (Provider::Microsoft, &["Mail.Read", "Mail.ReadWrite"])],
    },
    Permission {
        can: Can::MailSend, id: "mail.send", service: "Email", name: "Send emails",
        words: "Luna shows you each one first", needs: None,
        rights: &[(Provider::Google, &[GMAIL_SEND, GMAIL_CHANGE]), (Provider::Microsoft, &["Mail.Send"])],
    },
    Permission {
        can: Can::MailDelete, id: "mail.delete", service: "Email", name: "Delete emails",
        words: "To the trash. Luna asks you each time", needs: Some(Can::MailSee),
        rights: &[(Provider::Google, &[GMAIL_CHANGE]), (Provider::Microsoft, &["Mail.ReadWrite"])],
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
        for right in self.each().filter_map(|p| p.rights(provider).first()) {
            if !ask.contains(right) { ask.push(*right); }
        }
        for right in ask.clone() {
            let others: Vec<_> = ask.iter().copied().filter(|r| *r != right).collect();
            if self.each().all(|p| p.rights(provider).iter().any(|r| others.contains(r))) { ask = others; }
        }
        ask
    }

    /// Everything these rights could be used for.
    pub(crate) fn from_rights(provider: Provider, given: &[&str]) -> Self {
        ALL.iter().filter(|p| p.rights(provider).iter().any(|r| given.contains(r))).fold(Self::default(), |may, p| may.and(p.can))
    }
}

/// Is it a right Luna ever asks for?
pub(crate) fn known(provider: Provider, right: &str) -> bool {
    ALL.iter().any(|p| p.rights(provider).contains(&right))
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
        assert_eq!(ask(&[MailOpen], Provider::Microsoft), ["Mail.Read"]);
        assert_eq!(ask(&[MailOpen, MailSend, MailDelete], Provider::Microsoft), ["Mail.Send", "Mail.ReadWrite"]);
        assert!(!May::from_rights(Provider::Microsoft, &["Mail.ReadWrite"]).has(MailSend));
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
