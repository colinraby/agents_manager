// Shared by the popout and the office window.
(function () {
  'use strict';
  var T = window.__TAURI__;
  var GC = (window.GC = window.GC || {});

  // Every piece of text from an agent goes through this before it is put in
  // the page. Titles, questions and commands are untrusted input.
  GC.esc = function (value) {
    return String(value == null ? '' : value).replace(/[&<>"']/g, function (c) {
      return { '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c];
    });
  };

  GC.invoke = function (command, args) {
    if (T) return T.core.invoke(command, args || {});
    console.log('invoke', command, args || {});
    return Promise.resolve(null);
  };

  // Calls `render` with the office now and again whenever it changes.
  GC.onOffice = function (render) {
    if (!T) return render(GC.MOCK);
    T.event.listen('office', function (event) { render(event.payload); });
    T.core.invoke('get_snapshot').then(function (snapshot) { if (snapshot) render(snapshot); });
  };

  GC.span = function (seconds) {
    var minutes = Math.floor(Math.max(0, seconds) / 60);
    if (minutes < 1) return 'just now';
    if (minutes < 120) return minutes + ' min';
    return Math.floor(minutes / 60) + ' h ' + String(minutes % 60).padStart(2, '0') + ' min';
  };

  GC.clock = function (ts) {
    var d = new Date(ts * 1000);
    return d.getHours() + ':' + String(d.getMinutes()).padStart(2, '0');
  };

  // Elements with data-since show a running duration without a re-render.
  GC.tick = function () {
    var now = Date.now() / 1000;
    document.querySelectorAll('[data-since]').forEach(function (el) {
      var text = (el.dataset.pre || '') + GC.span(now - Number(el.dataset.since));
      if (el.textContent !== text) el.textContent = text;
    });
  };
  setInterval(GC.tick, 5000);

  // Live action lines are filled in place, so a new tool call does not
  // rebuild the card and restart its robot's animation.
  GC.fillActions = function (agents) {
    agents.forEach(function (agent) {
      document.querySelectorAll('[data-act="' + CSS.escape(agent.session_id) + '"]').forEach(function (el) {
        if (el.textContent !== agent.action) el.textContent = agent.action;
      });
    });
  };

  // Replaces only the children whose markup changed, keyed by `key`.
  GC.patch = function (container, items) {
    // After the first draw, a card that arrives is one that moved: it walks in.
    var settled = container.__drawn === true;
    container.__drawn = true;
    var old = new Map();
    Array.prototype.forEach.call(container.children, function (el) { old.set(el.dataset.key, el); });
    var previous = null;
    items.forEach(function (item) {
      var el = old.get(item.key);
      if (el && el.__html === item.html) {
        old.delete(item.key);
      } else {
        var template = document.createElement('template');
        template.innerHTML = item.html.trim();
        var fresh = template.content.firstElementChild;
        fresh.dataset.key = item.key;
        fresh.__html = item.html;
        if (settled && (!el || item.walk)) fresh.classList.add('enter');
        if (el) { old.delete(item.key); el.replaceWith(fresh); }
        el = fresh;
      }
      var wanted = previous ? previous.nextElementSibling : container.firstElementChild;
      if (el !== wanted) container.insertBefore(el, wanted);
      previous = el;
    });
    old.forEach(function (el) { el.remove(); });
  };

  GC.where = function (agent) {
    if (agent.surface === 'Desktop') return 'the Claude app';
    if (agent.surface === 'Terminal') return 'Terminal';
    return 'VS Code';
  };

  // The agent's most recent update, in its own words, if it has said anything.
  GC.update = function (agent) {
    var notes = agent.notes || [];
    return notes.length ? notes[notes.length - 1].text : '';
  };

  // The project an agent works in. Agents are grouped by it, and each
  // project wears one colour everywhere, so it is clear at a glance which
  // repository an agent is in.
  GC.repo = function (agent) {
    return agent.repo || { root: agent.cwd, name: agent.project, color: null, order: null };
  };
  GC.repoClass = function (repo) { return repo.color == null ? 'cx' : 'c' + (Number(repo.color) % 8); };
  GC.repoTag = function (agent, extra) {
    var repo = GC.repo(agent);
    return '<span class="pj ' + GC.repoClass(repo) + (extra ? ' ' + extra : '') + '" title="Project: ' + GC.esc(repo.name) + '">' + GC.esc(repo.name) + '</span>';
  };
  // Agents by project. Projects keep the order they were first seen in, so
  // each one stays in the same place.
  GC.byRepo = function (agents) {
    var groups = [], at = {};
    agents.forEach(function (agent) {
      var repo = GC.repo(agent);
      if (at[repo.root] == null) { at[repo.root] = groups.length; groups.push({ repo: repo, agents: [] }); }
      groups[at[repo.root]].agents.push(agent);
    });
    var rank = function (g) { return g.repo.order == null ? 1e9 : g.repo.order; };
    return groups.sort(function (a, b) { return rank(a) - rank(b) || (a.repo.name < b.repo.name ? -1 : a.repo.name > b.repo.name ? 1 : 0); });
  };
  // Draws one section per project into `container`, then the agents inside
  // each. A section is only rebuilt when the project itself changes, so the
  // cards in it keep their animations.
  GC.patchGroups = function (container, groups, shell, items, empty) {
    var outer = groups.map(function (g) { return { key: 'g:' + g.repo.root, html: shell(g) }; });
    if (!outer.length && empty) outer.push({ key: 'empty', html: empty });
    GC.patch(container, outer);
    groups.forEach(function (g, i) {
      var inner = container.children[i] && container.children[i].querySelector('[data-rows]');
      if (inner) GC.patch(inner, items(g));
    });
  };

  // A finished agent's result waits for the person's review until they say
  // they have looked. After that the agent is dormant.
  GC.needsReview = function (agent) { return agent.state.kind === 'not_working' && !agent.reviewed; };
  GC.doneLabel = function (agent) {
    return (agent.state.stopped_early ? 'Stopped early ' : 'Done ') + GC.clock(agent.since);
  };

  GC.kindLabel = function (ask) {
    return ask.kind === 'permission' ? 'Permission' : 'Question';
  };

  // What Jira says about each linked ticket, from the latest snapshot.
  GC.ticketInfo = {};
  GC.setTickets = function (map) { GC.ticketInfo = map || {}; };
  GC.ticketClass = function (key) {
    var info = GC.ticketInfo[key];
    if (!info) return '';
    return info.category === 'done' ? ' s-done' : info.category === 'new' ? ' s-new' : ' s-prog';
  };
  GC.ticketTitle = function (key) {
    var info = GC.ticketInfo[key];
    return info ? info.status + ': ' + info.summary : 'Open in Jira';
  };
  GC.tickets = function (agent) {
    return (agent.tickets || []).map(function (key) {
      var done = GC.ticketInfo[key] && GC.ticketInfo[key].category === 'done';
      return '<span class="tk' + GC.ticketClass(key) + '" role="button" tabindex="0" title="' + GC.esc(GC.ticketTitle(key)) +
        '" data-do="ticket:' + GC.esc(key) + '">' + (done ? '\u2713 ' : '') + GC.esc(key) + '</span>';
    }).join('');
  };

  // One handler for every control: <button data-do="verb:argument">.
  // What an automation says is waiting on the person: "Drafts to review".
  GC.reviewNoun = function (automation) {
    var unit = automation.unit ? automation.unit.charAt(0).toUpperCase() + automation.unit.slice(1) + ' to review' : 'To review';
    return unit;
  };

  GC.actions = {
    ticket: function (key) { GC.invoke('open_ticket', { key: key }); },
    auto: function (id) { GC.invoke('open_automation', { id: id }); }
  };
  document.addEventListener('click', function (event) {
    var el = event.target.closest('[data-do]');
    if (!el) return;
    var parts = el.getAttribute('data-do').split(':');
    var action = GC.actions[parts[0]];
    if (action) { event.stopPropagation(); action(parts.slice(1).join(':'), el); }
  });
  document.addEventListener('keydown', function (event) {
    if ((event.key === 'Enter' || event.key === ' ') && event.target.matches('[role="button"][data-do]')) {
      event.preventDefault();
      event.target.click();
    }
  });
})();
