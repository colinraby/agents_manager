// Sample office for opening these pages in a browser, outside the app.
// Made-up agents, the same ones the design uses. Not used inside the app.
(function () {
  'use strict';
  if (window.__TAURI__) return;
  var now = Date.now() / 1000;
  var ago = function (minutes) { return now - minutes * 60; };
  var REPOS = { web: ['Storefront web', 0], docs: ['Help centre', 1], api: ['Billing API', 2], mobile: ['Mobile app', 3] };
  var agent = function (o) {
    var repo = REPOS[o.project] || [o.project, null];
    return Object.assign({
      repo: { root: '/code/' + o.project, name: repo[0], color: repo[1], order: repo[1] },
      title_source: 'model', cwd: '/code/' + o.project, surface: 'VS Code', launched: ago(60), action: '',
      tickets: [], tool_calls: 12, files: [], last_event: now, last_looked: ago(30), first_prompt: '', last_message: '', requests: [],
      actions: [{ ts: ago(3), text: 'read stripe.ts' }, { ts: ago(2), text: 'run the webhook tests' }, { ts: ago(1), text: 'write dispute.test.ts' }],
      turn_ended: null, notes: [], reviewed: null
    }, o);
  };
  var desks = [
    agent({ session_id: 's-otto', desk: 1, name: 'Otto', robot: 'otto', title: 'Fix onboarding flicker', project: 'web', since: ago(11),
      state: { kind: 'waiting', ask: { kind: 'question', text: 'Two fixes work. Do you want the quick patch today, or the proper refactor?', said: null, raw: null,
        choices: [{ label: 'Quick patch', note: '6 lines. Ships today.' }, { label: 'Proper refactor', note: 'About 140 lines. Removes the cause.' }],
        tool: 'AskUserQuestion', tool_use_id: 'q1', plain_text: false } },
      notes: [{ ts: ago(31), text: 'I reproduced it. The profile loader renders twice on mount.' }, { ts: ago(17), text: 'I built two fixes on separate branches.' }, { ts: ago(11), text: 'Both pass the onboarding tests, so I came to ask.' }] }),
    agent({ session_id: 's-silas', desk: 2, name: 'Silas', robot: 'silas', title: 'Compare PDF export libraries', project: 'docs', since: ago(9), state: { kind: 'working' }, action: 'fetch pptr.dev',
      notes: [{ ts: ago(6), text: 'I read the docs for three libraries.' }, { ts: ago(1), text: 'I am building the same invoice in each one.' }] }),
    agent({ session_id: 's-ada', desk: 3, name: 'Ada', robot: 'ada', title: 'Retire legacy sessions table', project: 'api', since: ago(4),
      state: { kind: 'waiting', ask: { kind: 'permission', text: 'run migration 0042 on staging', said: 'Can I run the migration that drops legacy_sessions on staging?',
        raw: 'Bash: npm run migrate -- 0042 --env staging', choices: [], tool: 'Bash', tool_use_id: null, plain_text: false } },
      notes: [{ ts: ago(24), text: 'I moved session reads to the new table.' }, { ts: ago(12), text: 'I added 6 tests. Full suite is green, 42 of 42.' }, { ts: ago(4), text: 'The migration is ready, so I came to ask.' }] }),
    agent({ session_id: 's-juno', desk: 4, name: 'Juno', robot: 'juno', title: 'Billing webhook tests', project: 'api', since: ago(26), state: { kind: 'working' }, action: 'write dispute.test.ts', tickets: ['APP-240'],
      notes: [{ ts: ago(7), text: 'I wrote the refund and chargeback cases.' }, { ts: ago(3), text: '14 of 22 are passing, none failing.' }] }),
    agent({ session_id: 's-wren', desk: 6, name: 'Wren', robot: 'wren', title: 'Review PR #214', project: 'mobile', since: ago(3),
      state: { kind: 'not_working', summary: 'I posted the review on PR #214. Two comments are blocking.', stopped_early: false },
      notes: [{ ts: ago(34), text: 'I read all 18 changed files.' }, { ts: ago(10), text: 'I found 2 blocking issues and 3 nits.' }, { ts: ago(3), text: 'I posted the review on PR #214.' }] }),
    agent({ session_id: 's-pax', desk: 7, name: 'Pax', robot: 'pax', title: 'Add CSV export to reports', project: 'web', since: ago(17), tickets: ['APP-231'], reviewed: ago(9),
      state: { kind: 'not_working', summary: 'I built the CSV export and opened PR #219.', stopped_early: false },
      notes: [{ ts: ago(44), text: 'I added the export route and a download button.' }, { ts: ago(23), text: 'I covered it with 9 tests, all passing.' }, { ts: ago(17), text: 'I opened PR #219 and linked it to APP-231.' }] })
  ];
  var backRoom = [];
  ['web', 'web', 'api', 'api', 'api', 'mobile', 'docs', 'docs', 'ops'].forEach(function (project, i) {
    backRoom.push({ status: 'idle', name: project + '-' + (10 + i).toString(16), cwd: '/code/' + project });
  });
  desks[5].tickets_done = true;
  window.GC = window.GC || {};
  window.GC.MOCK = {
    now: now, counts: { waiting: 2, working: 2, not_working: 2, to_review: 1 }, desks: desks, door: ['s-otto', 's-ada'], review: ['s-wren'],
    back_room: backRoom, roll_call: true,
    automations: [
      { id: 'inbox-drafts', name: 'Inbox drafts', to_review: 3, unit: 'drafts', checked: ago(2), schedule: 'Every 5 minutes', late: false, can_open: true, note: null },
      { id: 'nightly-backup', name: 'Nightly backup check', to_review: null, unit: null, checked: ago(600), schedule: 'Every day', late: false, can_open: false, note: 'All 4 folders copied.' }
    ],
    recurring: [
      { id: 'r1', name: 'Stakeholder update email', cwd: '/code/ops', project: 'ops', schedule: 'First Monday of the month', state: 'due', detail: 'Due today', month: 'Jan', day: 4, last_run: null },
      { id: 'r2', name: 'Invoices and invoice emails', cwd: '/code/books', project: 'books', schedule: 'Every month on the 1st', state: 'upcoming', detail: 'Next run in 28 days.', month: 'Feb', day: 1, last_run: ago(4000) },
      { id: 'r3', name: 'Weekly Jira tidy-up', cwd: '/code/ops', project: 'ops', schedule: 'Every Friday', state: 'upcoming', detail: 'Next run in 4 days.', month: 'Jan', day: 8, last_run: ago(4000) }
    ],
    tickets: { 'APP-240': { summary: 'Cover billing webhooks with tests', status: 'In Progress', category: 'indeterminate' },
               'APP-231': { summary: 'CSV export for reports', status: 'Done', category: 'done' } },
    closed: [{ agent: agent({ session_id: 's-iris', desk: 5, name: 'Iris', robot: 'otto', title: 'Update the changelog', project: 'web', since: ago(50), state: { kind: 'not_working', summary: 'Done.', stopped_early: false } }), closed_at: ago(40), reason: 'closed out by you' }]
  };
})();
