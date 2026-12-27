use super::*;

fn key(service: Service, account: &str, widget: &str, resource: Resource) -> Key {
    Key {
        account: Account {
            service,
            subject: account.into(),
        },
        widget: widget.into(),
        resource,
    }
}

#[test]
fn gmail_multiple_accounts_and_services_are_independent() {
    let mut broker = Broker::default();
    let personal = key(Service::Gmail, "personal", "inbox", Resource::Inbox);
    let work = key(Service::Gmail, "work", "work-inbox", Resource::Inbox);
    let tasks = key(
        Service::Tasks,
        "personal",
        "todo",
        Resource::TaskList("list-id".into()),
    );
    assert!(!broker.connect(
        personal.account.clone(),
        &[Scope::GmailHeaders, Scope::TasksRead]
    ));
    for (key, scope) in [
        (&personal, Scope::GmailHeaders),
        (&work, Scope::GmailHeaders),
        (&tasks, Scope::TasksRead),
    ] {
        assert!(broker.connect(key.account.clone(), &[scope]));
        assert!(broker.grant(key.clone(), &[Capability::View]));
    }
    let inbox = || Request::Gmail(gmail::Action::List(gmail::Inbox::Recent));
    assert!(broker
        .plan(&work, Caller::Widget("inbox"), inbox())
        .is_none());
    assert!(broker.plan(&personal, Caller::Untrusted, inbox()).is_none());
    assert!(broker
        .plan(&tasks, Caller::Widget("todo"), inbox())
        .is_none());
    let plan = broker
        .plan(&personal, Caller::Widget("inbox"), inbox())
        .unwrap();
    let sent = broker.dispatch(plan).unwrap();
    broker.disconnect(&personal.account);
    assert!(!broker.may_deliver(sent));
    assert!(broker
        .plan(&work, Caller::Widget("work-inbox"), inbox())
        .is_some());
    assert!(broker
        .plan(
            &tasks,
            Caller::Widget("todo"),
            Request::Tasks(tasks::Action::List {
                include_completed: false
            })
        )
        .is_some());
}

#[test]
fn gmail_view_filters_are_gets_and_inbox_changes_require_matching_scope_and_confirmation() {
    use gmail::{Action, Inbox};
    let mut broker = Broker::default();
    let key = key(Service::Gmail, "mail", "inbox", Resource::Inbox);
    assert!(broker.connect(key.account.clone(), &[Scope::GmailHeaders]));
    assert!(broker.grant(
        key.clone(),
        &[
            Capability::View,
            Capability::Modify,
            Capability::Filter,
            Capability::Content
        ]
    ));
    let plan = |broker: &Broker, caller, action| broker.plan(&key, caller, Request::Gmail(action));
    for (filter, expected) in [
        (Inbox::Unread, "UNREAD"),
        (Inbox::Important, "IMPORTANT"),
        (Inbox::Starred, "STARRED"),
    ] {
        let read = plan(&broker, Caller::Widget("inbox"), Action::List(filter)).unwrap();
        assert_eq!(read.route.method, Method::Get);
        assert_eq!(read.route.url.host_str(), Some("gmail.googleapis.com"));
        assert_eq!(read.route.url.path(), "/gmail/v1/users/me/messages");
        assert!(read
            .route
            .url
            .query_pairs()
            .any(|(k, v)| k == "labelIds" && v == expected));
        assert!(!read.route.url.query_pairs().any(|(k, _)| k == "q"));
        assert!(read.route.body.is_none());
    }
    let headers = plan(
        &broker,
        Caller::Widget("inbox"),
        Action::Headers("message-id"),
    )
    .unwrap();
    assert!(headers
        .route
        .url
        .query_pairs()
        .any(|(k, v)| k == "format" && v == "metadata"));
    let label = || Action::ApplyLabel {
        message: "message-id",
        label: "STARRED",
        apply: true,
    };
    let filter = || Action::CreateSenderFilter {
        sender: "boss@example.invalid",
        label: "Label_50",
    };
    assert!(plan(&broker, Caller::Confirmed("inbox"), label()).is_none());
    assert!(plan(&broker, Caller::Confirmed("inbox"), filter()).is_none());
    assert!(plan(
        &broker,
        Caller::Confirmed("inbox"),
        Action::PlainBody("message-id")
    )
    .is_none());

    assert!(broker.connect(
        key.account.clone(),
        &[Scope::GmailRead, Scope::GmailModify, Scope::GmailFilters]
    ));
    assert!(
        plan(&broker, Caller::Confirmed("inbox"), filter()).is_none(),
        "reconnecting does not restore widget grants"
    );
    assert!(broker.grant(
        key.clone(),
        &[
            Capability::View,
            Capability::Modify,
            Capability::Filter,
            Capability::Content
        ]
    ));
    assert!(plan(&broker, Caller::Widget("inbox"), label()).is_none());
    assert!(plan(
        &broker,
        Caller::Widget("inbox"),
        Action::PlainBody("message-id")
    )
    .is_none());
    let message = plan(
        &broker,
        Caller::Confirmed("inbox"),
        Action::PlainBody("message-id"),
    )
    .unwrap();
    assert!(message
        .route
        .url
        .query_pairs()
        .any(|(k, v)| k == "fields" && !v.contains("attachment")));
    let change = plan(&broker, Caller::Confirmed("inbox"), label()).unwrap();
    assert_eq!(change.route.method, Method::Post);
    assert_eq!(change.route.body.unwrap()["addLabelIds"][0], "STARRED");
    let make_filter = plan(&broker, Caller::Confirmed("inbox"), filter()).unwrap();
    assert_eq!(
        make_filter.route.url.path(),
        "/gmail/v1/users/me/settings/filters"
    );
    assert_eq!(
        make_filter.route.body.unwrap()["action"],
        serde_json::json!({"addLabelIds": ["Label_50"]})
    );
    assert!(plan(
        &broker,
        Caller::Confirmed("inbox"),
        Action::Headers("../settings/filters")
    )
    .is_none());
}

#[test]
fn tasks_filters_and_writes_are_limited_to_the_selected_list() {
    use tasks::Action;
    let mut broker = Broker::default();
    let key = key(
        Service::Tasks,
        "tasks",
        "todo",
        Resource::TaskList("work-items".into()),
    );
    assert!(broker.connect(key.account.clone(), &[Scope::TasksWrite]));
    assert!(broker.grant(key.clone(), &[Capability::View, Capability::Modify]));
    let plan = |caller, action| broker.plan(&key, caller, Request::Tasks(action));
    let list = plan(
        Caller::Widget("todo"),
        Action::List {
            include_completed: false,
        },
    )
    .unwrap();
    assert_eq!(list.route.url.host_str(), Some("tasks.googleapis.com"));
    assert_eq!(list.route.url.path(), "/tasks/v1/lists/work-items/tasks");
    assert!(list
        .route
        .url
        .query_pairs()
        .any(|(k, v)| k == "showCompleted" && v == "false"));
    for (action, method) in [
        (Action::Create { title: "One" }, Method::Post),
        (
            Action::Rename {
                task: "one",
                title: "Two",
            },
            Method::Patch,
        ),
        (
            Action::Complete {
                task: "one",
                completed: true,
            },
            Method::Patch,
        ),
        (Action::Delete { task: "one" }, Method::Delete),
    ] {
        let request = plan(Caller::Confirmed("todo"), action).unwrap();
        assert_eq!(request.route.method, method);
        assert!(request
            .route
            .url
            .path()
            .starts_with("/tasks/v1/lists/work-items/tasks"));
    }
    assert!(plan(Caller::Widget("todo"), Action::Delete { task: "one" }).is_none());
    assert!(plan(
        Caller::Confirmed("todo"),
        Action::Delete {
            task: "%2Fother-list"
        }
    )
    .is_none());
}

#[test]
fn drive_access_is_file_specific_and_revocation_is_per_grant() {
    use drive::Action;
    let mut broker = Broker::default();
    let file = key(
        Service::Drive,
        "drive",
        "project",
        Resource::PickedFile("approved-file".into()),
    );
    let second = Key {
        widget: "overview".into(),
        ..file.clone()
    };
    let other = Key {
        resource: Resource::PickedFile("other-file".into()),
        ..file.clone()
    };
    assert!(broker.connect(file.account.clone(), &[Scope::DriveFile]));
    assert!(broker.grant(
        file.clone(),
        &[Capability::View, Capability::Content, Capability::Modify]
    ));
    assert!(broker.grant(second.clone(), &[Capability::View]));
    let read = || Request::Drive(Action::Metadata);
    assert!(broker
        .plan(&other, Caller::Widget("project"), read())
        .is_none());
    let first = broker
        .plan(&file, Caller::Widget("project"), read())
        .unwrap();
    assert_eq!(
        first.route.url.as_str().split('?').next(),
        Some("https://www.googleapis.com/drive/v3/files/approved-file")
    );
    assert!(broker
        .plan(
            &file,
            Caller::Widget("project"),
            Request::Drive(Action::Download)
        )
        .is_none());
    for action in [
        Action::Download,
        Action::ExportText,
        Action::Rename { name: "New title" },
    ] {
        assert!(broker
            .plan(&file, Caller::Confirmed("project"), Request::Drive(action))
            .is_some());
    }
    broker.revoke(&file);
    assert!(broker.dispatch(first).is_none());
    assert!(broker
        .plan(&second, Caller::Widget("overview"), read())
        .is_some());
    assert_eq!(
        Scope::DriveFile.name(),
        "https://www.googleapis.com/auth/drive.file"
    );
    assert_eq!(
        Scope::GmailFilters.name(),
        "https://www.googleapis.com/auth/gmail.settings.basic"
    );
}
