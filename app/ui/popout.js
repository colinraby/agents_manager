// The menu bar popout: staff cards. The most used surface, so it stays small
// and only rebuilds the cards that changed.
(function () {
  'use strict';
  var GC = window.GC;
  var esc = GC.esc;
  var expanded = null; // which waiting agent's card is open
  var last = null;

  function waitingExpanded(a) {
    var ask = a.state.ask;
    var id = esc(a.session_id);
    var choices = ask.choices && ask.choices.length
      ? '<div class="mono mu optline">Choices: ' + ask.choices.map(function (c) { return esc(c.label); }).join(' or ') + '</div>' : '';
    return '<div class="pop-x">' +
      '<div class="pop-x-h">' + GC.bot(a.robot, 'w', 46, 'margin:4px 0 0 4px') +
        '<div class="grow"><div class="pj-line">' + GC.repoTag(a) + '<span class="m mu">' + a.desk + ' · ' + esc(a.name) + ' · ' + GC.kindLabel(ask) + '</span></div>' +
        '<div class="b14" style="margin-top:2px">' + esc(a.title) + GC.tickets(a) + '</div></div>' +
        '<span class="m" style="color:var(--red)" data-since="' + a.since + '"></span></div>' +
      '<p class="n pop-say">' + esc(ask.said || ask.text) + '</p>' +
      (ask.raw ? '<div class="mono raw">' + esc(ask.raw) + '</div>' : '') + choices +
      '<div class="pop-btns"><button type="button" class="pb pri" data-do="open:' + id + '">' +
        (ask.plain_text ? 'Reply in ' : 'Answer in ') + esc(GC.where(a)) + '</button></div></div>';
  }

  function waitingCollapsed(a) {
    var ask = a.state.ask;
    return '<button type="button" class="pop-c" data-do="expand:' + esc(a.session_id) + '">' + GC.bot(a.robot, 'w', 34) +
      '<span class="grow col"><span class="el b13">' + esc(a.title) + '</span>' +
      '<span class="pj-line nowrap">' + GC.repoTag(a) + '<span class="n el pop-prev">' + esc(ask.said || ask.text) + '</span></span></span>' +
      '<span class="m" style="color:var(--red)" data-since="' + a.since + '"></span></button>';
  }

  function row(a) {
    var id = esc(a.session_id);
    if (a.state.kind === 'working') {
      return '<div class="r rowbtn" role="button" tabindex="0" title="Open in ' + esc(GC.where(a)) + '" data-do="open:' + id + '">' +
        GC.bot(a.robot, 'k', 30) +
        '<span class="grow col1"><span class="el b13">' + esc(a.title) + GC.tickets(a) + '</span>' +
        '<span class="mono el mu">' + esc(a.name) + ' \u00b7 ' + (GC.update(a) ? esc(GC.update(a))
          : '<span data-act="' + id + '"></span><i class="cur" aria-hidden="true"></i>') + '</span></span>' +
        '<span class="m" style="color:var(--navy-text)" data-since="' + a.since + '"></span></div>';
    }
    var label = GC.doneLabel(a).toLowerCase() + (a.tickets_done ? ', all tickets done' : '');
    var summary = a.state.summary ? ' · ' + esc(a.state.summary) : '';
    var open = '<div class="r rowbtn" role="button" tabindex="0" title="Open in ' + esc(GC.where(a)) + '" data-do="open:' + id + '">';
    if (GC.needsReview(a)) {
      // Finished, and the result waits for you until you say you have looked.
      return open + GC.bot(a.robot, 'h', 30) +
        '<span class="grow col1"><span class="el b13">' + esc(a.title) + GC.tickets(a) + '</span>' +
        '<span class="mono el mu"><b class="rv">To review</b> \u00b7 ' + esc(a.name) + ', ' + label + summary + '</span></span>' +
        '<button type="button" class="pb sm ink" title="You have looked at this result" data-do="reviewed:' + id + '">Reviewed</button></div>';
    }
    return open + GC.bot(a.robot, 'z', 30) +
      '<span class="grow col1"><span class="el b13" style="color:var(--ink2)">' + esc(a.title) + GC.tickets(a) + '</span>' +
      '<span class="mono el mu">' + esc(a.name) + ', dormant, ' + label + summary + '</span></span>' +
      '<button type="button" class="pb sm" data-do="close:' + id + '">Close out</button></div>';
  }

  function render(snapshot) {
    last = snapshot;
    GC.setTickets(snapshot.tickets);
    var byId = {};
    snapshot.desks.forEach(function (a) { byId[a.session_id] = a; });
    var door = snapshot.door.map(function (id) { return byId[id]; }).filter(Boolean);
    if (!door.some(function (a) { return a.session_id === expanded; })) expanded = door.length ? door[0].session_id : null;
    var c = snapshot.counts;

    document.getElementById('head').innerHTML =
      '<div class="pop-h"><span class="n pop-name">Agent Control</span>' +
      '<span class="pop-counts">' + (c.waiting ? '<span class="m" style="color:var(--red)">' + c.waiting + ' waiting</span>' : '') +
      (c.to_review ? '<span class="m rv">' + c.to_review + ' to review</span>' : '') +
      '<span class="m" style="color:var(--navy-text)">' + c.working + ' working</span></span></div>';

    GC.patch(document.getElementById('door'), door.map(function (a) {
      var open = a.session_id === expanded;
      return { key: (open ? 'x:' : 'c:') + a.session_id, html: open ? waitingExpanded(a) : waitingCollapsed(a) };
    }));

    var rest = snapshot.desks.filter(function (a) { return a.state.kind !== 'waiting'; });
    // One tabbed folder per project, so agents in the same repository sit together.
    GC.patchGroups(document.getElementById('list'), GC.byRepo(rest), function (g) {
      return '<section class="pg ' + GC.repoClass(g.repo) + '"><div class="pj tab" title="Project: ' + esc(g.repo.name) + '">' + esc(g.repo.name) + '</div>' +
        '<div class="pop-list" data-rows></div></section>';
    }, function (g) {
      return g.agents.map(function (a) { return { key: a.session_id, html: row(a) }; });
    });

    var notes = [];
    if (!snapshot.desks.length) notes.push('No agents yet. One appears here the first time it works.');
    if (snapshot.roll_call) {
      if (snapshot.back_room.length) notes.push(snapshot.back_room.length + ' open session' + (snapshot.back_room.length === 1 ? '' : 's') + ' in the back room');
    } else {
      notes.push('Claude Code’s session list is unavailable, so closed sessions may linger.');
    }
    var due = (snapshot.recurring || []).filter(function (t) { return t.state === 'due' || t.state === 'missed'; });
    var reviewing = (snapshot.automations || []).filter(function (a) { return a.to_review > 0; });
    document.getElementById('foot').innerHTML =
      reviewing.map(function (a) {
        return '<div class="pop-due auto"><b class="tally-s">' + a.to_review + '</b><span class="grow el">' + esc(a.name) + '</span>' +
          '<span class="m rv">' + esc(GC.reviewNoun(a)) + (a.late ? ', as of ' + GC.clock(a.checked) : '') + '</span>' +
          (a.can_open ? '<button type="button" class="pb sm ink" data-do="auto:' + esc(a.id) + '">Open</button>' : '') + '</div>';
      }).join('') +
      due.map(function (t) {
        return '<div class="pop-due"><span aria-hidden="true">\u21bb</span><span class="grow el">' + esc(t.name) + '</span>' +
          '<span class="m" style="color:var(--red)">' + (t.state === 'due' ? 'Due today' : 'Missed') + '</span>' +
          '<button type="button" class="pb sm" data-do="run:' + esc(t.id) + '">Run now</button></div>';
      }).join('') +
      (notes.length ? '<p class="mono mu pop-note">' + notes.map(esc).join('<br>') + '</p>' : '') +
      '<div class="pop-f"><button type="button" class="pf navy" data-do="launch">Launch agent</button>' +
      '<button type="button" class="pf" data-do="office">Open full window</button>' +
      '<button type="button" class="pf slim" data-do="quit" title="Quit Agent Control">Quit</button></div>';

    GC.fillActions(snapshot.desks);
    GC.tick();
    requestAnimationFrame(function () {
      GC.invoke('resize_popout', { height: Math.ceil(document.getElementById('root').getBoundingClientRect().height) });
    });
  }

  GC.actions.open = function (sessionId) { GC.invoke('open_agent', { sessionId: sessionId }); };
  GC.actions.close = function (sessionId) { GC.invoke('close_out', { sessionId: sessionId }); };
  GC.actions.reviewed = function (sessionId) { GC.invoke('mark_reviewed', { sessionId: sessionId, reviewed: true }); };
  GC.actions.expand = function (sessionId) { expanded = sessionId; if (last) render(last); };
  GC.actions.office = function () { GC.invoke('show_office'); };
  GC.actions.launch = function () { GC.invoke('show_office', { launch: true }); };
  GC.actions.run = function (id) { GC.invoke('run_recurring', { id: id }); };
  GC.actions.quit = function () { GC.invoke('quit'); };
  document.addEventListener('keydown', function (event) { if (event.key === 'Escape') GC.invoke('hide_popout'); });

  GC.onOffice(render);
})();
