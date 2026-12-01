// Times on to-dos: read from what's written, understood from how you'd say it, and said
// back the way you'd say it. Written at the end of a to-do, in words Luna, you and the
// agents can all read (Luna's reminders read the same: see reminders.rs):
//
//   (by 2026-12-05 17:00)   that day, at that time
//   (by 2026-12-05)         some time that day
//   (by 17:00)              today; in an everyday tab, every day
window.When = (() => {
  const BY = /\s*\(by ([^)]+)\)\s*$/;
  const pad = (n) => String(n).padStart(2, "0");
  const ymd = (d) => `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
  const hm = (d) => `${pad(d.getHours())}:${pad(d.getMinutes())}`;
  const dayOf = (d) => new Date(d.getFullYear(), d.getMonth(), d.getDate());
  const plusDays = (d, n) => new Date(d.getFullYear(), d.getMonth(), d.getDate() + n);
  const DAYS = ["sun", "mon", "tue", "wed", "thu", "fri", "sat"];
  const MONTHS = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"];

  // when a written time is: { at, allDay }
  function read(by, now = new Date()) {
    let m = /^(\d{4})-(\d\d)-(\d\d)(?: (\d\d):(\d\d))?$/.exec(by);
    if (m) return { at: new Date(+m[1], m[2] - 1, +m[3], +(m[4] || 0), +(m[5] || 0)), allDay: !m[4] };
    m = /^(\d\d):(\d\d)$/.exec(by);
    if (m) return { at: new Date(now.getFullYear(), now.getMonth(), now.getDate(), +m[1], +m[2]), allDay: false };
    return null;
  }
  // a to-do's words, and its time (if it has one it can read)
  function split(todo, now) {
    const m = BY.exec(todo), when = m && read(m[1], now);
    return when ? { words: todo.slice(0, m.index), by: m[1], when } : { words: todo, by: "", when: null };
  }
  const write = (words, by) => (by ? `${words} (by ${by})` : words);

  // "5pm", "noon", "17:30", "at 9": the hours and minutes, or null
  function clockOf(s) {
    if (s === "noon" || s === "midday") return [12, 0];
    if (s === "midnight") return [23, 59];
    let m = /^(\d{1,2})(?::(\d\d))?\s*(am|pm)$/.exec(s);
    if (m && +m[1] >= 1 && +m[1] <= 12) return [(+m[1] % 12) + (m[3] === "pm" ? 12 : 0), +(m[2] || 0)];
    m = /^(\d{1,2}):(\d\d)$/.exec(s);
    if (m && +m[1] < 24 && +m[2] < 60) return [+m[1], +m[2]];
    return null;
  }
  // "today", "tomorrow", "friday", "next fri", "dec 5", "5 december", "2026-12-05": the day
  function dayFrom(s, now) {
    if (s === "today" || s === "tonight") return dayOf(now);
    if (s === "tomorrow") return plusDays(dayOf(now), 1);
    let m = /^(next )?(sun|mon|tue|wed|thu|fri|sat)[a-z]*$/.exec(s);
    if (m) {
      const ahead = (DAYS.indexOf(m[2]) - now.getDay() + 7) % 7;
      return plusDays(dayOf(now), ahead === 0 && m[1] ? 7 : ahead);
    }
    m = /^(\d{1,2})(?:st|nd|rd|th)? ([a-z]{3})[a-z]*$/.exec(s) || /^([a-z]{3})[a-z]* (\d{1,2})(?:st|nd|rd|th)?$/.exec(s);
    if (m) {
      const [d, mon] = /^\d/.test(m[1]) ? [+m[1], m[2]] : [+m[2], m[1]];
      const month = MONTHS.indexOf(mon);
      if (month < 0 || d < 1 || d > 31) return null;
      const that = new Date(now.getFullYear(), month, d);
      return that < dayOf(now) ? new Date(now.getFullYear() + 1, month, d) : that;
    }
    m = /^(\d{4})-(\d\d)-(\d\d)$/.exec(s);
    return m ? new Date(+m[1], m[2] - 1, +m[3]) : null;
  }

  // What you typed, understood: "Call Sam by 5pm" -> { words: "Call Sam", by: "2026-12-01 17:00" }.
  // "by …", "at …", "due …" or "in …" at the end; in an everyday tab, a time alone stays a
  // time of day. Anything it doesn't understand is left as words.
  function understand(text, everyDay, now = new Date()) {
    const said = split(text, now);
    if (said.when) return said;
    const m = /\s+(by|at|due|in)\s+(.+)$/i.exec(text);
    if (!m) return { words: text, by: "" };
    const by = phrase(m[1].toLowerCase(), m[2].trim().toLowerCase(), everyDay, now);
    return by ? { words: text.slice(0, m.index).trim(), by } : { words: text, by: "" };
  }
  function phrase(word, s, everyDay, now) {
    if (word === "in") {
      const m = /^(an?|\d+) ?(m|mins?|minutes?|h|hrs?|hours?)$/.exec(s);
      if (!m) return null;
      const n = /^an?$/.test(m[1]) ? 1 : +m[1];
      const at = new Date(now.getTime() + n * (m[2][0] === "h" ? 3600e3 : 60e3));
      return everyDay ? hm(at) : `${ymd(at)} ${hm(at)}`;
    }
    // a time at the end ("friday 5pm", "5pm"), and a day before it ("friday", "")
    const m = /^(.*?)\s*(noon|midday|midnight|\d{1,2}(?::\d\d)?\s*(?:am|pm)|\d{1,2}:\d\d)$/.exec(s);
    const clock = m ? clockOf(m[2]) : null;
    const rest = m && clock ? m[1].trim() : s;
    const day = rest ? dayFrom(rest, now) : clock ? dayOf(now) : null;
    if (!day) return null;
    const time = clock || (rest === "tonight" ? [20, 0] : null);
    if (!time) return ymd(day); // a whole day
    if (everyDay && (!rest || rest === "today")) return `${pad(time[0])}:${pad(time[1])}`;
    const at = new Date(day.getFullYear(), day.getMonth(), day.getDate(), time[0], time[1]);
    // a time alone that's already gone today: tomorrow's
    if (!rest && at < now) at.setDate(at.getDate() + 1);
    return `${ymd(at)} ${hm(at)}`;
  }

  // Said back: "5pm", "Tomorrow 9am", "Fri 5pm", "5 Dec"; and how near it is.
  function clockText(d) {
    const h = d.getHours() % 12 || 12, ampm = d.getHours() < 12 ? "am" : "pm";
    return d.getMinutes() ? `${h}:${pad(d.getMinutes())}${ampm}` : `${h}${ampm}`;
  }
  function label(when, now = new Date()) {
    const days = Math.round((dayOf(when.at) - dayOf(now)) / 864e5);
    const day = days === 0 ? "Today" : days === 1 ? "Tomorrow" : days === -1 ? "Yesterday" : days > 1 && days < 7 ? when.at.toLocaleDateString("en-GB", { weekday: "short" }) : when.at.toLocaleDateString("en-GB", { day: "numeric", month: "short" });
    if (when.allDay) return day;
    return days === 0 ? clockText(when.at) : `${day} ${clockText(when.at)}`;
  }
  // "late" (its time has gone), "soon" (within the hour), or ""
  function near(when, now = new Date()) {
    const end = when.allDay ? plusDays(when.at, 1) : when.at;
    if (now >= end) return "late";
    return !when.allDay && end - now < 3600e3 ? "soon" : "";
  }

  // Quick choices for a new to-do's time (in an everyday tab: times of day).
  function choices(everyDay, now = new Date()) {
    const at = (d, h, m = 0) => new Date(d.getFullYear(), d.getMonth(), d.getDate(), h, m);
    if (everyDay) return [["Morning", "09:00"], ["Midday", "12:00"], ["Evening", "18:00"]];
    const hour = new Date(now.getTime() + 3600e3);
    const evening = now.getHours() < 17 ? at(now, 18) : at(plusDays(now, 1), 18);
    return [
      ["In an hour", `${ymd(hour)} ${hm(hour)}`],
      [now.getHours() < 17 ? "This evening" : "Tomorrow evening", `${ymd(evening)} ${hm(evening)}`],
      ["Tomorrow morning", `${ymd(plusDays(now, 1))} 09:00`],
    ];
  }
  // a picked date and time ("2026-12-05T17:00" from a picker, or "17:00") as it's written
  const picked = (v) => v.replace("T", " ");

  return { split, write, understand, label, near, choices, picked, read };
})();
