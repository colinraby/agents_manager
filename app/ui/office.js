// The full window: your door, the desks, and a one-on-one briefing with the
// selected agent. The briefing panel can be hidden to leave only the office.
(function () {
  'use strict';
  var GC = window.GC;
  var esc = GC.esc;

  var last = null;
  var selected = null;      // session id of the agent in the briefing
  var notesFrom = {};       // per agent: show notes newer than this
  var editing = null;       // 'title', 'ticket' or 'repo' while an inline field is open
  var editingRepo = null;   // the project being renamed, by its root
  var showBackRoom = false;
  var briefHtml = '';
  var seenDesk = {};        // per desk: who was there and in what state, last draw
  var panelOpen = true;     // whether the one-on-one panel is showing
  try { panelOpen = localStorage.getItem('gc.panel') !== 'hidden'; } catch (e) { /* storage can be unavailable */ }

  var LOGO = '<svg aria-hidden="true" width="24" height="24" viewBox="0 0 24 24" fill="none"><ellipse cx="12" cy="12" rx="10.5" ry="6" stroke="#f7f4ee" stroke-width="1.5"/><circle cx="12" cy="12" r="3" fill="#f7f4ee"/><circle cx="20.5" cy="8.6" r="2.4" fill="#e0574b"/></svg>';
  var DOOR = '<svg aria-hidden="true" width="30" height="40" viewBox="0 0 30 40" fill="none"><path d="M3 39V3h24v36" stroke-width="2" style="stroke:var(--ink2)"/><path d="M7 39V7l14 3v29" stroke-width="2" stroke-linejoin="round" style="stroke:var(--ink2);fill:var(--paper)"/><circle cx="17.5" cy="24" r="1.7" style="fill:var(--red)"/><path d="M0 39h30" stroke-width="2" style="stroke:var(--ink2)"/></svg>';

  document.getElementById('app').innerHTML =
    '<header class="app-head">' + LOGO + '<span class="n app-name">Agent Control</span><span class="m app-counts" id="counts"></span>' +
      '<button type="button" class="launch" data-do="sheet:launch">Launch agent</button></header>' +
    '<main class="app-main"><section class="office" aria-label="The office">' +
      '<div class="door"><div class="door-h">' + DOOR + '<div><div class="n ih">Your door</div><div class="m" id="door-count" style="margin-top:2px"></div></div></div>' +
        '<div class="line" id="line"></div><p class="mono door-note" id="door-note"></p>' +
        '<div class="tray-h"><span class="n ih2">To review</span><span class="m" id="tray-count"></span></div>' +
        '<div class="tray" id="tray"></div><p class="mono door-note" id="tray-note"></p></div>' +
      '<div class="desks"><div class="desks-h" id="desks-h"></div><div class="rooms" id="rooms"></div><div id="below"></div></div>' +
      '<div class="calendar"><div class="desks-h"><span class="n ih">Calendar</span><span class="m mu" id="cal-count"></span></div>' +
        '<div class="calwall" id="calwall"></div></div>' +
    '</section><aside class="brief" id="brief" aria-label="One on one"></aside></main><div id="sheet"></div>';

  function pickDefault(snapshot) {
    if (snapshot.door.length) return snapshot.door[0];
    if (snapshot.review && snapshot.review.length) return snapshot.review[0];
    var working = snapshot.desks.filter(function (a) { return a.state.kind === 'working'; })[0];
    return working ? working.session_id : (snapshot.desks[0] ? snapshot.desks[0].session_id : null);
  }

  // Hiding the panel leaves just the office. Nobody is selected then, so no
  // agent is counted as looked at. Picking a desk brings the panel back.
  function setPanel(open) {
    panelOpen = open;
    try { localStorage.setItem('gc.panel', open ? 'shown' : 'hidden'); } catch (e) { /* not remembered, still works */ }
    if (!open) { selected = null; if (editing !== 'repo') editing = null; }
  }

  function select(sessionId) {
    if (!panelOpen) setPanel(true);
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
      GC.bot(a.robot, 'w', 56) + '<span class="qi-t"><span class="pj-line">' + GC.repoTag(a) + '<span class="m mu">' + a.desk + ' · ' + esc(a.name) + '</span></span>' +
      '<span class="b13">' + esc(a.title) + '</span>' +
      '<span class="m" style="color:var(--red)" data-pre="' + GC.kindLabel(ask) + ' · " data-since="' + a.since + '"></span></span></button>';
  }

  // A finished result in the review pile: a sheet of paper, not a robot.
  // The agent itself stays at its desk.
  function trayItem(a) {
    return '<button type="button" class="ti' + (a.session_id === selected ? ' on' : '') + '" data-do="select:' + esc(a.session_id) + '">' +
      '<span class="pj-line">' + GC.repoTag(a) + '<span class="m mu">' + a.desk + ' · ' + esc(a.name) + '</span></span>' +
      '<span class="b13">' + esc(a.title) + '</span>' +
      '<span class="m mu">' + GC.doneLabel(a) + (a.tickets_done ? ' · all tickets done' : '') + '</span></button>';
  }

  function deskCard(desk, a) {
    var on = a.session_id === selected ? ' on' : '';
    // A working agent's desk is lit, so working and not working read at a glance.
    var lit = a.state.kind === 'working' ? ' lit' : '';
    var head = '<button type="button" class="desk' + lit + on + '" data-do="select:' + esc(a.session_id) + '"><span class="seat">';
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
    if (GC.needsReview(a)) {
      // Awake at its desk with the result on screen, until it is reviewed.
      return head + GC.bot(a.robot, 'h', 60) + '<span class="mon rv"></span><span class="dtop"></span></span>' + label +
        '<span class="tt">' + esc(a.title) + '</span><span class="m rv">To review</span>' +
        '<span class="mono el act">' + GC.doneLabel(a) + (a.tickets_done ? ', all tickets done' : '') + '</span></button>';
    }
    return head + GC.bot(a.robot, 'z', 60) + '<span class="mon"></span><span class="dtop"></span></span>' + label +
      '<span class="tt" style="color:var(--ink2)">' + esc(a.title) + '</span><span class="m mu">Dormant</span>' +
      '<span class="mono el act">Reviewed ' + GC.clock(a.reviewed) + (a.tickets_done ? ', all tickets done' : '') + '</span></button>';
  }

  // Where in the project the agent is, when it is not at the top: a
  // subfolder or a worktree. It tells two agents in one repository apart.
  function folderNote(a) {
    var root = GC.repo(a).root, cwd = (a.cwd || '').replace(/\/+$/, '');
    if (!cwd || cwd === root) return '';
    var inside = cwd.indexOf(root + '/') === 0 ? cwd.slice(root.length + 1) : cwd.split('/').pop();
    return 'in ' + inside + ', ';
  }

  var COLOURS = ['Light green', 'Gold', 'Light purple', 'Teal', 'Pink', 'Olive', 'Dark purple', 'Blue'];

  // A project's room on the office floor: its tab, then its desks. Edit
  // opens the name for typing and the colours for picking.
  function room(g) {
    var root = esc(g.repo.root);
    var tab = editing === 'repo' && editingRepo === g.repo.root
      ? '<input class="field" id="repo-input" value="' + esc(g.repo.name) + '" maxlength="40" aria-label="Project name">' +
        '<span class="sw-row" role="group" aria-label="Project colour">' + COLOURS.map(function (label, i) {
          return '<button type="button" class="sw c' + i + (g.repo.color === i ? ' on' : '') + '" data-do="tint:' + i + '" title="' + label + '" aria-label="' + label + '"></button>';
        }).join('') + '</span>'
      : '<span class="pj tab" title="' + root + '">' + esc(g.repo.name) + '</span>' +
        '<button type="button" class="link room-rn" data-do="repo:' + root + '">Edit</button>';
    return '<section class="room ' + GC.repoClass(g.repo) + '"><div class="room-h">' + tab + '</div><div class="grid" data-rows></div></section>';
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
    var done = GC.doneLabel(a).toLowerCase();
    var jira = a.tickets_done ? 'Every linked ticket is Done in Jira. ' : '';
    if (GC.needsReview(a)) {
      return '<div class="card-z"><div class="m rv">Waiting on your review: ' + done + '</div>' +
        '<p class="n say">' + esc(summary) + '</p>' +
        '<p class="small">' + jira + 'Mark it reviewed once you have looked. ' + esc(a.name) + ' then goes dormant at this desk, and wakes when you give it more to do. ' +
        '<button type="button" class="link" data-do="close:' + id + '">Close out instead</button></p>' +
        '<div class="row2"><button type="button" class="btn navy" data-do="open:' + id + '">Open in ' + where + '</button>' +
        '<button type="button" class="btn ink" data-do="reviewed:' + id + '">Mark reviewed</button></div></div>';
    }
    return '<div class="card-z dormant"><div class="m mu">Dormant: reviewed ' + GC.clock(a.reviewed) + ', ' + done + '</div>' +
      '<p class="n say">' + esc(summary) + '</p>' +
      '<p class="small">' + jira + esc(a.name) + ' stays at this desk until you close it out or close the session. ' +
      '<button type="button" class="link" data-do="unreviewed:' + id + '">Put it back in To review</button></p>' +
      '<div class="row2"><button type="button" class="btn navy" data-do="open:' + id + '">Open in ' + where + '</button>' +
      '<button type="button" class="btn" data-do="close:' + id + '">Close out</button></div></div>';
  }

  function brief(snapshot, byId) {
    var a = byId[selected];
    var hide = '<button type="button" class="pb sm" title="Hide this panel and show only the office" data-do="panel:hide">Hide panel \u2715</button>';
    if (!a) {
      return '<div class="brief-bar"><span></span>' + hide + '</div><p class="n say">' + (snapshot.desks.length ? 'Pick a desk to see how that agent is doing.' : 'No agents yet. One takes a desk the first time it works.') + '</p>';
    }
    var review = GC.needsReview(a);
    var tone = a.state.kind === 'waiting' ? 'var(--red)' : a.state.kind === 'working' ? 'var(--navy-text)' : review ? 'var(--ink)' : 'var(--muted)';
    var head = a.state.kind === 'waiting' ? '<span data-pre="Desk ' + a.desk + ', waiting on feedback " data-since="' + a.since + '"></span>'
      : a.state.kind === 'working' ? '<span data-pre="Desk ' + a.desk + ', working " data-since="' + a.since + '"></span>'
      : review ? 'Desk ' + a.desk + ', waiting on your review, ' + GC.doneLabel(a).toLowerCase()
      : 'Desk ' + a.desk + ', dormant, reviewed ' + GC.clock(a.reviewed);
    var robot = a.state.kind === 'waiting' ? 'w' : a.state.kind === 'working' ? 'k' : review ? 'h' : 'z';
    var title = editing === 'title'
      ? '<input class="field title" id="title-input" value="' + esc(a.title) + '" maxlength="80">'
      : '<div class="n brief-task">' + esc(a.title) + '</div>';
    var html = '<div class="brief-h"><div class="brief-bar"><div class="m" style="color:' + tone + '">' + head + '</div>' + hide + '</div>' +
      '<div class="brief-who">' + GC.bot(a.robot, robot, 84, 'margin:8px 4px 0 10px') +
      '<div style="min-width:0;flex:1"><div class="n brief-name">' + esc(a.name) + '</div>' + title + '</div></div>' +
      '<div class="mono mu pj-line">' + GC.repoTag(a) + '<span>' + esc(folderNote(a)) + esc(GC.where(a)) + ', launched ' + GC.clock(a.launched) +
      (editing === 'title' ? '' : ' · <button type="button" class="link" data-do="edit:title">Rename</button>') + '</span></div>' +
      ticketsLine(a) + '</div>' + notesBlock(a) + stateCard(a) + '<div class="log" id="steps"></div>';
    var next = snapshot.door.filter(function (id) { return id !== selected; })[0];
    var nextReview = (snapshot.review || []).filter(function (id) { return id !== selected; })[0];
    if (!(next && byId[next]) && nextReview && byId[nextReview]) {
      // Nobody is waiting on an answer, so the next thing owed is a review.
      var r = byId[nextReview];
      html += '<button type="button" class="next" data-do="select:' + esc(r.session_id) + '">' + GC.bot(r.robot, 'h', 40) +
        '<span class="next-t"><span class="m rv">Next to review: ' + esc(r.name) + ', ' + GC.doneLabel(r).toLowerCase() + '</span>' +
        '<span class="el b14">' + esc(r.title) + '</span></span></button>';
    }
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
    html += '<p class="mono back" id="login-line"></p>';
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
    if (!panelOpen) selected = null;
    else if (!byId[selected]) { selected = null; var first = pickDefault(snapshot); if (first) select(first); }
    var c = snapshot.counts;

    document.getElementById('counts').innerHTML =
      (c.waiting ? '<span class="chip-w">' + c.waiting + ' waiting on feedback</span>' : '<span>Nobody waiting</span>') +
      (c.to_review ? '<span class="chip-r">' + c.to_review + ' to review</span>' : '') +
      '<span>' + c.working + ' working</span><span class="dim">' + (c.not_working - c.to_review) + ' dormant</span>';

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

    // The review pile: finished work, oldest first, until it is marked reviewed.
    var pile = (snapshot.review || []).map(function (id) { return byId[id]; }).filter(Boolean);
    var trayCount = document.getElementById('tray-count');
    trayCount.textContent = pile.length ? pile.length + ' finished' : 'Nothing waiting';
    trayCount.style.color = pile.length ? 'var(--ink)' : 'var(--muted)';
    GC.patch(document.getElementById('tray'), pile.map(function (a) {
      return { key: a.session_id + (a.session_id === selected ? ':on' : ''), html: trayItem(a) };
    }));
    document.getElementById('tray-note').textContent = pile.length
      ? 'Oldest first. Mark one reviewed and its agent goes dormant at its desk.'
      : 'Finished work lands here until you mark it reviewed.';

    // Only desks with an agent are drawn. A new desk appears when an agent
    // first works, and goes when the agent leaves.
    // Desks are grouped into one room per project.
    GC.patchGroups(document.getElementById('rooms'), GC.byRepo(snapshot.desks), room, function (g) {
      return g.agents.map(function (a) {
        var key = a.desk + ':' + a.session_id + ':' + a.state.kind + (a.reviewed ? ':r' : '');
        // A robot walks in when it comes back from the door or wakes up, not
        // when its desk is merely selected.
        var card = { key: key + (a.session_id === selected ? ':on' : ''), html: deskCard(a.desk, a), walk: a.state.kind === 'working' && seenDesk[a.desk] !== key };
        seenDesk[a.desk] = key;
        return card;
      });
    }, '<p class="mono back">No agents yet. One takes a desk here the first time it works.</p>');
    var naming = document.getElementById('repo-input');
    if (naming && !naming.__ready) { naming.__ready = true; naming.focus(); naming.select(); }
    document.getElementById('desks-h').innerHTML = '<span class="n ih">Desks</span>' +
      '<span class="m" style="color:var(--navy-text)">' + c.working + ' working</span>' +
      '<span class="m rv">' + c.to_review + ' to review</span>' +
      '<span class="m mu">' + (c.not_working - c.to_review) + ' dormant</span>' +
      (panelOpen ? '' : '<button type="button" class="link panel-show" title="Or pick any desk" data-do="panel:show">Show agent panel</button>');
    document.getElementById('below').innerHTML = below(snapshot);

    renderCalendar(snapshot.recurring || [], snapshot.automations || []);

    // The briefing is only rebuilt when its content changes, so typing in a
    // field is not interrupted by an agent's next tool call.
    var aside = document.getElementById('brief');
    aside.hidden = !panelOpen;
    var html = panelOpen ? brief(snapshot, byId) : '';
    if (html !== briefHtml) {
      briefHtml = html;
      aside.innerHTML = html;
      var field = document.getElementById('title-input') || document.getElementById('ticket-input');
      if (field) { field.focus(); field.select(); }
    }
    fillSteps(byId[selected]);
    GC.fillActions(snapshot.desks);
    GC.tick();
    drawLoginLine();
  }

  // The agent's last few steps, streaming in. Filled in place so a new step
  // does not rebuild the briefing.
  function fillSteps(agent) {
    var box = document.getElementById('steps');
    if (!box) return;
    var steps = agent ? (agent.actions || []).slice(-6) : [];
    var html = steps.length
      ? '<div class="m mu" style="margin-bottom:2px">Latest steps</div>' + steps.map(function (s) {
          return '<div><span class="mono">' + GC.clock(s.ts) + '</span><span class="step">' + esc(s.text) + '</span></div>';
        }).join('')
      : '';
    if (box.__html !== html) { box.__html = html; box.innerHTML = html; }
  }

  // ---- Opens at login ----
  var opensAtLogin = null;
  function drawLoginLine() {
    var line = document.getElementById('login-line');
    if (!line || opensAtLogin === null) return;
    line.innerHTML = 'Agent Control ' + (opensAtLogin ? 'opens when you log in. ' : 'does not open when you log in. ') +
      '<button type="button" class="link" data-do="login:' + (opensAtLogin ? 'off' : 'on') + '">' + (opensAtLogin ? 'Turn off' : 'Turn on') + '</button>';
  }
  GC.actions.login = function (want) {
    GC.invoke('set_opens_at_login', { enabled: want === 'on' }).then(function (now) { opensAtLogin = !!now; drawLoginLine(); });
  };
  if (window.__TAURI__) GC.invoke('opens_at_login').then(function (now) { opensAtLogin = !!now; drawLoginLine(); });

  // ---- Calendar: recurring tasks ----
  var removing = null; // id of a task whose Remove was pressed once

  function taskCard(t) {
    var id = esc(t.id);
    var waiting = t.state === 'due' || t.state === 'missed';
    return '<div class="rt' + (waiting ? ' due' : '') + '">' +
      '<div class="leaf"><b>' + esc(t.month || '') + '</b><i>' + esc(t.day == null ? '' : t.day) + '</i></div>' +
      '<div class="rt-b"><strong>' + esc(t.name) + '</strong><span class="m mu">' + esc(t.schedule) + ' · ' + esc(t.project) + '</span>' +
      '<p' + (waiting ? ' style="color:var(--red)"' : '') + '>' + esc(t.detail) + '</p>' +
      '<div class="rt-s"><button type="button" class="pb' + (waiting ? ' pri' : '') + '" data-do="run:' + id + '">Run now</button>' +
      '<button type="button" class="link" data-do="remove:' + id + '">' + (removing === t.id ? 'Press again to remove' : 'Remove') + '</button></div></div></div>';
  }

  // An automation runs by itself somewhere else and reports here. Where a
  // task has a date, its card has a tally of what waits for the person.
  function autoCard(a) {
    var counts = a.to_review != null;
    var has = counts && a.to_review > 0;
    var said = has ? GC.reviewNoun(a) + '.' : counts ? 'Nothing to review.' : '';
    return '<div class="rt auto' + (has ? ' has' : '') + '">' +
      '<div class="tally' + (has ? ' on' : '') + '"><b>' + (counts ? 'Review' : 'Auto') + '</b><i>' + (counts ? a.to_review : '\u21bb') + '</i></div>' +
      '<div class="rt-b"><strong>' + esc(a.name) + '</strong><span class="m mu">Runs by itself' + (a.schedule ? ' \u00b7 ' + esc(a.schedule) : '') + '</span>' +
      (said ? '<p' + (has ? ' class="rv"' : '') + '>' + esc(said) + '</p>' : '') +
      (a.note ? '<p class="auto-note">' + esc(a.note) + '</p>' : '') +
      '<span class="mono auto-at"' + (a.late ? ' style="color:var(--red)"' : '') + '>' +
        (a.late ? 'Has not reported since ' + GC.clock(a.checked) + '. It may have stopped.' : 'Last checked ' + GC.clock(a.checked)) + '</span>' +
      (a.can_open ? '<div class="rt-s"><button type="button" class="pb' + (has ? ' ink' : '') + '" data-do="auto:' + esc(a.id) + '">Open</button></div>' : '') +
      '</div></div>';
  }

  function renderCalendar(tasks, autos) {
    var waiting = tasks.filter(function (t) { return t.state === 'due' || t.state === 'missed'; }).length;
    var toReview = autos.reduce(function (sum, a) { return sum + (a.to_review || 0); }, 0);
    var total = tasks.length + autos.length;
    document.getElementById('cal-count').innerHTML =
      (waiting ? '<span style="color:var(--red)">' + waiting + ' due</span>' : '') +
      (toReview ? '<span class="rv">' + toReview + ' to review</span>' : '') +
      (waiting || toReview ? '' : total ? total + ' on the wall' : 'Nothing recurring yet');
    var cards = autos.map(function (a) { return { key: 'auto:' + a.id + ':' + a.to_review + ':' + a.late + ':' + a.checked, html: autoCard(a) }; });
    cards = cards.concat(tasks.map(function (t) { return { key: t.id + ':' + t.state + ':' + t.day + (removing === t.id ? ':r' : ''), html: taskCard(t) }; }));
    cards.push({ key: 'add', html: '<button type="button" class="rt add" data-do="sheet:recurring"><span class="m">Add a recurring task</span></button>' });
    GC.patch(document.getElementById('calwall'), cards);
  }

  // ---- Launch sheet ----
  var WEEKDAYS = ['Monday', 'Tuesday', 'Wednesday', 'Thursday', 'Friday', 'Saturday', 'Sunday'];

  function knownFolders() {
    var seen = {}, folders = [];
    var add = function (cwd) { if (cwd && !seen[cwd]) { seen[cwd] = true; folders.push(cwd); } };
    if (last) {
      last.desks.forEach(function (a) { add(a.cwd); });
      (last.recurring || []).forEach(function (t) { add(t.cwd); });
      last.back_room.forEach(function (s) { add(s.cwd.replace(/\/+$/, '')); });
      last.closed.forEach(function (c) { add(c.agent.cwd); });
    }
    return folders;
  }

  function options(values, labels, chosen) {
    return values.map(function (v, i) { return '<option value="' + esc(v) + '"' + (String(v) === String(chosen) ? ' selected' : '') + '>' + esc(labels[i]) + '</option>'; }).join('');
  }

  function openSheet(mode) {
    var recurring = mode === 'recurring';
    var folders = knownFolders();
    var current = last && last.desks.filter(function (a) { return a.session_id === selected; })[0];
    var chosen = current ? current.cwd : folders[0];
    var names = folders.map(function (f) { return f.split('/').pop() + '  (' + f + ')'; });
    document.getElementById('sheet').innerHTML =
      '<div class="overlay"><form class="sheet" id="launch-form" autocomplete="off">' +
      '<div class="n sheet-t">' + (recurring ? 'Add a recurring task' : 'Launch an agent') + '</div>' +
      '<label class="fl"><span class="m mu">Project</span><select id="f-cwd" class="field wide">' + options(folders, names, chosen) + '<option value="">Another folder…</option></select>' +
        '<input id="f-cwd-other" class="field wide" placeholder="/full/path/to/the/project" hidden></label>' +
      '<label class="fl"><span class="m mu">Task</span><textarea id="f-task" class="field wide area" rows="4" placeholder="What should the agent do?"></textarea></label>' +
      '<label class="fl"><span class="m mu">Jira tickets, if any</span><input id="f-tickets" class="field wide" placeholder="DEV-12, DEV-15"></label>' +
      '<label class="fl"><span class="m mu">Repeat</span><span class="frow"><select id="f-repeat" class="field">' +
        options(['once', 'weekly', 'monthly', 'monthly_weekday'], ['Just this once', 'Every week on', 'Every month on the', 'Every month on the'], recurring ? 'monthly' : 'once') + '</select>' +
        '<select id="f-week" class="field" hidden>' + options([1, 2, 3, 4], ['first', 'second', 'third', 'fourth'], 1) + '</select>' +
        '<select id="f-weekday" class="field" hidden>' + options([0, 1, 2, 3, 4, 5, 6], WEEKDAYS, 0) + '</select>' +
        '<input id="f-day" class="field num" type="number" min="1" max="31" value="1" hidden><span id="f-day-note" class="mono mu" hidden>of the month</span></span></label>' +
      '<label class="fl" id="f-name-row" hidden><span class="m mu">Name on the calendar</span><input id="f-name" class="field wide" placeholder="Invoices and invoice emails" maxlength="60"></label>' +
      '<label class="chk" id="f-now-row" hidden><input type="checkbox" id="f-now"' + (recurring ? '' : ' checked') + '> Also start it now</label>' +
      '<p class="small err" id="f-error" role="alert"></p>' +
      '<div class="row2"><button type="submit" class="btn navy" id="f-submit"></button><button type="button" class="btn" data-do="sheet:close">Cancel</button></div>' +
      '<p class="small" id="f-hint"></p></form></div>';
    syncSheet();
    document.getElementById('f-task').focus();
  }

  function syncSheet() {
    var get = function (id) { return document.getElementById(id); };
    if (!get('launch-form')) return;
    var repeat = get('f-repeat').value;
    get('f-cwd-other').hidden = get('f-cwd').value !== '';
    get('f-week').hidden = repeat !== 'monthly_weekday';
    get('f-weekday').hidden = repeat !== 'weekly' && repeat !== 'monthly_weekday';
    get('f-day').hidden = get('f-day-note').hidden = repeat !== 'monthly';
    get('f-name-row').hidden = get('f-now-row').hidden = repeat === 'once';
    var now = repeat === 'once' || get('f-now').checked;
    get('f-submit').textContent = now ? 'Open in VS Code with this task' : 'Put it on the calendar';
    get('f-hint').textContent = now
      ? 'VS Code opens the project with the task typed in. Press Enter there to start.'
      : 'It will show as due on its day, with a Run now button. Nothing starts by itself yet.';
  }

  function submitSheet() {
    var get = function (id) { return document.getElementById(id); };
    var repeat = get('f-repeat').value;
    var schedule = repeat === 'weekly' ? { kind: 'weekly', weekday: Number(get('f-weekday').value) }
      : repeat === 'monthly' ? { kind: 'monthly', day: Math.min(31, Math.max(1, Number(get('f-day').value) || 1)) }
      : repeat === 'monthly_weekday' ? { kind: 'monthly_weekday', week: Number(get('f-week').value), weekday: Number(get('f-weekday').value) }
      : null;
    var request = {
      cwd: get('f-cwd').value || get('f-cwd-other').value,
      task: get('f-task').value,
      tickets: get('f-tickets').value,
      repeat: schedule,
      name: get('f-name').value,
      start_now: repeat === 'once' || get('f-now').checked
    };
    var error = get('f-error');
    if (!request.cwd.trim() || !request.task.trim()) { error.textContent = 'Choose a project and describe the task.'; return; }
    get('f-submit').disabled = true;
    error.textContent = '';
    GC.invoke('launch_agent', { request: request }).then(function () {
      document.getElementById('sheet').innerHTML = '';
    }).catch(function (message) {
      get('f-submit').disabled = false;
      error.textContent = String(message);
    });
  }

  document.addEventListener('change', function (event) { if (event.target.closest('#launch-form')) syncSheet(); });
  document.addEventListener('submit', function (event) { if (event.target.id === 'launch-form') { event.preventDefault(); submitSheet(); } });

  GC.actions.sheet = function (mode) {
    if (mode === 'close') document.getElementById('sheet').innerHTML = '';
    else openSheet(mode);
  };
  GC.actions.run = function (id) { GC.invoke('run_recurring', { id: id }); };
  GC.actions.remove = function (id) {
    if (removing === id) { removing = null; GC.invoke('remove_recurring', { id: id }); }
    else { removing = id; rerender(); setTimeout(function () { if (removing === id) { removing = null; rerender(); } }, 4000); }
  };
  if (window.__TAURI__) window.__TAURI__.event.listen('launch-sheet', function () { openSheet('launch'); });

  function rerender() { if (last) render(last); }

  GC.actions.select = function (sessionId) { select(sessionId); rerender(); };
  GC.actions.open = function (sessionId) { GC.invoke('open_agent', { sessionId: sessionId }); };
  GC.actions.close = function (sessionId) { GC.invoke('close_out', { sessionId: sessionId }); };
  GC.actions.reviewed = function (sessionId) { GC.invoke('mark_reviewed', { sessionId: sessionId, reviewed: true }); };
  GC.actions.unreviewed = function (sessionId) { GC.invoke('mark_reviewed', { sessionId: sessionId, reviewed: false }); };
  GC.actions.edit = function (what) { editing = what; rerender(); };
  GC.actions.repo = function (root) { editing = 'repo'; editingRepo = root; rerender(); };
  GC.actions.tint = function (color) {
    if (editingRepo) GC.invoke('color_project', { root: editingRepo, color: Number(color) });
    editing = null; editingRepo = null;
    rerender();
  };
  GC.actions.unlink = function (key) { if (selected) GC.invoke('unlink_ticket', { sessionId: selected, key: key }); };
  GC.actions.backroom = function () { showBackRoom = !showBackRoom; rerender(); };
  GC.actions.panel = function (what) { setPanel(what === 'show'); rerender(); };

  document.addEventListener('keydown', function (event) {
    var field = event.target;
    if (event.key === 'Escape' && document.getElementById('launch-form')) { document.getElementById('sheet').innerHTML = ''; return; }
    if (field.id === 'repo-input') {
      if (event.key !== 'Enter' && event.key !== 'Escape') return;
      var name = field.value.trim();
      if (event.key === 'Enter' && name && editingRepo) GC.invoke('rename_project', { root: editingRepo, name: name });
      editing = null; editingRepo = null;
      rerender();
      return;
    }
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
  if (location.hash === '#launch') openSheet('launch');
})();
