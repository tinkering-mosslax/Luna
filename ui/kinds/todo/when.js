// Times and repeats on to-dos: read from what's written, understood from how you'd say
// it, and said back the way you'd say it. Written at the end of a to-do, in words Luna,
// you and the agents can all read (Luna's reminders read the same: see reminders.rs):
//
//   (by 2026-12-05 17:00)   that day, at that time
//   (by 2026-12-05)         some time that day
//   (by 17:00)              today (on one that repeats daily: each day)
//   (every day)             it repeats: every day, every weekday, every week, every month;
//                           ticked, "(every day, done 2026-12-01)" until it's back; a
//                           month's date after the 28th keeps its day: "(every month on
//                           the 31st)" (Luna notes that: see reminders.rs)
//
// A repeat comes before a time: "Drink water (every day) (by 15:00)".
window.When = (() => {
  const BY = /\s*\(by ([^)]+)\)\s*$/;
  const EVERY = /\s*\((every (?:day|weekday|week|month))(?: (on the \d{1,2}(?:st|nd|rd|th)))?(?:, done (\d{4}-\d\d-\d\d))?\)$/i;
  // how often, as it's written and as it's called
  const REPEATS = [["", "Never"], ["every day", "Daily"], ["every weekday", "Weekdays"], ["every week", "Weekly"], ["every month", "Monthly"]];
  // ...and as you'd say it, at the end of what you type (or before its time)
  const SAID = [[/every ?day|daily|each day/, "every day"], [/every weekday|weekdays|on weekdays/, "every weekday"], [/every week|weekly|each week/, "every week"], [/every month|monthly|each month/, "every month"]];
  const SAID_AT = new RegExp(`\\s+(${SAID.map(([r]) => r.source).join("|")})(?=\\s+(?:by|at|due|in)\\s|\\s*$)`, "i");
  // a time of day stays a time of day on one that repeats daily
  const daily = (every) => every === "every day" || every === "every weekday";
  const pad = (n) => String(n).padStart(2, "0");
  const ymd = (d) => `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
  const hm = (d) => `${pad(d.getHours())}:${pad(d.getMinutes())}`;
  const dayOf = (d) => new Date(d.getFullYear(), d.getMonth(), d.getDate());
  const plusDays = (d, n) => new Date(d.getFullYear(), d.getMonth(), d.getDate() + n);
  const DAYS = ["sunday", "monday", "tuesday", "wednesday", "thursday", "friday", "saturday"];
  const MONTHS = ["january", "february", "march", "april", "may", "june", "july", "august", "september", "october", "november", "december"];
  // which day or month a word names: the whole name, or its first three letters or more
  // ("fri", "thurs", "sept"), so ordinary words that only start the same ("wedding",
  // "marshmallows") aren't taken for one; -1 when it's none
  const named = (names, word) => (word.length >= 3 ? names.findIndex((n) => n.startsWith(word)) : -1);

  // when a written time is: { at, allDay }
  function read(by, now = new Date()) {
    let m = /^(\d{4})-(\d\d)-(\d\d)(?: (\d\d):(\d\d))?$/.exec(by);
    if (m) return { at: new Date(+m[1], m[2] - 1, +m[3], +(m[4] || 0), +(m[5] || 0)), allDay: !m[4] };
    m = /^(\d\d):(\d\d)$/.exec(by);
    if (m) return { at: new Date(now.getFullYear(), now.getMonth(), now.getDate(), +m[1], +m[2]), allDay: false };
    return null;
  }
  // a to-do: its words, its time (if it has one it can read), how often it repeats, and
  // the day it was done (while it waits to come back)
  function split(todo, now) {
    const m = BY.exec(todo), when = m && read(m[1], now);
    const rest = when ? todo.slice(0, m.index) : todo;
    const e = EVERY.exec(rest);
    return { words: e ? rest.slice(0, e.index) : rest, by: when ? m[1] : "", when: when || null, every: e ? e[1].toLowerCase() : "", onDay: (e && e[2]) || "", doneOn: (e && e[3]) || "" };
  }
  const write = (words, by, every = "", doneOn = "", onDay = "") => `${words}${every ? ` (${every}${onDay ? ` ${onDay}` : ""}${doneOn ? `, done ${doneOn}` : ""})` : ""}${by ? ` (by ${by})` : ""}`;
  const repeatName = (every) => (REPEATS.find(([e]) => e === every) || REPEATS[0])[1];
  // when one that repeats comes back: the next day, the next weekday, a week or a month on
  function back(every, doneOn) {
    const m = /^(\d{4})-(\d\d)-(\d\d)$/.exec(doneOn);
    if (!m) return null;
    const d = new Date(+m[1], m[2] - 1, +m[3]);
    if (every === "every week") return plusDays(d, 7);
    if (every === "every month") return new Date(d.getFullYear(), d.getMonth() + 1, d.getDate());
    let next = plusDays(d, 1);
    while (every === "every weekday" && (next.getDay() === 0 || next.getDay() === 6)) next = plusDays(next, 1);
    return next;
  }
  // "Back tomorrow", "Back Mon", "Back 1 Jan"
  function backLabel(every, doneOn, now = new Date()) {
    const at = back(every, doneOn);
    if (!at) return "";
    const days = Math.round((at - dayOf(now)) / 864e5);
    return days <= 1 ? "Back tomorrow" : days < 7 ? `Back ${at.toLocaleDateString("en-GB", { weekday: "short" })}` : `Back ${at.toLocaleDateString("en-GB", { day: "numeric", month: "short" })}`;
  }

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
  // a day of a month (and year: "27" is 2027), or null when there's no such day; without a
  // year, the next one to come (a date already gone this year is next year's)
  function dated(d, month, year, now) {
    const y = year ? (year < 100 ? 2000 + year : year) : now.getFullYear();
    const that = new Date(y, month, d);
    if (month < 0 || month > 11 || that.getMonth() !== month) return null;
    return !year && that < dayOf(now) ? dated(d, month, y + 1, now) : that;
  }
  // "today", "tomorrow" ("tmrw"), "friday", "next fri", "dec 5", "5 december 2027",
  // "5/12" (day/month), "5/12/27", "2026-12-05": the day
  function dayFrom(s, now) {
    if (s === "today" || s === "tonight") return dayOf(now);
    if (/^(tomorrow|tmrw|tmr|tmw)$/.test(s)) return plusDays(dayOf(now), 1);
    let m = /^(next )?([a-z]+)$/.exec(s);
    if (m && named(DAYS, m[2]) >= 0) {
      const ahead = (named(DAYS, m[2]) - now.getDay() + 7) % 7;
      return plusDays(dayOf(now), ahead === 0 && m[1] ? 7 : ahead);
    }
    m = /^(\d{1,2})(?:st|nd|rd|th)? (?:of )?([a-z]+),?(?: (\d{4}))?$/.exec(s);
    if (m) return named(MONTHS, m[2]) < 0 ? null : dated(+m[1], named(MONTHS, m[2]), +m[3] || 0, now);
    m = /^([a-z]+) (\d{1,2})(?:st|nd|rd|th)?,?(?: (\d{4}))?$/.exec(s);
    if (m) return named(MONTHS, m[1]) < 0 ? null : dated(+m[2], named(MONTHS, m[1]), +m[3] || 0, now);
    m = /^(\d{1,2})[/.](\d{1,2})(?:[/.](\d{2}|\d{4}))?$/.exec(s);
    if (m) return dated(+m[1], m[2] - 1, +m[3] || 0, now);
    m = /^(\d{4})-(\d\d)-(\d\d)$/.exec(s);
    return m ? dated(+m[3], m[2] - 1, +m[1], now) : null;
  }

  // What you typed, understood: "Stretch every day by 9am" -> { words: "Stretch", every:
  // "every day", by: "09:00" }. How often ("every day", "daily", "weekdays", "weekly",
  // "monthly"), and a time at the end: after "by", "at", "due", "on", "before", "until",
  // "till" or "in" ("in 2 hours"), or just a day or time on its own ("Call Sam friday 5pm",
  // "Pay rent 5/12"). On one that repeats daily, a time alone stays a time of day. Anything
  // it doesn't understand is left as words.
  function understand(text, now = new Date()) {
    const written = split(text, now);
    if (written.when || written.every) return written;
    text = text.trim().replace(/\s+/g, " "); // (one space between words, so the parts line up)
    let [rest, every] = cutRepeat(text);
    let said = timeIn(rest, every, now);
    // how often, said before a time on its own ("Stretch every day 9am")
    if (!every && said.by) {
      const [words, e] = cutRepeat(said.words);
      if (e) [every, said] = [e, timeIn(words + text.slice(said.words.length), e, now)];
    }
    return { ...said, every };
  }
  // how often, at the end or before a time ("weekly", "every day by 9am"): the rest, and it
  function cutRepeat(text) {
    const r = SAID_AT.exec(text);
    if (!r) return [text, ""];
    return [(text.slice(0, r.index) + text.slice(r.index + r[0].length)).trim(), SAID.find(([re]) => new RegExp(`^(?:${re.source})$`, "i").test(r[1]))[1]];
  }
  // a time at the end: after a word that leads into one, or a day or time on its own (the
  // last three words at most, some words left)
  function timeIn(text, every, now) {
    const m = /\s+(by|at|due|on|before|until|till|in)\s+(.+)$/i.exec(text);
    const by = m && phrase(m[1].toLowerCase(), m[2].trim().toLowerCase(), daily(every), now);
    if (by) return { words: text.slice(0, m.index).trim(), by };
    const words = text.split(/\s+/);
    for (let n = Math.min(3, words.length - 1); n >= 1; n--) {
      const at = phrase("", words.slice(-n).join(" ").toLowerCase(), daily(every), now);
      if (at) return { words: words.slice(0, -n).join(" "), by: at };
    }
    return { words: text, by: "" };
  }
  function phrase(word, s, clockOnly, now) {
    if (word === "in") {
      const m = /^(an?|\d+) ?(m|mins?|minutes?|h|hrs?|hours?)$/.exec(s);
      if (!m) return null;
      const n = /^an?$/.test(m[1]) ? 1 : +m[1];
      const at = new Date(now.getTime() + n * (m[2][0] === "h" ? 3600e3 : 60e3));
      return clockOnly ? hm(at) : `${ymd(at)} ${hm(at)}`;
    }
    // a time at the end ("friday 5pm", "5pm"), and a day before it ("friday", "")
    const m = /^(.*?)\s*(noon|midday|midnight|\d{1,2}(?::\d\d)?\s*(?:am|pm)|\d{1,2}:\d\d)$/.exec(s);
    const clock = m ? clockOf(m[2]) : null;
    const rest = m && clock ? m[1].trim() : s;
    const day = rest ? dayFrom(rest, now) : clock ? dayOf(now) : null;
    if (!day) return null;
    const time = clock || (rest === "tonight" ? [20, 0] : null);
    if (!time) return ymd(day); // a whole day
    if (clockOnly && (!rest || rest === "today")) return `${pad(time[0])}:${pad(time[1])}`;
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

  return { REPEATS, split, write, understand, label, near, read, repeatName, backLabel, today: () => ymd(new Date()) };
})();
