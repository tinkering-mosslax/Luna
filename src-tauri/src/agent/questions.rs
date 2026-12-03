//! When the agent asks you something: Pi's extensions (a choice, yes or no, some words),
//! Claude Code's AskUserQuestion, an ACP agent's form or link. Each becomes one kind of
//! question in the chat, with fields Luna knows how to show:
//!
//! `{key, label, kind, options?: [{value, label, detail}], value?, placeholder?, url?, other?}`
//! where `kind` is "choice", "multi", "yesno", "text", "long", "number" or "link". Your
//! answer comes back as `{key: value}` and goes to the agent in its own words.

use super::*;

impl Agent {
    /// Put a question to you; `how` says how to answer it, for its agent.
    fn ask_you(&self, g: &mut Inner, key: String, title: &str, message: &str, fields: Vec<Value>, how: Value) {
        g.questions.insert(key.clone(), how);
        self.push(g, "question", title.to_string(), json!({ "questionId": key, "status": "pending", "message": message, "fields": fields }));
        g.streaming = None;
        if !g.seen() {
            g.unread = true;
        }
        self.emit_status(g);
    }

    /// The shown chat's question (only the Unix fake-agent tests answer this way).
    #[cfg(all(test, unix))]
    pub fn answer_question(&self, id: &str, answer: Option<Value>) -> Result<(), String> {
        self.answer_question_in(None, id, answer)
    }

    /// Answer a question in one open chat. No chat ID means the shown chat;
    /// no answer means the question was skipped.
    pub fn answer_question_in(&self, chat: Option<u64>, id: &str, answer: Option<Value>) -> Result<(), String> {
        let mut g = lock(&self.inner);
        if !g.enter(chat) {
            return Err(CLOSED.into());
        }
        let result = self.answer_question_here(&mut g, id, answer);
        g.leave();
        result
    }

    fn answer_question_here(&self, g: &mut Inner, id: &str, answer: Option<Value>) -> Result<(), String> {
        let how = g.questions.remove(id).ok_or("That question has already been answered or is no longer needed.")?;
        let a = answer.clone().unwrap_or(Value::Null);
        match how["by"].as_str().unwrap_or("") {
            "pi" => {
                let mut r = json!({ "type": "extension_ui_response", "id": how["id"] });
                match (&answer, how["method"].as_str()) {
                    (None, _) => r["cancelled"] = json!(true),
                    (Some(_), Some("confirm")) => r["confirmed"] = json!(a["answer"].as_bool().unwrap_or(false)),
                    (Some(_), _) => r["value"] = a["answer"].clone(),
                }
                write_line(g, &r)?;
            }
            "claude" => {
                let rid = how["requestId"].as_str().unwrap_or("").to_string();
                let response = match &answer {
                    None => json!({ "behavior": "deny", "message": "The user skipped the question." }),
                    Some(a) => {
                        // its answers, by question: an option's label, several joined, or your words
                        let answers: serde_json::Map<String, Value> = a
                            .as_object()
                            .into_iter()
                            .flatten()
                            .map(|(q, v)| (q.clone(), json!(spoken(v))))
                            .collect();
                        let mut input = how["input"].clone();
                        input["answers"] = Value::Object(answers);
                        json!({ "behavior": "allow", "updatedInput": input })
                    }
                };
                write_line(g, &json!({ "type": "control_response", "response": { "subtype": "success", "request_id": rid, "response": response } }))?;
            }
            "acp" => {
                let result = match &answer {
                    None => json!({ "action": "decline" }),
                    Some(a) => {
                        if let Some(url) = how["url"].as_str() {
                            crate::util::open_with_windows(url)?;
                        }
                        let mut content = serde_json::Map::new();
                        for (k, v) in a.as_object().into_iter().flatten() {
                            // the form says what each value is; numbers go back as numbers
                            let v = match (how["numbers"].as_array().map(|n| n.iter().any(|x| x == k)), v.as_str()) {
                                (Some(true), Some(s)) => s.trim().parse::<f64>().map(|n| json!(n)).unwrap_or(v.clone()),
                                _ => v.clone(),
                            };
                            content.insert(k.clone(), v);
                        }
                        json!({ "action": "accept", "content": content })
                    }
                };
                let _ = write_line(g, &json!({ "jsonrpc": "2.0", "id": how["id"], "result": result }));
            }
            _ => return Err("Nobody is waiting for that answer.".into()),
        }
        g.last_activity = Instant::now();
        let said = answer.as_ref().and_then(|a| a.as_object()).map(|o| o.values().map(spoken).filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · "));
        if let Some(item) = g.items.iter().rev().find(|i| i.role == "question" && i.meta["questionId"] == id).map(|i| i.id) {
            self.update(g, item, |i| {
                i.meta["status"] = json!(if answer.is_some() { "answered" } else { "skipped" });
                i.meta["answer"] = json!(said.unwrap_or_default());
            });
        }
        self.emit_status(g);
        Ok(())
    }

    /// Questions still waiting when the agent finished don't need an answer any more.
    pub(super) fn expire_questions(&self, g: &mut Inner) {
        g.questions.clear();
        let open: Vec<u64> = g.items.iter().filter(|i| i.role == "question" && i.meta["status"] == "pending").map(|i| i.id).collect();
        for id in open {
            self.update(g, id, |i| i.meta["status"] = json!("expired"));
        }
    }

    /// A Pi extension's dialog: `select`, `confirm`, `input` or `editor`.
    pub(super) fn pi_question(&self, g: &mut Inner, v: &Value) {
        let method = v["method"].as_str().unwrap_or("");
        let title = v["title"].as_str().unwrap_or("Pi has a question");
        let field = match method {
            "select" => json!({ "key": "answer", "kind": "choice", "options": v["options"].as_array().into_iter().flatten().map(|o| json!({ "value": o, "label": o })).collect::<Vec<_>>() }),
            "confirm" => json!({ "key": "answer", "kind": "yesno" }),
            "input" => json!({ "key": "answer", "kind": "text", "placeholder": v["placeholder"] }),
            _ => json!({ "key": "answer", "kind": "long", "value": v["prefill"] }),
        };
        let id = v["id"].as_str().unwrap_or("").to_string();
        let how = json!({ "by": "pi", "id": id, "method": method });
        self.ask_you(g, format!("pi:{id}"), title, v["message"].as_str().unwrap_or(""), vec![field], how);
    }

    /// Claude Code's AskUserQuestion: its questions, each with its options (and your own words).
    pub(super) fn claude_question(&self, g: &mut Inner, request_id: &str, input: &Value) {
        let questions = input["questions"].as_array().cloned().unwrap_or_default();
        let fields: Vec<Value> = questions
            .iter()
            .map(|q| {
                let options: Vec<Value> = q["options"].as_array().into_iter().flatten().map(|o| json!({ "value": o["label"], "label": o["label"], "detail": o["description"] })).collect();
                let kind = if q["multiSelect"] == true { "multi" } else { "choice" };
                json!({ "key": q["question"], "label": q["question"], "kind": kind, "options": options, "other": true })
            })
            .collect();
        let title = if questions.len() == 1 { questions[0]["header"].as_str().unwrap_or("Claude has a question") } else { "Claude has a few questions" };
        let how = json!({ "by": "claude", "requestId": request_id, "input": input });
        self.ask_you(g, request_id.to_string(), title, "", fields, how);
    }

    /// An ACP agent's `elicitation/create`: a form (its schema, as fields) or a link to open.
    pub(super) fn acp_question(&self, g: &mut Inner, id: Value, p: &Value) {
        let message = p["message"].as_str().unwrap_or("").to_string();
        let mut how = json!({ "by": "acp", "id": id });
        let key = match &id {
            Value::String(s) => format!("acp:{s}"),
            other => format!("acp:{other}"),
        };
        let fields = if p["mode"] == "url" {
            how["url"] = p["url"].clone();
            vec![json!({ "key": "open", "kind": "link", "url": p["url"] })]
        } else {
            let schema = &p["requestedSchema"];
            let mut numbers = vec![];
            let fields = schema["properties"]
                .as_object()
                .into_iter()
                .flatten()
                .map(|(k, f)| {
                    let label = f["title"].as_str().or(f["description"].as_str()).unwrap_or(k);
                    let one = |o: &Value| match o {
                        Value::String(s) => json!({ "value": s, "label": s }),
                        o => json!({ "value": o["const"], "label": o["title"].as_str().or(o["const"].as_str()).unwrap_or("") }),
                    };
                    let mut field = json!({ "key": k, "label": label });
                    let choices = f["enum"].as_array().or(f["oneOf"].as_array());
                    match (f["type"].as_str(), choices) {
                        (Some("string"), Some(c)) => field.as_object_mut().map(|o| o.extend([("kind".into(), json!("choice")), ("options".into(), json!(c.iter().map(one).collect::<Vec<_>>()))])),
                        (Some("array"), _) => {
                            let items = f["items"]["enum"].as_array().or(f["items"]["anyOf"].as_array()).or(f["items"]["oneOf"].as_array());
                            field.as_object_mut().map(|o| o.extend([("kind".into(), json!("multi")), ("options".into(), json!(items.into_iter().flatten().map(one).collect::<Vec<_>>()))]))
                        }
                        (Some("boolean"), _) => field.as_object_mut().map(|o| o.extend([("kind".into(), json!("yesno"))])),
                        (Some("number" | "integer"), _) => {
                            numbers.push(k.clone());
                            field.as_object_mut().map(|o| o.extend([("kind".into(), json!("number"))]))
                        }
                        _ => field.as_object_mut().map(|o| o.extend([("kind".into(), json!("text"))])),
                    };
                    if let Some(d) = f.get("default") {
                        field["value"] = d.clone();
                    }
                    field
                })
                .collect();
            how["numbers"] = json!(numbers);
            fields
        };
        let title = g.cfg.spoken_name(&g.sel.agent) + " has a question";
        self.ask_you(g, key, &title, &message, fields, how);
    }
}

/// An answer as words: a choice, several joined, yes or no, or what you typed.
fn spoken(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Bool(b) => if *b { "Yes" } else { "No" }.into(),
        Value::Array(a) => a.iter().map(spoken).collect::<Vec<_>>().join(", "),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}
