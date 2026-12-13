// The full window: your door, the desks, and a one-on-one briefing with the
// selected agent.
(function () {
  'use strict';
  var GC = window.GC;
  var esc = GC.esc;
  var MIN_DESKS = 8;

  var last = null;
  var selected = null;      // session id of the agent in the briefing
  var notesFrom = {};       // per agent: show notes newer than this
  var editing = null;       // 'title' or 'ticket' while an inline field is open
  var showBackRoom = false;
  var briefHtml = '';

  var LOGO = '<svg aria-hidden="true" width="24" height="24" viewBox="0 0 24 24" fill="none"><ellipse cx="12" cy="12" rx="10.5" ry="6" stroke="#f7f4ee" stroke-width="1.5"/><circle cx="12" cy="12" r="3" fill="#f7f4ee"/><circle cx="20.5" cy="8.6" r="2.4" fill="#e0574b"/></svg>';
  var DOOR = '<svg aria-hidden="true" width="30" height="40" viewBox="0 0 30 40" fill="none"><path d="M3 39V3h24v36" stroke-width="2" style="stroke:var(--ink2)"/><path d="M7 39V7l14 3v29" stroke-width="2" stroke-linejoin="round" style="stroke:var(--ink2);fill:var(--paper)"/><circle cx="17.5" cy="24" r="1.7" style="fill:var(--red)"/><path d="M0 39h30" stroke-width="2" style="stroke:var(--ink2)"/></svg>';

  document.getElementById('app').innerHTML =
    '<header class="app-head">' + LOGO + '<span class="n app-name">Ground Control</span><span class="m app-counts" id="counts"></span></header>' +
    '<main class="app-main"><section class="office" aria-label="The office">' +
      '<div class="door"><div class="door-h">' + DOOR + '<div><div class="n ih">Your door</div><div class="m" id="door-count" style="margin-top:2px"></div></div></div>' +
        '<div class="line" id="line"></div><p class="mono door-note" id="door-note"></p></div>' +
      '<div class="desks"><div class="desks-h" id="desks-h"></div><div class="grid" id="grid"></div><div id="below"></div></div>' +
    '</section><aside class="brief" id="brief" aria-label="One on one"></aside></main>';

  function pickDefault(snapshot) {
    if (snapshot.door.length) return snapshot.door[0];
    var working = snapshot.desks.filter(function (a) { return a.state.kind === 'working'; })[0];
    return working ? working.session_id : (snapshot.desks[0] ? snapshot.desks[0].session_id : null);
  }

  function select(sessionId) {
    if (selected === sessionId) return;
    selected = sessionId;
    editing = null;
    var agent = last && last.desks.filter(function (a) { return a.session_id === sessionId; })[0];
    if (agent) {
      // Show what happened since the last visit, then count this as a visit.
      notesFrom[sessionId] = agent.last_looked;
      GC.invoke('looked', { sessionId: sessionId });
    }
  }

  function doorItem(a) {
    var ask = a.state.ask;
    return '<button type="button" class="qi' + (a.session_id === selected ? ' on' : '') + '" data-do="select:' + esc(a.session_id) + '">' +
      GC.bot(a.robot, 'w', 56) + '<span class="qi-t"><span class="m mu">' + a.desk + ' · ' + esc(a.name) + '</span>' +
      '<span class="b13">' + esc(a.title) + '</span>' +
      '<span class="m" style="color:var(--red)" data-pre="' + GC.kindLabel(ask) + ' · " data-since="' + a.since + '"></span></span></button>';
  }

  function deskCard(desk, a) {
    if (!a) {
      return '<div class="desk open"><span class="seat"><span class="mon"></span><span class="dtop"></span></span>' +
        '<span class="m mu">Desk ' + desk + '</span><span class="tt mu">Open</span><span class="m mu">&nbsp;</span></div>';
    }
    var on = a.session_id === selected ? ' on' : '';
    var head = '<button type="button" class="desk' + on + '" data-do="select:' + esc(a.session_id) + '"><span class="seat">';
    var label = '<span class="m mu">' + desk + ' · ' + esc(a.name) + (a.tickets_done ? ' <span class="tdone" title="Every linked ticket is Done">\u2713</span>' : '') + '</span>';
    if (a.state.kind === 'waiting') {
      return head + '<span class="ghost"></span><span class="mon"></span><span class="dtop"></span></span>' + label +
        '<span class="tt mu">' + esc(a.title) + '</span><span class="m" style="color:var(--red)">At your door</span></button>';
    }
    if (a.state.kind === 'working') {
      return head + GC.bot(a.robot, 'k q', 60) + '<span class="mon on"><i></i><i></i><i></i></span><span class="dtop"></span></span>' + label +
        '<span class="tt">' + esc(a.title) + '</span>' +
        '<span class="m" style="color:var(--navy-text)" data-pre="Working " data-since="' + a.since + '"></span>' +
        '<span class="mono el act"><span data-act="' + esc(a.session_id) + '"></span><i class="cur" aria-hidden="true"></i></span></button>';
    }
    return head + GC.bot(a.robot, 'z', 60) + '<span class="mon"></span><span class="dtop"></span></span>' + label +
      '<span class="tt">' + esc(a.title) + '</span><span class="m" style="color:var(--ink2)">Not working</span>' +
      '<span class="mono el act">' + (a.state.stopped_early ? 'Stopped early ' : 'Done ') + GC.clock(a.since) +
      (a.tickets_done ? ', all tickets done' : ', review it') + '</span></button>';
  }

  function notesBlock(a) {
    var from = notesFrom[a.session_id];
    var fresh = from == null ? [] : a.notes.filter(function (n) { return n.ts > from; });
    var notes = (fresh.length ? fresh : a.notes).slice(-3);
    var heading = fresh.length ? 'Since you last looked' : 'Latest from ' + esc(a.name);
    var rows = notes.length
      ? notes.map(function (n) { return '<div><span class="mono">' + GC.clock(n.ts) + '</span><span>' + esc(n.text) + '</span></div>'; }).join('')
      : '<div><span class="mu">Nothing said yet.</span></div>';
    return '<div class="log"><div class="m mu" style="margin-bottom:2px">' + heading + '</div>' + rows + '</div>';
  }

  function ticketsLine(a) {
    var id = esc(a.session_id);
    var tags = a.tickets.map(function (key) {
      var info = GC.ticketInfo[key];
      return '<span class="tk big' + GC.ticketClass(key) + '"><span role="button" tabindex="0" title="' + esc(GC.ticketTitle(key)) + '" data-do="ticket:' + esc(key) + '">' +
        (info && info.category === 'done' ? '\u2713 ' : '') + esc(key) + (info ? ' · ' + esc(info.status) : '') + '</span>' +
        '<button type="button" class="x" title="Unlink ' + esc(key) + '" data-do="unlink:' + esc(key) + '">×</button></span>';
    }).join('');
    var add = editing === 'ticket'
      ? '<input class="field" id="ticket-input" placeholder="APP-231" maxlength="24" autocapitalize="characters">'
      : '<button type="button" class="link" data-do="edit:ticket">' + (a.tickets.length ? 'Add ticket' : 'Link a Jira ticket') + '</button>';
    return '<div class="tickets" data-agent="' + id + '">' + tags + add + '</div>';
  }

  function stateCard(a) {
    var id = esc(a.session_id), where = esc(GC.where(a));
    if (a.state.kind === 'waiting') {
      var ask = a.state.ask;
      var choices = ask.choices && ask.choices.length
        ? '<div class="opts">' + ask.choices.map(function (c) {
            return '<div class="opt ro"><span class="opt-h">' + esc(c.label) + '</span><span class="opt-n">' + esc(c.note) + '</span></div>';
          }).join('') + '</div>' : '';
      return '<div class="card-w"><span class="notch" aria-hidden="true"></span>' +
        '<div class="m" style="color:var(--red)">Waiting on feedback: ' + (ask.kind === 'permission' ? 'permission' : 'a question') + '</div>' +
        '<p class="n say">' + esc(ask.said || ask.text) + '</p>' +
        (ask.raw ? '<div class="mono raw">' + esc(ask.raw) + '</div>' : '') + choices +
        '<button type="button" class="jump" data-do="open:' + id + '">' + (ask.plain_text ? 'Reply in ' : 'Answer in ') + where + '</button></div>';
    }
    if (a.state.kind === 'working') {
      var latest = a.notes.length ? a.notes[a.notes.length - 1].text : 'Heads-down. Nothing to report yet.';
      return '<div class="card-k"><div class="m card-k-h"><span class="eq" aria-hidden="true"><i></i><i></i><i></i></span>Working at the desk. Needs nothing.</div>' +
        '<div class="mono" style="font-size:13px"><span data-act="' + id + '"></span><i class="cur" aria-hidden="true"></i></div>' +
        '<p class="n say20">' + esc(latest) + '</p>' +
        '<button type="button" class="jump cream" data-do="open:' + id + '">Open in ' + where + '</button></div>';
    }
    var summary = a.state.summary || 'The turn ended. Open the session to see the result.';
    return '<div class="card-z"><div class="m" style="color:var(--ink2)">Not working: ' +
      (a.state.stopped_early ? 'stopped early' : 'finished, waiting for your review') + '</div>' +
      '<p class="n say">' + esc(summary) + '</p>' +
      '<p class="small">' + (a.tickets_done ? 'Every linked ticket is Done in Jira. Close ' + esc(a.name) + ' out when you are ready.'
        : esc(a.name) + ' stays at this desk until you close it out or close the session.') + '</p>' +
      '<div class="row2"><button type="button" class="btn navy" data-do="open:' + id + '">Open in ' + where + '</button>' +
      '<button type="button" class="btn" data-do="close:' + id + '">Close out</button></div></div>';
  }

  function brief(snapshot, byId) {
    var a = byId[selected];
    if (!a) {
      return '<p class="n say">' + (snapshot.desks.length ? 'Pick a desk to see how that agent is doing.' : 'Every desk is open. An agent takes one the first time it works.') + '</p>';
    }
    var tone = a.state.kind === 'waiting' ? 'var(--red)' : a.state.kind === 'working' ? 'var(--navy-text)' : 'var(--ink2)';
    var head = a.state.kind === 'waiting' ? '<span data-pre="Desk ' + a.desk + ', waiting on feedback " data-since="' + a.since + '"></span>'
      : a.state.kind === 'working' ? '<span data-pre="Desk ' + a.desk + ', working " data-since="' + a.since + '"></span>'
      : 'Desk ' + a.desk + ', not working, done ' + GC.clock(a.since);
    var robot = a.state.kind === 'waiting' ? 'w' : a.state.kind === 'working' ? 'k' : 'z';
    var title = editing === 'title'
      ? '<input class="field title" id="title-input" value="' + esc(a.title) + '" maxlength="80">'
      : '<div class="n brief-task">' + esc(a.title) + '</div>';
    var html = '<div class="brief-h"><div class="m" style="color:' + tone + '">' + head + '</div>' +
      '<div class="brief-who">' + GC.bot(a.robot, robot, 84, 'margin:8px 4px 0 10px') +
      '<div style="min-width:0;flex:1"><div class="n brief-name">' + esc(a.name) + '</div>' + title + '</div></div>' +
      '<div class="mono mu">' + esc(a.project) + ', ' + esc(GC.where(a)) + ', launched ' + GC.clock(a.launched) +
      (editing === 'title' ? '' : ' · <button type="button" class="link" data-do="edit:title">Rename</button>') + '</div>' +
      ticketsLine(a) + '</div>' + notesBlock(a) + stateCard(a);
    var next = snapshot.door.filter(function (id) { return id !== selected; })[0];
    if (next && byId[next]) {
      var n = byId[next];
      html += '<button type="button" class="next" data-do="select:' + esc(n.session_id) + '">' + GC.bot(n.robot, 'w', 40) +
        '<span class="next-t"><span class="m" style="color:var(--red)" data-pre="Next in line: ' + esc(n.name) + ', waiting " data-since="' + n.since + '"></span>' +
        '<span class="el b14">' + esc(n.title) + '</span></span></button>';
    }
    return html;
  }

  function below(snapshot) {
    var html = '';
    if (snapshot.roll_call && snapshot.back_room.length) {
      var count = snapshot.back_room.length;
      html += '<p class="mono back">Back room: ' + count + ' open session' + (count === 1 ? '' : 's') + ' that ' + (count === 1 ? 'has' : 'have') +
        ' not worked. Each takes a desk when it does. <button type="button" class="link" data-do="backroom">' + (showBackRoom ? 'Hide' : 'Show') + '</button></p>';
      if (showBackRoom) {
        var byProject = {};
        snapshot.back_room.forEach(function (s) {
          var project = s.cwd.replace(/\/+$/, '').split('/').pop() || s.cwd;
          byProject[project] = (byProject[project] || 0) + 1;
        });
        html += '<p class="mono back">' + Object.keys(byProject).sort().map(function (p) { return esc(p) + ' × ' + byProject[p]; }).join(' · ') + '</p>';
      }
    } else if (!snapshot.roll_call) {
      html += '<p class="mono back">Claude Code’s session list is unavailable, so the back room is not shown.</p>';
    }
    if (snapshot.closed.length) {
      html += '<p class="mono back">Closed today: ' + snapshot.closed.slice(0, 5).map(function (c) {
        return esc(c.agent.name) + ', ' + esc(c.agent.title) + ' (' + GC.clock(c.closed_at) + ')';
      }).join(' · ') + '</p>';
    }
    return html;
  }

  function render(snapshot) {
    last = snapshot;
    GC.setTickets(snapshot.tickets);
    var byId = {}, byDesk = {};
    snapshot.desks.forEach(function (a) { byId[a.session_id] = a; byDesk[a.desk] = a; });
    if (!byId[selected]) { selected = null; var first = pickDefault(snapshot); if (first) select(first); }
    var c = snapshot.counts;

    document.getElementById('counts').innerHTML =
      (c.waiting ? '<span class="chip-w">' + c.waiting + ' waiting on feedback</span>' : '<span>Nobody waiting</span>') +
      '<span>' + c.working + ' working</span><span class="dim">' + c.not_working + ' not working</span>';

    var door = snapshot.door.map(function (id) { return byId[id]; }).filter(Boolean);
    var doorCount = document.getElementById('door-count');
    doorCount.textContent = door.length ? door.length + ' in line for feedback' : 'Nobody in line';
    doorCount.style.color = door.length ? 'var(--red)' : 'var(--muted)';
    GC.patch(document.getElementById('line'), door.map(function (a) {
      return { key: a.session_id + (a.session_id === selected ? ':on' : ''), html: doorItem(a) };
    }));
    document.getElementById('door-note').textContent = door.length
      ? 'Longest wait stands first. They walk back to their desk when you answer.'
      : 'Nobody needs you. Agents line up here when they have a question or need permission.';

    var lastDesk = Math.max(MIN_DESKS, snapshot.desks.reduce(function (m, a) { return Math.max(m, a.desk); }, 0));
    var cards = [];
    for (var desk = 1; desk <= lastDesk; desk++) {
      var a = byDesk[desk];
      cards.push({ key: desk + ':' + (a ? a.session_id + ':' + a.state.kind + (a.session_id === selected ? ':on' : '') : 'open'), html: deskCard(desk, a) });
    }
    GC.patch(document.getElementById('grid'), cards);
    document.getElementById('desks-h').innerHTML = '<span class="n ih">Desks</span>' +
      '<span class="m" style="color:var(--navy-text)">' + c.working + ' working</span>' +
      '<span class="m" style="color:var(--ink2)">' + c.not_working + ' not working</span>' +
      '<span class="m mu">' + (lastDesk - snapshot.desks.length) + ' open</span>';
    document.getElementById('below').innerHTML = below(snapshot);

    // The briefing is only rebuilt when its content changes, so typing in a
    // field is not interrupted by an agent's next tool call.
    var html = brief(snapshot, byId);
    if (html !== briefHtml) {
      briefHtml = html;
      document.getElementById('brief').innerHTML = html;
      var field = document.getElementById('title-input') || document.getElementById('ticket-input');
      if (field) { field.focus(); field.select(); }
    }
    GC.fillActions(snapshot.desks);
    GC.tick();
  }

  function rerender() { if (last) render(last); }

  GC.actions.select = function (sessionId) { select(sessionId); rerender(); };
  GC.actions.open = function (sessionId) { GC.invoke('open_agent', { sessionId: sessionId }); };
  GC.actions.close = function (sessionId) { GC.invoke('close_out', { sessionId: sessionId }); };
  GC.actions.edit = function (what) { editing = what; rerender(); };
  GC.actions.unlink = function (key) { if (selected) GC.invoke('unlink_ticket', { sessionId: selected, key: key }); };
  GC.actions.backroom = function () { showBackRoom = !showBackRoom; rerender(); };

  document.addEventListener('keydown', function (event) {
    var field = event.target;
    if (field.id !== 'title-input' && field.id !== 'ticket-input') return;
    if (event.key === 'Escape') { editing = null; rerender(); return; }
    if (event.key !== 'Enter') return;
    var value = field.value.trim();
    if (value && selected) {
      if (field.id === 'title-input') GC.invoke('rename_agent', { sessionId: selected, title: value });
      else GC.invoke('link_ticket', { sessionId: selected, key: value });
    }
    editing = null;
    rerender();
  });

  GC.onOffice(render);
})();
