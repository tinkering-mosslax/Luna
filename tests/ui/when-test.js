// When: reading, understanding and saying times on to-dos (plain node, a fixed "now")
const path = require('path');
const OUT = path.join(__dirname, 'out'); // (screenshots, for a look)
require('fs').mkdirSync(OUT, { recursive: true });
const fs = require('fs');
const root = process.env.LUNA_TEST_KINDS;
if (!root || !fs.existsSync(path.join(root, 'todo', 'when.js'))) {
  throw new Error('Set LUNA_TEST_KINDS to a folder containing todo/when.js');
}
global.window = {};
eval(fs.readFileSync(path.join(root, 'todo', 'when.js'), 'utf8'));
const W = window.When;
const now = new Date(2026, 11, 1, 14, 30); // Tue 1 Dec 2026, 2:30pm
const results = [];
const eq = (name, got, want) => results.push(`${JSON.stringify(got) === JSON.stringify(want) ? 'PASS' : 'FAIL'} ${name}${JSON.stringify(got) === JSON.stringify(want) ? '' : ' :: ' + JSON.stringify(got)}`);
const u = (t, ed = false) => { const r = W.understand(ed ? t + ' every day' : t, now); return { words: r.words, by: r.by }; };
eq('by 5pm: today', u('Call Sam by 5pm'), { words: 'Call Sam', by: '2026-12-01 17:00' });
eq('by 9am (gone today): tomorrow', u('Gym by 9am'), { words: 'Gym', by: '2026-12-02 09:00' });
eq('by tomorrow 9:30am', u('Email Jo by tomorrow 9:30am'), { words: 'Email Jo', by: '2026-12-02 09:30' });
eq('by friday: the whole day', u('Renew passport by friday'), { words: 'Renew passport', by: '2026-12-04' });
eq('by fri 5pm', u('Renew passport by fri 5pm'), { words: 'Renew passport', by: '2026-12-04 17:00' });
eq('due next tue', u('Report due next tue'), { words: 'Report', by: '2026-12-08' });
eq('by dec 5 / 5 december', [u('A by dec 5').by, u('A by 5th december').by], ['2026-12-05', '2026-12-05']);
eq('by nov 3: next year', u('A by nov 3').by, '2027-11-03');
eq('in 2 hours / in an hour / in 30 min', [u('A in 2 hours').by, u('A in an hour').by, u('A in 30 min').by], ['2026-12-01 16:30', '2026-12-01 15:30', '2026-12-01 15:00']);
eq('by tonight', u('Call mum by tonight').by, '2026-12-01 20:00');
eq('by noon tomorrow? (tomorrow noon)', u('A by tomorrow noon').by, '2026-12-02 12:00');
eq('at 18:45', u('Pick up kids at 18:45').by, '2026-12-01 18:45');
eq('a daily one: a time of day', [u('Drink water by 3pm', true).by, u('Walk at 7am', true).by], ['15:00', '07:00']);
eq('words it does not understand stay words', [u('Meet Sam at the cafe'), u('Fix the bug in production'), u('Ring at 5')], [{ words: 'Meet Sam at the cafe', by: '' }, { words: 'Fix the bug in production', by: '' }, { words: 'Ring at 5', by: '' }]);
eq('already written: as it is', u('A (by 2026-12-05 17:00)').by, '2026-12-05 17:00');
const t3 = (t) => { const r = W.understand(t, now); return [r.words, r.by, r.every]; };
eq('dates with slashes (day/month), years, other lead-ins, or a day on its own', ['Pay rent by 5/12', 'Pay rent 25/12/2027', 'Pay rent on 5.12.27', 'Exam on friday', 'Exam friday 9am', 'Exam before tmrw', 'Exam until dec 5 2027', 'Gym 6pm', 'Stretch every day 9am', 'Pay rent monthly 25/12'].map(t3), [['Pay rent', '2026-12-05', ''], ['Pay rent', '2027-12-25', ''], ['Pay rent', '2027-12-05', ''], ['Exam', '2026-12-04', ''], ['Exam', '2026-12-04 09:00', ''], ['Exam', '2026-12-02', ''], ['Exam', '2027-12-05', ''], ['Gym', '2026-12-01 18:00', ''], ['Stretch', '09:00', 'every day'], ['Pay rent', '2026-12-25', 'every month']]);
eq('and words that only look like times stay words', ['Pay rent 31/2', 'Buy 2 apples', 'Read chapter 12', 'Watch Friday Night Lights', 'Book table for 2', 'Fix bug 404', 'Read weekly report'].map((t) => W.understand(t, now).by), ['', '', '', '', '', '', '']);
const lab = (by) => W.label(W.read(by, now), now);
eq('said back', ['2026-12-01 17:00', '2026-12-02 09:00', '2026-12-04 17:00', '2026-12-04', '2026-12-25', '2026-12-01', '17:30', '2026-11-30 10:00'].map(lab), ['5pm', 'Tomorrow 9am', 'Fri 5pm', 'Fri', '25 Dec', 'Today', '5:30pm', 'Yesterday 10am']);
const near = (by) => W.near(W.read(by, now), now);
eq('how near', ['2026-12-01 15:00', '2026-12-01 16:00', '2026-12-01 14:00', '2026-12-01', '2026-11-30'].map(near), ['soon', '', 'late', '', 'late']);
const ev = (t) => { const r = W.understand(t, now); return [r.words, r.every, r.by]; };
eq('repeats, as you would say them', ['Stretch every day', 'Stretch daily by 9am', 'Standup weekdays at 10:00', 'Plants weekly', 'Rent monthly by dec 25', 'Read weekly report', 'Gym every week by fri 6pm'].map(ev), [['Stretch', 'every day', ''], ['Stretch', 'every day', '09:00'], ['Standup', 'every weekday', '10:00'], ['Plants', 'every week', ''], ['Rent', 'every month', '2026-12-25'], ['Read weekly report', '', ''], ['Gym', 'every week', '2026-12-04 18:00']]);
eq('written and read back', [W.write('Plants', '18:00', 'every week', '2026-12-01'), W.split('Plants (every week, done 2026-12-01) (by 18:00)', now).doneOn, W.split('Plants (every week) (by 18:00)', now).every], ['Plants (every week, done 2026-12-01) (by 18:00)', '2026-12-01', 'every week']);
eq('when it is back', [W.backLabel('every day', '2026-12-01', now), W.backLabel('every weekday', '2026-12-04', new Date(2026, 11, 4)), W.backLabel('every week', '2026-12-01', now), W.backLabel('every month', '2026-12-01', now)], ['Back tomorrow', 'Back Mon', 'Back 8 Dec', 'Back 1 Jan']);
eq('split', W.split('Renew passport (by 2026-12-05 17:00)', now).words, 'Renew passport');
console.log(results.join('\n'));
console.log(results.every((r) => r.startsWith('PASS')) ? 'ALL PASS' : 'SOME FAILED');
