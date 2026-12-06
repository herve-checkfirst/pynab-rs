/* Sudoku of the rabbit: the page of the game. The server keeps the game (api/game); the page
   sends the moves (api/cell, api/note, api/hint, api/new) and follows the changes, the hints
   given by the rabbit's button included, through the event stream (api/events). */
(function () {
  'use strict';

  /* ---------- Theme: the one chosen in the interface of the rabbit (Day / Night, remembered by
     nabz.js), or asked in the address as there (#nabz=nuit), otherwise the system's. Set before
     the first paint; the style sheet only reads data-theme. ---------- */
  var root = document.documentElement;
  var chosen = null;
  try {
    var asked = /nabz=(auto|jour|nuit)/.exec(location.hash);
    chosen = asked ? asked[1] : localStorage.getItem('nabz-theme');
  } catch (e) { /* private browsing: the system's */ }
  var systemDark = window.matchMedia('(prefers-color-scheme: dark)');
  function applyTheme() {
    var dark = chosen === 'nuit' || (chosen !== 'jour' && systemDark.matches);
    root.setAttribute('data-theme', dark ? 'dark' : 'light');
  }
  applyTheme();
  systemDark.addEventListener('change', applyTheme);

  var TEXTS = {
    fr: {
      back: 'Retour aux services du lapin', services: 'Services', status: 'État de la partie',
      progress: 'Progression', grid: 'Grille de sudoku', notes: 'Notes', hint: 'Indice',
      newGame: 'Nouvelle partie', erase: 'Effacer', chooseLevel: 'Choisissez un niveau.',
      time: 'Temps de jeu', easy: 'Facile', medium: 'Moyen', hard: 'Difficile',
      easyText: 'Une quarantaine de chiffres donnés', mediumText: 'Une trentaine de chiffres donnés',
      hardText: 'Environ 25 chiffres donnés', drawing: 'Le lapin prépare une grille…',
      cancel: 'Annuler', bravo: 'Bravo !', admire: 'Admirer la grille',
      present: 'Lapin connecté', absent: 'Lapin absent',
      tipPresent: 'Appuyez sur la tête du lapin pour révéler une case.',
      tipAbsent: 'Le lapin n’est pas joignable : le jeu continue sans lui.',
      paused: 'Connexion perdue : touchez pour reprendre.',
      row: 'Ligne', column: 'colonne', empty: 'vide', given: 'donné', revealedBy: 'révélé',
      conflict: 'en conflit', notesOf: 'notes', separator: ' : ',
      percent: function (n) { return n + ' %'; },
      solvedIn: function (time, hints) {
        return 'Grille résolue en ' + time + (hints ? ' avec ' + hints + (hints > 1 ? ' indices.' : ' indice.') : ', sans indice !');
      },
      hintAt: function (row, column) { return 'Indice : ligne ' + row + ', colonne ' + column + '.'; },
      conflictAt: 'Ce chiffre est déjà dans la ligne, la colonne ou le bloc.',
      left: function (n) { return n ? 'encore ' + n + ' à placer' : 'tous placés'; },
      error: 'Le Sudoku ne répond pas. Réessayez dans un instant.',
      fixed: 'Cette case ne peut pas changer.', over: 'La partie est finie.',
      invalid: 'Coup invalide.', origin: 'Requête refusée : elle ne vient pas du lapin.',
      tooMany: 'Trop de pages du Sudoku sont ouvertes.'
    },
    en: {
      back: 'Back to the rabbit’s services', services: 'Services', status: 'Game status',
      progress: 'Progress', grid: 'Sudoku grid', notes: 'Notes', hint: 'Hint',
      newGame: 'New game', erase: 'Erase', chooseLevel: 'Choose a level.',
      time: 'Time played', easy: 'Easy', medium: 'Medium', hard: 'Hard',
      easyText: 'About 40 digits given', mediumText: 'About 30 digits given',
      hardText: 'About 25 digits given', drawing: 'The rabbit is preparing a grid…',
      cancel: 'Cancel', bravo: 'Well done!', admire: 'Admire the grid',
      present: 'Rabbit connected', absent: 'Rabbit offline',
      tipPresent: 'Press the rabbit’s head to reveal a cell.',
      tipAbsent: 'The rabbit cannot be reached: the game goes on without it.',
      paused: 'Connection lost: tap to resume.',
      row: 'Row', column: 'column', empty: 'empty', given: 'given', revealedBy: 'revealed',
      conflict: 'in conflict', notesOf: 'notes', separator: ': ',
      percent: function (n) { return n + '%'; },
      solvedIn: function (time, hints) {
        return 'Grid solved in ' + time + (hints ? ' with ' + hints + (hints > 1 ? ' hints.' : ' hint.') : ', with no hints!');
      },
      hintAt: function (row, column) { return 'Hint: row ' + row + ', column ' + column + '.'; },
      conflictAt: 'This digit is already in the row, the column or the block.',
      left: function (n) { return n ? n + ' left to place' : 'all placed'; },
      error: 'Sudoku is not responding. Try again in a moment.',
      fixed: 'This cell cannot change.', over: 'The game is over.',
      invalid: 'Invalid move.', origin: 'Request refused: it does not come from the rabbit.',
      tooMany: 'Too many pages of the Sudoku are open.'
    }
  };
  /* The error messages of the server (web.rs), and their texts; any other: TEXTS.error. */
  var SERVER_MESSAGES = {
    'This cell cannot change.': 'fixed', 'The game is over.': 'over', 'Invalid move.': 'invalid',
    'Origin checking failed.': 'origin', 'Too many pages open.': 'tooMany'
  };
  var CONFETTI = ['#8b5cf6', '#38bdf8', '#34d399', '#fbbf24', '#fb7185'];
  /* The green of the progress on the rabbit (rabbit.rs, GREEN). */
  var GREEN = [0x34, 0xd3, 0x99];

  var t = TEXTS[root.lang] || TEXTS.fr;
  var state = null;          // the last game received (api/game)
  var receivedAt = 0;        // when, for the clock
  var selected = null;       // selected cell, 0-80
  var notesMode = false;
  var stream = null;         // the event stream, while open or opening
  var connecting = false;    // a reconnection is under way
  var cells = [];
  var keys = [];
  var el = {};

  function $(id) { return document.getElementById(id); }
  function row(cell) { return Math.floor(cell / 9); }
  function column(cell) { return cell % 9; }
  function block(cell) { return Math.floor(row(cell) / 3) * 3 + Math.floor(column(cell) / 3); }
  function peers(a, b) { return a !== b && (row(a) === row(b) || column(a) === column(b) || block(a) === block(b)); }
  function digitAt(cell) {
    var clue = +state.clues[cell];
    return clue || +state.entries[cell];
  }
  function clock(seconds) {
    var h = Math.floor(seconds / 3600), m = Math.floor(seconds / 60) % 60, s = seconds % 60;
    var mm = h ? String(m).padStart(2, '0') : String(m);
    return (h ? h + ':' : '') + mm + ':' + String(s).padStart(2, '0');
  }
  /* The server counts at most a few minutes between two moves (game.rs, PAUSE_LIMIT): the clock
     of the page stops where the server's does (clock_stops_in, 0 once won). */
  function elapsed() {
    if (!state) return 0;
    var since = Math.floor((Date.now() - receivedAt) / 1000);
    return state.elapsed + Math.min(since, state.clock_stops_in);
  }

  /* ---------- Building the page ---------- */
  function build() {
    el = {
      board: $('board'), pad: $('pad'), level: $('level'), timer: $('timer'),
      progress: $('progress'), progressBar: $('progress-bar'), progressText: $('progress-text'),
      presence: $('presence'), presenceText: $('presence-text'), tip: $('tip'), hint: $('hint'),
      notes: $('notes'), announce: $('announce'), toast: $('toast'), paused: $('paused'),
      dialog: $('new-dialog'), drawing: $('drawing'), victory: $('victory'), rabbit: document.querySelector('.rabbit')
    };
    document.querySelectorAll('[data-t]').forEach(function (node) { node.textContent = t[node.dataset.t]; });
    document.querySelectorAll('[data-t-label]').forEach(function (node) { node.setAttribute('aria-label', t[node.dataset.tLabel]); });
    el.paused.textContent = t.paused;

    for (var cell = 0; cell < 81; cell++) {
      var button = document.createElement('button');
      button.type = 'button';
      button.className = 'cell r' + row(cell) + ' c' + column(cell);
      button.dataset.cell = cell;
      button.tabIndex = cell === 0 ? 0 : -1;
      button.style.setProperty('--i', row(cell) + column(cell));
      el.board.appendChild(button);
      cells.push(button);
    }
    var erase = $('erase');
    for (var digit = 1; digit <= 9; digit++) {
      var key = document.createElement('button');
      key.type = 'button';
      key.className = 'key';
      key.dataset.digit = digit;
      key.innerHTML = digit + '<span class="left" aria-hidden="true"></span>';
      el.pad.insertBefore(key, erase);
      keys.push(key);
    }

    el.board.addEventListener('click', function (event) {
      var target = event.target.closest('.cell');
      if (target) select(+target.dataset.cell);
    });
    el.pad.addEventListener('click', function (event) {
      var key = event.target.closest('.key');
      if (!key) return;
      enter(key.classList.contains('erase') ? 0 : +key.dataset.digit);
    });
    el.notes.addEventListener('click', function () { setNotes(!notesMode); });
    el.hint.addEventListener('click', askHint);
    $('new').addEventListener('click', openNew);
    $('new-cancel').addEventListener('click', function () { el.dialog.close(); });
    document.querySelectorAll('.level-choice').forEach(function (choice) {
      choice.addEventListener('click', function () { newGame(choice.dataset.level); });
    });
    $('victory-new').addEventListener('click', function () { el.victory.hidden = true; openNew(); });
    $('victory-close').addEventListener('click', function () { el.victory.hidden = true; });
    document.addEventListener('keydown', keyboard);
    /* One way back after a lost connection: a touch anywhere (the banner included), or the page
       shown again. */
    document.addEventListener('pointerdown', resume, true);
    document.addEventListener('visibilitychange', function () {
      if (document.visibilityState === 'visible') resume();
    });
    setInterval(function () { if (state) el.timer.textContent = clock(elapsed()); }, 1000);
  }

  /* ---------- Display ---------- */
  function render() {
    if (!state) return;
    var shown = selected === null ? 0 : digitAt(selected);
    var conflicts = {};
    state.conflicts.forEach(function (cell) { conflicts[cell] = true; });
    var revealed = {};
    state.revealed.forEach(function (cell) { revealed[cell] = true; });
    var counts = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0];

    cells.forEach(function (button, cell) {
      var digit = digitAt(cell);
      var given = +state.clues[cell] !== 0;
      counts[digit]++;
      var list = button.classList;
      list.toggle('given', given);
      list.toggle('revealed', !!revealed[cell]);
      list.toggle('conflict', !!conflicts[cell]);
      list.toggle('selected', cell === selected);
      list.toggle('same', selected !== null && cell !== selected && !!shown && digit === shown);
      list.toggle('area', selected !== null && cell !== selected && !(shown && digit === shown) && peers(cell, selected));
      button.tabIndex = cell === (selected === null ? 0 : selected) ? 0 : -1;

      var label = t.row + ' ' + (row(cell) + 1) + ', ' + t.column + ' ' + (column(cell) + 1) + t.separator;
      var notes = state.notes[cell];
      if (digit) {
        button.innerHTML = '<span class="digit">' + digit + '</span>';
        label += digit + (given ? ' (' + t.given + ')' : revealed[cell] ? ' (' + t.revealedBy + ')' : '');
        if (conflicts[cell]) label += ', ' + t.conflict;
      } else if (notes) {
        var html = '<span class="notes-grid" aria-hidden="true">';
        var listed = [];
        for (var n = 1; n <= 9; n++) {
          var on = notes & (1 << n);
          html += '<span>' + (on ? n : '') + '</span>';
          if (on) listed.push(n);
        }
        button.innerHTML = html + '</span>';
        label += t.notesOf + ' ' + listed.join(' ');
      } else {
        button.textContent = '';
        label += t.empty;
      }
      button.setAttribute('aria-label', label);
    });

    keys.forEach(function (key, index) {
      var left = Math.max(9 - counts[index + 1], 0);
      key.classList.toggle('done', left === 0);
      key.querySelector('.left').textContent = left > 0 ? left : '';
      key.setAttribute('aria-label', (index + 1) + t.separator + t.left(left));
    });

    el.level.textContent = t[state.level];
    el.timer.textContent = clock(elapsed());
    var percent = Math.round(state.progress * 100);
    el.progressBar.style.width = percent + '%';
    el.progressText.textContent = t.percent(percent);
    el.progress.setAttribute('aria-valuenow', percent);
    el.board.classList.toggle('won', state.won);

    el.presence.classList.toggle('on', state.rabbit);
    el.presenceText.textContent = state.rabbit ? t.present : t.absent;
    el.tip.textContent = state.rabbit ? t.tipPresent : t.tipAbsent;
    renderRabbit();
  }

  /* The rabbit of the header shows what the real one shows: LEDs filling with the progress (the
     rule of rabbit.rs, progress_info: each LED its green times its part filled), its nose lit
     while it is connected. */
  function renderRabbit() {
    el.rabbit.classList.toggle('present', state.rabbit);
    var filled = state.won ? 0 : Math.max(0, Math.min(1, state.progress)) * 3;
    ['led-left', 'led-center', 'led-right'].forEach(function (id, index) {
      var part = Math.max(0, Math.min(1, filled - index));
      var led = $(id);
      if (part > 0) {
        led.style.fill = 'rgb(' + GREEN.map(function (c) { return Math.round(c * part); }).join(',') + ')';
      } else {
        led.style.removeProperty('fill');
      }
    });
  }

  function flash(rabbitClass, duration) {
    el.rabbit.classList.add(rabbitClass);
    setTimeout(function () { el.rabbit.classList.remove(rabbitClass); }, duration);
  }

  function animate(cell, name) {
    var button = cells[cell];
    button.classList.remove(name);
    void button.offsetWidth;   // restarts the animation
    button.classList.add(name);
    setTimeout(function () { button.classList.remove(name); }, 1000);
  }

  function say(text) {
    el.announce.textContent = '';
    setTimeout(function () { el.announce.textContent = text; }, 50);
  }

  var toastTimer = 0;
  function toast(text) {
    el.toast.textContent = text;
    el.toast.hidden = false;
    clearTimeout(toastTimer);
    toastTimer = setTimeout(function () { el.toast.hidden = true; }, 3000);
  }

  /* A new game state, from an answer or from the event stream (the same one may come twice, and
     an answer may arrive after a newer event). Its versions count from 0 again at each start of
     the program: a game of another instance is always taken. */
  function apply(next, move) {
    if (state && next.instance === state.instance && next.version < state.version) return;
    var previous = state;
    state = next;
    receivedAt = Date.now();
    var newGame = !previous || previous.clues !== next.clues;
    if (newGame) {
      el.victory.hidden = true;
    } else {
      next.revealed.slice(previous.revealed.length).forEach(function (cell) {
        say(t.hintAt(row(cell) + 1, column(cell) + 1));
        if (selected === null) selected = cell;
        setTimeout(function () { animate(cell, 'pop'); }, 0);
      });
    }
    render();
    if (move && move.digit && next.conflicts.indexOf(move.cell) >= 0) {
      animate(move.cell, 'shake');
      flash('sad', 1000);
      say(t.conflictAt);
    }
    if (!newGame && next.won && !previous.won) celebrate();
  }

  function celebrate() {
    flash('party', 4000);
    var text = t.solvedIn(clock(state.elapsed), state.revealed.length);
    $('victory-text').textContent = text;
    say(t.bravo + ' ' + text);
    var confetti = $('confetti');
    confetti.textContent = '';
    for (var i = 0; i < 90; i++) {
      var piece = document.createElement('i');
      piece.style.setProperty('--x', (Math.random() * 100) + '%');
      piece.style.setProperty('--dx', (Math.random() * 160 - 80) + 'px');
      piece.style.setProperty('--d', (2.4 + Math.random() * 2) + 's');
      piece.style.setProperty('--w', (Math.random() * 0.8) + 's');
      piece.style.setProperty('--r', (360 + Math.random() * 900) + 'deg');
      piece.style.setProperty('--c', CONFETTI[i % CONFETTI.length]);
      confetti.appendChild(piece);
    }
    setTimeout(function () { el.victory.hidden = false; $('victory-new').focus(); }, 700);
  }

  /* ---------- Moves ---------- */
  function select(cell) {
    selected = cell;
    render();
    cells[cell].focus();
  }

  function setNotes(on) {
    notesMode = on;
    el.notes.setAttribute('aria-pressed', on ? 'true' : 'false');
    el.pad.classList.toggle('notes-on', on);
  }

  function enter(digit) {
    if (!state || selected === null || state.won) return;
    if (+state.clues[selected] || state.revealed.indexOf(selected) >= 0) {
      toast(t.fixed);
      return;
    }
    if (notesMode && digit) {
      if (digitAt(selected)) return;
      post('api/note', { cell: selected, digit: digit });
    } else if (digit !== digitAt(selected) || (digit === 0 && state.notes[selected])) {
      /* Erase on an empty cell with notes erases its notes. */
      post('api/cell', { cell: selected, digit: digit });
    }
  }

  /* The hint button waits for the answer: one hint per press. */
  function askHint() {
    el.hint.disabled = true;
    post('api/hint', {}).then(function () { el.hint.disabled = false; });
  }

  function post(path, body) {
    var move = path === 'api/cell' ? body : null;
    return fetch(path, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(body),
      credentials: 'same-origin'
    }).then(function (response) {
      if (loggedOut(response)) return;
      return response.json().then(function (data) {
        if (response.ok) apply(data, move);
        else toast(t[SERVER_MESSAGES[data.message]] || t.error);
      });
    }).catch(function () { toast(t.error); });
  }

  /* Once the session is over, nginx answers every request of the page with 303 to the login
     page of the rabbit: fetch follows it and gets HTML. */
  function loggedOut(response) {
    var html = (response.headers.get('Content-Type') || '').indexOf('text/html') === 0;
    if (response.redirected && html) {
      window.location.href = '/login';
      return true;
    }
    return false;
  }

  function openNew() {
    document.querySelectorAll('.level-choice').forEach(function (choice) {
      choice.classList.toggle('current', state && choice.dataset.level === state.level);
      choice.disabled = false;
    });
    el.drawing.hidden = true;
    el.dialog.showModal();
  }

  function newGame(level) {
    document.querySelectorAll('.level-choice').forEach(function (choice) { choice.disabled = true; });
    el.drawing.hidden = false;
    selected = null;
    post('api/new', { level: level }).then(function () {
      el.dialog.close();
      setNotes(false);
    });
  }

  function keyboard(event) {
    if (el.dialog.open || !el.victory.hidden || event.ctrlKey || event.metaKey || event.altKey) return;
    var key = event.key;
    var moves = { ArrowUp: -9, ArrowDown: 9, ArrowLeft: -1, ArrowRight: 1 };
    if (key in moves) {
      event.preventDefault();
      if (selected === null) { select(40); return; }
      var r = row(selected), c = column(selected);
      if (key === 'ArrowUp') r = (r + 8) % 9;
      if (key === 'ArrowDown') r = (r + 1) % 9;
      if (key === 'ArrowLeft') c = (c + 8) % 9;
      if (key === 'ArrowRight') c = (c + 1) % 9;
      select(r * 9 + c);
    } else if (/^[1-9]$/.test(key)) {
      event.preventDefault();
      enter(+key);
    } else if (key === 'Backspace' || key === 'Delete' || key === '0') {
      event.preventDefault();
      enter(0);
    } else if (key === 'n' || key === 'N') {
      setNotes(!notesMode);
    } else if (key === 'Escape') {
      selected = null;
      render();
    }
  }

  /* ---------- Connection ---------- */
  function load() {
    return fetch('api/game', { credentials: 'same-origin' }).then(function (response) {
      if (loggedOut(response)) return;
      return response.json().then(function (data) { apply(data, null); });
    });
  }

  function listen() {
    var source = new EventSource('api/events');
    stream = source;
    source.addEventListener('game', function (event) {
      el.paused.hidden = true;
      apply(JSON.parse(event.data), null);
    });
    /* The stream is old enough (web.rs, STREAM_LIFETIME): a new one, through nginx's check of
       the session again. */
    source.addEventListener('renew', function () {
      source.close();
      if (stream === source) listen();
    });
    /* The program stops once idle, and the session may end: no blind reconnection, which would
       start the program again for a page nobody looks at; the next touch resumes. */
    source.onerror = function () {
      this.close();
      if (stream === this) stream = null;
      el.paused.hidden = false;
    };
  }

  /* Back after a lost connection: the game again, then a new stream; nothing if a stream is
     open or a reconnection under way. */
  function resume() {
    if (stream || connecting) return;
    connecting = true;
    el.paused.hidden = true;
    load().then(listen).catch(function () {
      toast(t.error);
      el.paused.hidden = false;
    }).then(function () { connecting = false; });
  }

  document.addEventListener('DOMContentLoaded', function () {
    build();
    resume();
  });
})();
