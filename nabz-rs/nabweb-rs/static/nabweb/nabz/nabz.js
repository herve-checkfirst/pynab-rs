/* The common script of the interface, without any library (loaded with defer by base.html).
   - Theme: the choice of the brand bar, kept in the browser (localStorage "nabz-theme");
     theme-head.html applies it before the first paint (data-theme), read here. Psyché adds
     its decor (its fonts are in nabz-psyche.css: the browser loads them once used).
   - Requests: fetch with the CSRF token of the page (X-CSRFToken), as every route expects;
     a network failure becomes an Error with the translated "unreachable" text.
   - Cards: the settings of a service, loaded as a fragment of HTML ([data-card], its URL)
     and replaced by the fragment the server answers. Their behaviours are declared by data
     attributes and handled here by delegation, so a fragment carries no script.
   - Fields outside cards ([data-fields]: the NFC tags page) have the same behaviours of
     visibility (data-shown-when) and pictures (data-picture-of).
   - Dialogs: a button [data-dialog] opens one, [data-close] closes it; a form
     [data-download] in it posts as a classic form (the backup of the System page), its
     passwords cleared once sent, its opener disabled until the page is loaded again (or
     shown again from the cache of the browser, or DOWNLOAD_HOLD later).
   - Refusals: ?refus= taken out of the address, [data-refusal] hidden once its section sends
     a form again.
   - The names of the countries of the page Find a radio, in the language of the page.
   - The badges of the menu, the Rabbit page (state, sleep, volume, sounds, the colour of the
     heartbeat; the drawing follows the rabbit live while the page is visible), the NFC tags
     page and the upgrade of the System page.
   Every text shown is rendered and translated by the server: in the page, or in data-text-*
   attributes read here (pageText). Data from JSON is inserted with textContent; only HTML
   fragments rendered (and escaped) by the server are parsed. */
(function () {
  'use strict';

  var root = document.documentElement;

  // ---------- Theme ----------

  var THEME_KEY = 'nabz-theme';

  // The theme in place: the data-theme of theme-head.html (light, dark, psyche, vt323, aqua), or
  // none
  // (auto: the theme of the device).
  function currentTheme() {
    return root.getAttribute('data-theme') || 'auto';
  }

  function applyTheme(name) {
    if (name === 'auto') root.removeAttribute('data-theme');
    else root.setAttribute('data-theme', name);
    if (name === 'psyche') buildDecor();
  }

  function setUpThemeChoice() {
    var choice = document.getElementById('theme-choice');
    if (!choice) return;
    choice.value = currentTheme();
    choice.addEventListener('change', function () {
      try { localStorage.setItem(THEME_KEY, choice.value); } catch (e) { /* private browsing */ }
      applyTheme(choice.value);
    });
  }

  // The decor of Psyché: constant drawings, no data.
  var INK = '#132e5d';

  // The Nabaztag: a bell body, two ears; spiral eyes, a blissful smile and bubbles.
  var bunnyCount = 0;
  function bunny(colours, ears) {
    var id = 'nabz-bunny-' + (++bunnyCount);
    var stroke = ' stroke="' + INK + '" stroke-width="2.5" stroke-linejoin="round"';
    var spiral = 'm-4 0 a4 4 0 1 1 8 0 a3 3 0 1 1 -6 0 a2 2 0 1 1 4 0" fill="none" stroke="' + INK + '" stroke-width="1.6" stroke-linecap="round"/>';
    var bubble = function (cx, cy, r) {
      return '<circle class="bubble" cx="' + cx + '" cy="' + cy + '" r="' + r + '" fill="#fff" stroke="' + INK + '" stroke-width="1.2"/>';
    };
    return '<svg viewBox="0 0 80 104" aria-hidden="true">' +
      '<defs><linearGradient id="' + id + '" x1="0" y1="0" x2="1" y2="1">' +
      '<stop offset="0" stop-color="' + colours[0] + '"/><stop offset="1" stop-color="' + colours[1] + '"/></linearGradient></defs>' +
      '<g class="ear-left"><ellipse cx="29" cy="24" rx="7.5" ry="21" transform="rotate(-14 29 42)" fill="' + ears + '"' + stroke + '/></g>' +
      '<g class="ear-right"><ellipse cx="51" cy="24" rx="7.5" ry="21" transform="rotate(16 51 42)" fill="' + ears + '"' + stroke + '/></g>' +
      '<path d="M13 98 C11 66 22 45 40 45 C58 45 69 66 67 98 Z" fill="url(#' + id + ')"' + stroke + '/>' +
      '<ellipse cx="40" cy="99" rx="29" ry="4" fill="' + INK + '" opacity=".35"/>' +
      '<path class="spiral" d="M30 64 ' + spiral +
      '<path class="spiral reverse" d="M50 64 ' + spiral +
      '<circle cx="24" cy="73" r="3.2" fill="#ff7eb6" opacity=".7"/><circle cx="56" cy="73" r="3.2" fill="#ff7eb6" opacity=".7"/>' +
      '<path d="M33 74 Q40 82 47 74" fill="#fff" stroke="' + INK + '" stroke-width="2" stroke-linecap="round"/>' +
      bubble(62, 46, 3) + bubble(66, 40, 2.2) + bubble(60, 36, 1.6) +
      '</svg>';
  }

  // A leaning mushroom: curved yellow stem, orange cap with cream dots.
  function mushroom(cap, dots) {
    var stroke = ' stroke="' + INK + '" stroke-width="2.6" stroke-linejoin="round"';
    var thin = ' stroke="' + INK + '" stroke-width="1.6"';
    var dot = function (cx, cy, rx, ry) {
      return '<ellipse cx="' + cx + '" cy="' + cy + '" rx="' + rx + '" ry="' + ry + '" fill="' + dots + '"' + thin + '/>';
    };
    return '<svg viewBox="0 0 90 100" aria-hidden="true">' +
      '<path d="M30 98 C26 80 30 62 44 50 C50 46 56 46 58 50 C46 60 42 78 46 98 Z" fill="#edbc3c"' + stroke + '/>' +
      '<g transform="rotate(-16 52 34)">' +
      '<path d="M18 44 C14 20 34 4 54 6 C74 8 88 24 84 42 C78 50 70 46 64 48 C56 51 50 56 40 54 C30 52 24 50 18 44 Z" fill="' + cap + '"' + stroke + '/>' +
      dot(36, 22, 6, 5) + dot(58, 16, 5, 4.5) + dot(72, 34, 5.5, 5) + dot(48, 40, 4.5, 4) +
      '</g></svg>';
  }

  function flower(petals, heart) {
    var drawing = '';
    for (var i = 0; i < 8; i++) {
      drawing += '<ellipse cx="30" cy="13" rx="7" ry="12" transform="rotate(' + (i * 45) + ' 30 30)" fill="' + petals + '" stroke="' + INK + '" stroke-width="2"/>';
    }
    return '<svg viewBox="0 0 60 60" aria-hidden="true">' + drawing +
      '<circle cx="30" cy="30" r="8" fill="' + heart + '" stroke="' + INK + '" stroke-width="2"/></svg>';
  }

  // A seventies rainbow: thick bands outlined in ink.
  function rainbow() {
    var drawing = '<svg viewBox="0 0 400 210" aria-hidden="true">';
    ['#db6c36', '#ffd64f', '#e18ab7', '#6184c2'].forEach(function (colour, i) {
      var r = 190 - i * 34;
      var arc = 'M' + (200 - r) + ' 205 A' + r + ' ' + r + ' 0 0 1 ' + (200 + r) + ' 205';
      drawing += '<path d="' + arc + '" fill="none" stroke="' + INK + '" stroke-width="34"/>' +
        '<path d="' + arc + '" fill="none" stroke="' + colour + '" stroke-width="28"/>';
    });
    return drawing + '</svg>';
  }

  // The edge of the band: cream dripping on the periwinkle.
  function drips() {
    var path = 'M0 0 H1200 V40';
    var x = 1200;
    var sizes = [[60, 70], [45, 120], [80, 55], [50, 140], [70, 80], [40, 105], [90, 60], [55, 130], [65, 75], [48, 115], [75, 90], [60, 60], [45, 100], [70, 125], [50, 70], [60, 95], [52, 80], [56, 110], [50, 65]];
    for (var i = 0; x > 0; i++) {
      var w = sizes[i % sizes.length][0], h = sizes[i % sizes.length][1];
      var x2 = Math.max(0, x - w);
      var m = (x + x2) / 2;
      path += ' C' + (x - 8) + ' 40 ' + (m + w * .32) + ' ' + h + ' ' + m + ' ' + h +
        ' C' + (m - w * .32) + ' ' + h + ' ' + (x2 + 8) + ' 40 ' + x2 + ' 40';
      x = x2;
    }
    return '<svg viewBox="0 0 1200 150" preserveAspectRatio="none" aria-hidden="true"><path d="' + path + ' V0 Z" fill="#f7ece3"/></svg>';
  }

  var decorBuilt = false;
  function buildDecor() {
    if (decorBuilt) return;
    decorBuilt = true;
    var html = '<div class="band">' + drips() + '</div>' +
      '<div class="rainbow r1">' + rainbow() + '</div><div class="rainbow r2">' + rainbow() + '</div>';
    [[150, '9%', '95s', '-10s'], [230, '74%', '120s', '-70s'], [120, '40%', '80s', '-35s'], [190, '86%', '140s', '-100s']]
      .forEach(function (c) {
        html += '<div class="cloud" style="--w:' + c[0] + 'px;top:' + c[1] + ';--d:' + c[2] + ';--delay:' + c[3] + '"></div>';
      });
    [['#e18ab7', '#ffd64f', '2.5%', '30%'], ['#6184c2', '#ffd64f', '95%', '18%'], ['#ffd64f', '#db6c36', '94%', '50%'], ['#fffcfa', '#e18ab7', '1.5%', '64%'], ['#9ad7b5', '#ffd64f', '46%', '92%']]
      .forEach(function (f, i) {
        html += '<div class="flower" style="left:' + f[2] + ';top:' + f[3] + ';--d:' + (14 + i * 4) + 's;width:' + (34 + (i % 3) * 14) + 'px">' + flower(f[0], f[1]) + '</div>';
      });
    [['#db6c36', '#fffcfa', '6%', 84, '3.2s', '0s'], ['#e18ab7', '#fffcfa', '18%', 60, '2.7s', '-1s'], ['#6184c2', '#ffeab2', '80%', 74, '3.6s', '-.6s'],
     ['#f77a3b', '#fffcfa', '91%', 56, '2.9s', '-1.8s'], ['#5aa4e3', '#fffcfa', '68%', 48, '3.1s', '-2.3s']]
      .forEach(function (c) {
        html += '<div class="mushroom" style="left:' + c[2] + ';width:' + c[3] + 'px;--d:' + c[4] + ';--delay:' + c[5] + '">' + mushroom(c[0], c[1]) + '</div>';
      });
    [[['#ff5fa2', '#ffd64f'], '#6184c2', '1.2%', '12%', 70, '9s', '0s', '16s'],
     [['#6184c2', '#9ad7b5'], '#db6c36', '93%', '28%', 64, '11s', '-3s', '12s'],
     [['#ffd64f', '#db6c36'], '#e18ab7', '1.5%', '44%', 58, '8s', '-5s', '20s'],
     [['#9ad7b5', '#6184c2'], '#ffd64f', '93.5%', '58%', 62, '10s', '-2s', '14s'],
     [['#c4a8ff', '#ff5fa2'], '#9ad7b5', '30%', '80%', 72, '12s', '-7s', '18s'],
     [['#db6c36', '#e18ab7'], '#6184c2', '60%', '84%', 56, '9.5s', '-4s', '22s']]
      .forEach(function (b) {
        html += '<div class="bunny" style="left:' + b[2] + ';top:' + b[3] + ';width:' + b[4] + 'px;--d:' + b[5] + ';--delay:' + b[6] + ';--c:' + b[7] + '">' + bunny(b[0], b[1]) + '</div>';
      });
    var decor = document.createElement('div');
    decor.id = 'nabz-trip';
    decor.setAttribute('aria-hidden', 'true');
    decor.innerHTML = html;
    document.body.insertBefore(decor, document.body.firstChild);
  }

  // ---------- Requests, messages, confirmation ----------

  function csrfToken() {
    var meta = document.querySelector('meta[name="csrf-token"]');
    return meta ? meta.content : '';
  }

  // A translated text: the data-text-NAME of the closest element that has it, from `from`
  // (a section of the page), or of <body> (the texts of every page, base.html).
  function pageText(name, from) {
    var attribute = 'data-text-' + name;
    var holder = from && from.closest('[' + attribute + ']');
    return (holder || document.body).getAttribute(attribute) || '';
  }

  // Says `text` in the zone role="status" `zone` (an .alert of `kind`: ok, info, bad): shown
  // empty, then filled, so that screen readers say it (as doneForGood); `focus`: the zone
  // then takes the focus (its buttons are gone).
  function sayIn(zone, text, kind, focus) {
    zone.className = 'alert ' + kind;
    zone.textContent = '';
    zone.hidden = false;
    setTimeout(function () {
      zone.textContent = text;
      if (focus) {
        zone.tabIndex = -1;
        zone.focus();
      }
    }, 100);
  }

  // fetch with the CSRF token. body: URLSearchParams (a form), a plain object (JSON), or
  // nothing. X-Requested-With: a lost session answers 401 instead of the login page. The
  // network failing (TypeError of fetch, worded by each browser): an Error saying so, with
  // error.network.
  function request(method, url, body) {
    var headers = { 'X-CSRFToken': csrfToken(), 'X-Requested-With': 'XMLHttpRequest' };
    if (body && !(body instanceof URLSearchParams)) {
      headers['Content-Type'] = 'application/json';
      body = JSON.stringify(body);
    }
    return fetch(url, { method: method, headers: headers, body: body, credentials: 'same-origin' })
      .then(function (response) {
        if (response.status === 401) location.assign('/login');
        return response;
      }, function () {
        throw unreachable();
      });
  }

  function unreachable() {
    var error = new Error(pageText('unreachable'));
    error.network = true;
    return error;
  }

  // The Error of a refused answer, `answer` its JSON (null: none): its "message", the
  // answer kept in error.answer (the class and state of a refusal of nabd). Without JSON:
  // 502, 503 or 504 come from nginx, the interface out of reach (it restarts): error.network;
  // else the plain words of server-error, the status kept in error.status (not shown: a
  // number says nothing to the person).
  function refusedBy(response, answer) {
    var error;
    if (answer) {
      error = new Error(answer.message || pageText('server-error'));
      error.answer = answer;
    } else if ([502, 503, 504].indexOf(response.status) >= 0) {
      error = unreachable();
    } else {
      error = new Error(pageText('server-error'));
    }
    error.status = response.status;
    return error;
  }

  // The JSON of an answer, null if it is not JSON.
  function jsonOf(response) {
    return response.json().catch(function () { return null; });
  }

  // The answer itself, unread, if it succeeded (2xx: a card in HTML, a JSON whose "status"
  // the caller reads); else the Error of its refusal. checkedAnswer, below, also reads it.
  function accepted(response) {
    if (response.ok) return Promise.resolve(response);
    return jsonOf(response).then(function (answer) { throw refusedBy(response, answer); });
  }

  // The JSON of an answer that succeeded (2xx), whatever its "status"; else an Error.
  function acceptedAnswer(response) {
    return accepted(response).then(jsonOf).then(function (answer) {
      if (!answer) throw new Error(pageText('server-error'));
      return answer;
    });
  }

  // A JSON answer of the convention of the routes, read: {"status": "ok", …}; else (a
  // refusal, another "status") the Error of its refusal. Unlike accepted(), it reads the
  // answer, and refuses an answer of 2xx whose "status" is not "ok".
  function checkedAnswer(response) {
    return jsonOf(response).then(function (answer) {
      if (response.ok && (!answer || !answer.status || answer.status === 'ok')) return answer || {};
      throw refusedBy(response, answer);
    });
  }

  // A message in the zone of base.html ([data-toast-zone], role="status", empty from the
  // start: screen readers say what comes in it). A success goes away after TOAST_TIME; a
  // failure stays until its Close button, which gives the focus back to where it was; `kept`:
  // stays until the next message too (a request running).
  var TOAST_TIME = 6000;
  var toastTimer;
  function notify(message, failed, kept) {
    var zone = document.querySelector('[data-toast-zone]');
    if (!zone) return;   // the login page: no message of a script there
    clearTimeout(toastTimer);
    var toast = document.createElement('div');
    toast.className = 'toast' + (failed ? ' bad' : '');
    var text = document.createElement('span');
    text.textContent = message;
    toast.appendChild(text);
    if (failed) {
      var before = document.activeElement;
      var close = document.createElement('button');
      close.type = 'button';
      close.textContent = pageText('close');
      close.addEventListener('click', function () {
        zone.textContent = '';
        focusBack(before);
      });
      toast.appendChild(close);
    } else if (!kept) {
      toastTimer = setTimeout(function () { zone.textContent = ''; }, TOAST_TIME);
    }
    zone.replaceChildren(toast);
  }

  // Gives the focus back to `before`, where it was when a failure was shown. Its card may have
  // been replaced meanwhile (`before` no longer in the page): then the control of the new card
  // that stands for it, else that card; never <body>.
  function focusBack(before) {
    if (!before || before === document.body) return;
    if (before.isConnected) {
      before.focus();
      return;
    }
    var card = cardOf(before);
    var url = card && card.getAttribute('data-card');
    var fresh = url && Array.prototype.filter.call(document.querySelectorAll('[data-card]'), function (element) {
      return element.getAttribute('data-card') === url;
    })[0];
    if (fresh) sameControl(fresh, card, before).focus();
  }

  // The confirmation dialog of base.html: resolves to true if confirmed.
  function confirmAction(question, confirmLabel, explanation) {
    var dialog = document.getElementById('confirm-dialog');
    // A browser without <dialog> (before Safari 15.4): its own question.
    if (!dialog.showModal) return Promise.resolve(window.confirm(question));
    dialog.querySelector('[data-question]').textContent = question;
    var note = dialog.querySelector('[data-explanation]');
    note.textContent = explanation || '';
    note.hidden = !explanation;
    dialog.querySelector('button[value="ok"]').textContent = confirmLabel || pageText('confirm');
    dialog.returnValue = '';
    dialog.showModal();
    return new Promise(function (resolve) {
      dialog.addEventListener('close', function () { resolve(dialog.returnValue === 'ok'); }, { once: true });
    });
  }

  // Asks for confirmation when the element has data-confirm (the question; data-confirm-note
  // explains; data-confirm-label, or the text of the button, confirms).
  function confirmed(element, button) {
    var question = element.getAttribute('data-confirm');
    if (!question) return Promise.resolve(true);
    var label = element.getAttribute('data-confirm-label') || (button || element).textContent.trim();
    return confirmAction(question, label, element.getAttribute('data-confirm-note'));
  }

  // A button disabled while its request runs. Disabled, it may lose the focus (to <body>):
  // given back at the end if nothing else took it meanwhile.
  function busy(button, running) {
    if (!button) return;
    if (running) button.hadFocus = document.activeElement === button;
    button.disabled = running;
    button.classList.toggle('busy', running);
    if (!running && button.hadFocus && button.isConnected &&
        (!document.activeElement || document.activeElement === document.body)) {
      button.focus();
    }
  }

  // ---------- Dialogs ----------
  // button[data-dialog="ID"] opens the <dialog id="ID">; its first field takes the focus.
  // button[data-close] in a dialog closes it (a plain button: Enter in a field submits the
  // form with its first submit button, never Cancel). A dialog that closes, however, clears
  // its passwords.
  // form[data-download] in a dialog: a classic POST, so that the browser downloads the answer
  // (or shows the page that refuses it). Once the browser has read the fields, the dialog
  // closes; the buttons that open it stay disabled and [data-download-started="ID"] is shown
  // until the page is loaded again: the browser does not say when a download ends, and a
  // second request would only be refused while the first one runs. After DOWNLOAD_HOLD, or
  // when the page is shown again from the cache of the browser (Back: pageshow), they come
  // back anyway.
  var DOWNLOAD_HOLD = 10 * 60 * 1000;

  // A button that copies its data-copy (a key to give): the clipboard of the browser, or, on
  // a page in plain HTTP (no clipboard there), a field selected for a moment.
  function copyText(text) {
    if (navigator.clipboard && window.isSecureContext) return navigator.clipboard.writeText(text);
    return new Promise(function (resolve, reject) {
      var field = document.createElement('textarea');
      field.value = text;
      field.setAttribute('readonly', '');
      field.style.position = 'fixed';
      field.style.opacity = '0';
      document.body.appendChild(field);
      field.select();
      var copied = false;
      try { copied = document.execCommand('copy'); } catch (error) { copied = false; }
      document.body.removeChild(field);
      if (copied) resolve(); else reject(new Error('copy'));
    });
  }

  document.addEventListener('click', function (event) {
    var button = event.target.closest('button[data-copy]');
    if (!button) return;
    copyText(button.getAttribute('data-copy')).then(function () {
      notify(pageText('copied', button));
    }, function () {
      notify(pageText('copy-failed', button), true);
    });
  });

  document.addEventListener('click', function (event) {
    var button = event.target.closest('button[data-dialog]');
    if (!button) return;
    var dialog = document.getElementById(button.getAttribute('data-dialog'));
    if (!dialog || !dialog.showModal) return;
    dialog.showModal();
    var field = dialog.querySelector('input:not([type="hidden"])');
    if (field) field.focus();
  });

  document.addEventListener('click', function (event) {
    var button = event.target.closest('dialog button[data-close]');
    if (button) button.closest('dialog').close();
  });

  // "close" does not bubble: caught on its way down.
  document.addEventListener('close', function (event) {
    if (event.target.tagName !== 'DIALOG') return;
    event.target.querySelectorAll('input[type="password"]').forEach(function (field) { field.value = ''; });
  }, true);

  function holdDownload(id, held) {
    document.querySelectorAll('button[data-dialog="' + id + '"]').forEach(function (button) { button.disabled = held; });
    document.querySelectorAll('[data-download-started="' + id + '"]').forEach(function (note) { note.hidden = !held; });
  }

  document.addEventListener('submit', function (event) {
    var form = event.target;
    if (!form.matches('form[data-download]')) return;
    var dialog = form.closest('dialog');
    setTimeout(function () {
      if (!dialog) return;
      dialog.close();
      holdDownload(dialog.id, true);
      setTimeout(function () { holdDownload(dialog.id, false); }, DOWNLOAD_HOLD);
    }, 0);
  });

  // A page restored from the cache of the browser (Back) is not loaded again.
  window.addEventListener('pageshow', function (event) {
    if (!event.persisted) return;
    document.querySelectorAll('[data-download-started]').forEach(function (note) {
      holdDownload(note.getAttribute('data-download-started'), false);
    });
  });

  // ---------- Refusals ----------
  // A form of the System page refused comes back with ?refus=CODE in the address, and its
  // section shows why ([data-refusal]). The code is taken out of the address at once (a reload
  // does not say it again), and the message hidden as soon as a form of its section is sent.

  function forgetRefusal() {
    var url = new URL(window.location.href);
    if (!url.searchParams.has('refus')) return;
    url.searchParams.delete('refus');
    history.replaceState(history.state, '', url.pathname + url.search + url.hash);
  }

  // A plain form (not a card) with data-confirm (the removal of an SSH key), or sent by a
  // button with data-confirm (Remove the password, beside Change the password): asked first,
  // then sent as the browser sends it (form.submit() does not fire "submit" again).
  document.addEventListener('submit', function (event) {
    var form = event.target;
    var submitter = event.submitter;
    var asking = submitter && submitter.hasAttribute('data-confirm') ? submitter : form;
    if (form.matches('[data-card-form]') || !asking.hasAttribute('data-confirm')) return;
    event.preventDefault();
    confirmed(asking, submitter).then(function (yes) {
      if (!yes) return;
      // The button pressed, its name and value sent as by the browser.
      if (submitter && submitter.name) {
        var pressed = document.createElement('input');
        pressed.type = 'hidden';
        pressed.name = submitter.name;
        pressed.value = submitter.value;
        form.appendChild(pressed);
      }
      form.submit();
    });
  });

  document.addEventListener('submit', function (event) {
    var section = event.target.closest('section');
    if (!section) return;
    section.querySelectorAll('[data-refusal]').forEach(function (refusal) { refusal.hidden = true; });
  });

  // ---------- Cards ----------
  // A card: an element [data-card="<its URL>"]. Inside:
  //   form[data-card-form]       sends its fields to its action (POST, or data-method; data-action
  //                               adds action=…; data-encoding="json" sends JSON); the answer, a
  //                               fragment of HTML, replaces the card;
  //   button[data-action]        sends action=… (and data-id as id) with the fields of its form;
  //   select[data-action]        the same on a change, with its own value;
  //   input[data-autosave]       submits its form on a change (the on/off switch of a row);
  //   input[data-bool]           a checkbox sent as true or false;
  //   button[data-reload]        loads the card again (Reset);
  //   input[data-view]           a choice of what the card shows, sent nowhere (the period of
  //                               the charts of the room): kept when the card is replaced;
  //   [data-card-message]        in an answered fragment: the confirmation or the refusal of
  //                               the action just done, by the control that sent it; shown and
  //                               focused (see replaceCard). Only the answer of that action:
  //                               never a lasting state (a code shown, a note "asked"), which
  //                               would take the focus and the "Saved." of every other action
  //                               of the card (the server passes what it has just done, so that
  //                               the template marks the state only then). Without one, a form
  //                               saved says "Saved." and the focus goes back to the same
  //                               control in the new card;
  //   form[data-no-saved-toast]  a form that saves nothing (cancel, leave): no "Saved.";
  //   [data-shown-when="f=v"]    shown only while the field f is v (a fieldset hidden so is
  //                               also disabled: its fields are not sent);
  //   img[data-picture-of="f"]   shows data-picture-src, its {} replaced by the value of f;
  //   [data-count-of="f"]        the number of characters of the field f;
  //   [data-card-refresh="s"]    on the card: loaded again every s seconds while it says so
  //                               (followCard).
  // The two rules of fields (shown-when, picture-of) also hold in an element [data-fields].
  // A refusal in JSON shows its message in [data-card-error], or in a toast.

  function cardOf(element) {
    return element.closest('[data-card]');
  }

  // The <details> of a card that opens: the card itself, or the one in a row with its switch
  // beside (.service-row); null for a card that does not open (a section).
  function rowOf(card) {
    return card.matches('details') ? card : card.querySelector(':scope > details');
  }

  // Where the rules of fields apply: a card, or an element [data-fields].
  function scopeOf(element) {
    return element.closest('[data-card], [data-fields]');
  }

  // The value of a field of a card, as it would be sent ('' when not sent).
  function fieldValue(card, name) {
    var value = '';
    card.querySelectorAll('[name="' + name + '"]').forEach(function (field) {
      if (field.type === 'checkbox') {
        if (field.hasAttribute('data-bool')) value = field.checked ? 'true' : 'false';
        else if (field.checked) value = field.value;
      } else if (field.type === 'radio') {
        if (field.checked) value = field.value;
      } else {
        value = field.value;
      }
    });
    return value;
  }

  // The fields of a form as a browser sends them, the checkboxes [data-bool] as true or false.
  function formFields(form, submitter) {
    var fields = new URLSearchParams();
    if (!form) {
      fields.set('csrfmiddlewaretoken', csrfToken());
      return fields;
    }
    var data = submitter ? new FormData(form, submitter) : new FormData(form);
    data.forEach(function (value, name) {
      if (typeof value === 'string') fields.append(name, value);
    });
    // The button pressed, set by hand too: before Safari 16.4 (iPadOS 15…), FormData ignores
    // its second argument, and the server would never hear "yes" (all_rabbits_confirmed).
    if (submitter && submitter.name) fields.set(submitter.name, submitter.value);
    Array.prototype.forEach.call(form.elements, function (field) {
      if (field.type === 'checkbox' && field.name && field.hasAttribute('data-bool')) {
        fields.set(field.name, field.checked ? 'true' : 'false');
      }
    });
    return fields;
  }

  function showCardError(card, message) {
    var slot = card && card.querySelector('[data-card-error]');
    if (slot) {
      slot.textContent = message;
      slot.hidden = false;
    } else {
      notify(message, true);
    }
  }

  // The message of an answered card ([data-card-message]), if it says something.
  function cardMessage(card) {
    var message = card.querySelector('[data-card-message]');
    return message && !message.hidden && message.textContent.trim() ? message : null;
  }

  // Opens the closed <details> of `card` around `element` (`card` itself may be one).
  function openAround(element, card) {
    var details = element.closest('details');
    while (details && card.contains(details)) {
      details.open = true;
      details = details.parentElement && details.parentElement.closest('details');
    }
  }

  var FOCUSABLE = 'a[href], button, input:not([type="hidden"]), select, textarea, summary, [tabindex]';

  function canTakeFocus(element) {
    return !element.disabled && element.getClientRects().length > 0;
  }

  // What tells a control from the others of its card: its name, its action, its id; the value
  // of a button or a choice (not of a field: it is what was typed).
  function controlKey(element) {
    var choice = element.tagName === 'BUTTON' || element.type === 'radio' || element.type === 'checkbox';
    return [element.tagName, element.type, element.getAttribute('name'), element.getAttribute('data-action'),
      element.getAttribute('data-id'), choice ? element.getAttribute('value') : ''].join('\n');
  }

  // In the new card `fresh`, the control that stands for `origin` of the old `card`: the same
  // id, else the same key (the same rank among those of that key), else the same rank among
  // the controls; else the first control, else the card itself.
  function sameControl(fresh, card, origin) {
    if (origin.id) {
      var byId = fresh.querySelector('#' + CSS.escape(origin.id));
      if (byId && canTakeFocus(byId)) return byId;
    }
    var key = controlKey(origin);
    var keyed = function (element) { return controlKey(element) === key; };
    var before = Array.prototype.filter.call(card.querySelectorAll(FOCUSABLE), keyed);
    var after = Array.prototype.filter.call(fresh.querySelectorAll(FOCUSABLE), keyed).filter(canTakeFocus);
    if (after.length) return after[Math.min(Math.max(before.indexOf(origin), 0), after.length - 1)];
    var controls = Array.prototype.filter.call(fresh.querySelectorAll(FOCUSABLE), canTakeFocus);
    if (controls.length) {
      var rank = Array.prototype.indexOf.call(card.querySelectorAll(FOCUSABLE), origin);
      return controls[Math.min(Math.max(rank, 0), controls.length - 1)];
    }
    fresh.setAttribute('tabindex', '-1');
    return fresh;
  }

  // Puts the fragment `html` in place of `card`: the open state of a <details> and the choices
  // of what it shows (input[data-view], by their id) stay. After an action (`origin`: the
  // control that sent it), the focus never falls back on <body>: it goes to the message of the
  // new card ([data-card-message], scrolled to the middle of the screen), or else to the
  // control of the new card that stands for `origin`. A message in a
  // closed row (its switch, outside the <details>, sent the action): a refusal or a warning
  // opens the row; a confirmation ("ok") leaves it closed and is said in a toast. Returns the
  // new card.
  function replaceCard(card, html, origin) {
    var template = document.createElement('template');
    template.innerHTML = html.trim();
    var fresh = template.content.firstElementChild;
    if (!fresh) return card;
    var row = rowOf(card), freshRow = rowOf(fresh);
    if (row && freshRow && row.open) freshRow.open = true;
    var views = Array.prototype.map.call(card.querySelectorAll('input[data-view]:checked'), function (choice) {
      return choice.id;
    });
    card.replaceWith(fresh);
    views.forEach(function (id) {
      var choice = id && fresh.querySelector('#' + CSS.escape(id));
      if (choice) choice.checked = true;
    });
    prepare(fresh);
    if (!origin) return fresh;
    var message = cardMessage(fresh);
    if (message && !message.classList.contains('ok')) openAround(message, fresh);
    if (message && message.getClientRects().length) {
      var still = window.matchMedia('(prefers-reduced-motion: reduce)').matches;
      message.setAttribute('tabindex', '-1');
      message.scrollIntoView({ block: 'center', behavior: still ? 'auto' : 'smooth' });
      message.focus({ preventScroll: true });
    } else {
      if (message) notify(message.textContent.trim(), message.classList.contains('bad'));
      sameControl(fresh, card, origin).focus({ preventScroll: true });
    }
    return fresh;
  }

  // The control of `card` an action comes from: the one that has the focus (the switch, the
  // select…), else the button pressed (Safari does not focus a button clicked).
  function originIn(card, button) {
    var focused = document.activeElement;
    return focused && focused !== card && card.contains(focused) ? focused : button || null;
  }

  // Sends to a card's URL; the answered fragment replaces the card. A fragment that refuses
  // (an error status in HTML) replaces it too: it says why itself. `options.saving`: a form or
  // a choice sent, which, accepted and without a message of its own in the new card, says
  // "Saved.".
  function sendCard(card, method, url, body, button, options) {
    // Replaced meanwhile (loaded again while a confirmation was asked): its new self.
    if (!card.isConnected) card = document.querySelector('[data-card="' + CSS.escape(card.getAttribute('data-card')) + '"]') || card;
    var saving = Boolean(options && options.saving);
    var error = card.querySelector('[data-card-error]');
    if (error) error.hidden = true;
    var origin = originIn(card, button);
    busy(button, true);
    return request(method, url, body).then(function (response) {
      var type = response.headers.get('Content-Type') || '';
      if (type.indexOf('text/html') === 0) {
        return response.text().then(function (html) {
          var fresh = replaceCard(card, html, origin);
          if (saving && response.ok && !cardMessage(fresh)) notify(pageText('saved'));
          else if (!cardMessage(fresh)) announce(card, fresh);
        });
      }
      return acceptedAnswer(response);
    }).catch(function (failure) {
      showCardError(card, failure.message);
    }).then(function (answer) {
      busy(button, false);
      return answer;
    });
  }

  // Loads a card (again: Reset, its button `origin`).
  function loadCard(card, origin) {
    return request('GET', card.getAttribute('data-card')).then(accepted).then(function (response) {
      return response.text().then(function (html) { return replaceCard(card, html, origin); });
    }).catch(function (failure) {
      var slot = card.querySelector('.summary-text') || card;
      slot.textContent = failure.message;
      slot.classList.add('bad');
    });
  }

  // Whether someone is typing in `card`, or answering a confirmation (its <dialog> is outside
  // the card): a card loaded again would take that away. A button or a <summary> with the focus
  // is no reason to wait: the focus comes back to the same control of the new card.
  function inUse(card) {
    var active = document.activeElement;
    return Boolean(document.querySelector('dialog[open]')) || (card.contains(active) &&
      active.matches('input:not([type="checkbox"]):not([type="radio"]), select, textarea'));
  }

  // Says in a toast (read by screen readers) what changed between `card` and its new self
  // `fresh`: the end of a pairing window ([data-said-paired] and [data-said-none] on the window,
  // the phones in [data-phones], each by its [data-id] and [data-name]), else the sentence of
  // the state of the card ([data-card-said], a failure with [data-card-said-bad]) if it changed.
  function announce(card, fresh) {
    var opened = card.querySelector('[data-said-paired]');
    var phones = fresh.querySelector('[data-phones]');
    if (opened && phones && !fresh.querySelector('[data-said-paired]')) {
      var known = Array.prototype.map.call(card.querySelectorAll('[data-phones] [data-id]'), function (phone) {
        return phone.getAttribute('data-id');
      });
      var paired = Array.prototype.filter.call(phones.querySelectorAll('[data-id]'), function (phone) {
        return known.indexOf(phone.getAttribute('data-id')) < 0;
      })[0];
      notify(paired ? opened.getAttribute('data-said-paired').replace('%(name)s', paired.getAttribute('data-name'))
        : opened.getAttribute('data-said-none'));
      return;
    }
    var said = fresh.getAttribute('data-card-said');
    if (said && said !== card.getAttribute('data-card-said')) notify(said, fresh.hasAttribute('data-card-said-bad'));
  }

  // A card that says a state about to change by itself ([data-card-refresh]="seconds": the
  // Bluetooth speaker being turned on, its pairing window) is loaded again after that long,
  // while it says so, the focus kept on the same control, and what changed said (announce);
  // never under the hands of someone typing in it or confirming (inUse), nor in a hidden tab:
  // tried again later.
  function followCard(card) {
    var seconds = Number(card.getAttribute('data-card-refresh'));
    if (!(seconds > 0)) return;
    setTimeout(function again() {
      if (!card.isConnected) return;
      if (document.hidden || inUse(card)) {
        setTimeout(again, seconds * 1000);
        return;
      }
      var focused = card.contains(document.activeElement) ? document.activeElement : null;
      loadCard(card, focused).then(function (fresh) {
        if (fresh && fresh !== card) announce(card, fresh);
      });
    }, seconds * 1000);
  }

  var anchorOpened = false;

  // What a card does once in place: visibility, counters, addresses, its own checks.
  function prepare(card) {
    prepareFields(card);
    card.querySelectorAll('[data-count-of]').forEach(function (counter) {
      counter.textContent = fieldValue(card, counter.getAttribute('data-count-of')).length;
    });
    card.querySelectorAll('a[data-port]').forEach(function (link) {
      // The page of an application on its own port, on the host of this page.
      link.href = 'http://' + location.hostname + ':' + link.getAttribute('data-port') + '/';
    });
    card.querySelectorAll('[data-check-url]').forEach(function (element) {
      checkCard(card, element.getAttribute('data-check-url'));
    });
    followCard(card);
    // #nabpresenced (or #nabpresenced&nabz=dark) opens the Welcome home row, once.
    var row = rowOf(card);
    if (!anchorOpened && card.id && location.hash.split('&')[0] === '#' + card.id && row) {
      anchorOpened = true;
      row.open = true;
      card.scrollIntoView();
    }
  }

  // A link of a card to another row of the same page (the Weather row, from Air quality):
  // that row opens too.
  window.addEventListener('hashchange', function () {
    var card = document.getElementById(location.hash.split('&')[0].slice(1));
    var row = card && card.matches('[data-card]') && rowOf(card);
    if (!row) return;
    row.open = true;
    card.scrollIntoView();
  });

  function updateShown(scope) {
    scope.querySelectorAll('[data-shown-when]').forEach(function (element) {
      var rule = element.getAttribute('data-shown-when').split('=');
      element.hidden = fieldValue(scope, rule[0]) !== rule[1];
      if (element.tagName === 'FIELDSET') element.disabled = element.hidden;
    });
  }

  // The pictures that follow a field (the cover of a book, the drawing of a tag).
  function showPictures(scope) {
    scope.querySelectorAll('img[data-picture-of]').forEach(function (picture) {
      var value = fieldValue(scope, picture.getAttribute('data-picture-of'));
      if (value) picture.src = picture.getAttribute('data-picture-src').replace('{}', encodeURIComponent(value));
    });
  }

  function prepareFields(scope) {
    updateShown(scope);
    showPictures(scope);
  }

  // A card that asks a service whether its state changed (Mastodon: the account): reloaded
  // if so; a failure is shown in the card.
  function checkCard(card, url) {
    request('GET', url).then(function (response) {
      return response.json().catch(function () { return {}; }).then(function (answer) {
        var result = answer.result;
        if ((answer.status === 'ok' && result === 'updated') ||
            (answer.status === 'error' && (result === 'unauthorized' || result === 'not_found'))) {
          return loadCard(card);
        }
        if (answer.status !== 'ok') showCardError(card, answer.message || pageText('server-error'));
      });
    }).catch(function (failure) { showCardError(card, failure.message); });
  }

  document.addEventListener('submit', function (event) {
    var form = event.target;
    if (!form.matches('form[data-card-form]')) return;
    event.preventDefault();
    var card = cardOf(form);
    // null when sent by requestSubmit() (a switch that saves).
    var submitter = event.submitter;
    var button = submitter || form.querySelector('[type="submit"]');
    confirmed(form, button).then(function (yes) {
      if (!yes) return;
      var fields = formFields(form, submitter);
      if (form.hasAttribute('data-action')) fields.set('action', form.getAttribute('data-action'));
      // The address of this page, for a service that sends the browser back here.
      var here = form.querySelector('input[data-location]');
      if (here) fields.set(here.name, window.location.href);
      var body = fields;
      if (form.getAttribute('data-encoding') === 'json') {
        body = {};
        fields.forEach(function (value, name) { if (name !== 'csrfmiddlewaretoken') body[name] = value; });
      }
      var url = form.getAttribute('action') || card.getAttribute('data-card');
      var method = form.getAttribute('data-method') || 'POST';
      // data-no-saved-toast: a form that saves nothing (cancel, leave…): the new card says it.
      return sendCard(card, method, url, body, button, { saving: !form.hasAttribute('data-no-saved-toast') })
        .then(function (answer) {
          // An answer that sends the browser elsewhere (Mastodon: its login page).
          var next = answer && answer.request_url;
          if (typeof next === 'string' && /^https?:\/\//.test(next)) window.location.assign(next);
        });
    });
  });

  document.addEventListener('click', function (event) {
    var button = event.target.closest('button[data-action], button[data-reload], button[data-fill], button[data-set]');
    if (!button || !cardOf(button)) return;
    var card = cardOf(button);
    if (button.hasAttribute('data-reload')) {
      loadCard(card, button);
    } else if (button.hasAttribute('data-fill')) {
      fillForm(card, button);
    } else if (button.hasAttribute('data-set')) {
      var target = card.querySelector('[name="' + button.getAttribute('data-set') + '"]');
      if (target) target.value = button.getAttribute('data-value');
    } else {
      event.preventDefault();
      confirmed(button).then(function (yes) {
        if (!yes) return;
        var form = button.form;
        var fields = formFields(form);
        fields.set('action', button.getAttribute('data-action'));
        if (button.hasAttribute('data-id')) fields.set('id', button.getAttribute('data-id'));
        sendCard(card, 'POST', (form && form.getAttribute('action')) || card.getAttribute('data-card'), fields, button);
      });
    }
  });

  document.addEventListener('change', function (event) {
    var field = event.target;
    var scope = scopeOf(field);
    if (scope) prepareFields(scope);
    var card = cardOf(field);
    if (!card) return;
    if (field.hasAttribute('data-autosave') && field.form) {
      // Focused (a click on a label may leave the focus elsewhere), so that the focus comes
      // back to this switch in the card answered (sendCard).
      field.focus({ preventScroll: true });
      // A field the browser refuses, in the closed body of the row: the browser would block the
      // sending without a word (it cannot point at a hidden field). The row opens, so that it
      // shows the field and says what is wrong.
      var invalid = Array.prototype.filter.call(field.form.elements, function (element) {
        return element.willValidate && !element.checkValidity();
      })[0];
      if (invalid) openAround(invalid, card);
      field.form.requestSubmit();
    } else if (field.matches('select[data-action]')) {
      var fields = formFields(null);
      fields.set('action', field.getAttribute('data-action'));
      if (field.hasAttribute('data-id')) fields.set('id', field.getAttribute('data-id'));
      fields.set(field.name, field.value);
      sendCard(card, 'POST', card.getAttribute('data-card'), fields, null, { saving: true });
    }
  });

  document.addEventListener('input', function (event) {
    var card = cardOf(event.target);
    if (!card) return;
    card.querySelectorAll('[data-count-of="' + event.target.name + '"]').forEach(function (counter) {
      counter.textContent = event.target.value.length;
    });
    if (event.target.hasAttribute('data-place-search')) searchPlaces(card, event.target);
  });

  // The edit button of a list (birthdays, radios): fills the form with its record (data-fill,
  // JSON of the fields), and shows what only an edition shows ([data-editing]); a form hidden
  // (the radios, their list full: nothing to add) shows to edit.
  function fillForm(card, button) {
    var record = JSON.parse(button.getAttribute('data-fill'));
    var form = card.querySelector('form[data-fills]');
    if (!form) return;
    form.hidden = false;
    Object.keys(record).forEach(function (name) {
      var value = String(record[name]);
      form.querySelectorAll('[name="' + name + '"]').forEach(function (field) {
        if (field.type === 'checkbox') field.checked = value === field.value;
        else if (field.type === 'radio') field.checked = field.value === value;
        else field.value = value;
      });
    });
    form.querySelectorAll('[data-editing]').forEach(function (element) { element.hidden = false; });
    form.querySelectorAll('[data-adding]').forEach(function (element) { element.hidden = true; });
    updateShown(card);
    var first = form.querySelector('input:not([type="hidden"])');
    if (first) first.focus();
  }

  // The search of a place (weather): the names found fill the <datalist> of the field; the
  // place chosen goes, as Météo-France describes it, in the hidden field it names.
  var placeTimer;
  function searchPlaces(card, input) {
    var list = document.getElementById(input.getAttribute('list'));
    var chosen = card.querySelector('[name="' + input.getAttribute('data-place-search') + '"]');
    if (!list || !chosen) return;   // a card without its list or its hidden field
    var known = input.places || {};
    chosen.value = known[input.value] || '';
    clearTimeout(placeTimer);
    if (input.value.length < 2 || known[input.value]) return;
    placeTimer = setTimeout(function () {
      var url = card.getAttribute('data-card') + '?q=' + encodeURIComponent(input.value);
      request('GET', url).then(acceptedAnswer).then(function (places) {
        input.places = {};
        list.textContent = '';
        places.forEach(function (place) {
          input.places[place.text] = place.value;
          var option = document.createElement('option');
          option.value = place.text;
          list.appendChild(option);
        });
        chosen.value = input.places[input.value] || '';
      }).catch(function (failure) { showCardError(card, failure.message); });
    }, 300);
  }

  function loadCards() {
    document.querySelectorAll('[data-card][data-pending]').forEach(loadCard);
    document.querySelectorAll('[data-card]:not([data-pending])').forEach(prepare);
  }

  // ---------- Buttons that act (outside cards) ----------
  //   button[data-post="url"] / [data-put="url"]: the request (data-body: a form, urlencoded;
  //   data-with: names of fields of its form, their values added, saved or not), then
  //   data-done in a toast, or the page reloaded (data-then="reload"). data-confirm asks.
  //   data-done-stay: data-done stays instead, in place of the explanation of the setting of
  //   the button (its first child), in a zone role="status"; the button stays disabled (the
  //   rabbit is going away: nothing more to do on this page).
  //   data-done-tag: the button gives way to a tag of this text (done for good: a radio added),
  //   the message of the answer said in a toast.
  //   data-doing: said in the zone of the toasts at the click, until the answer (a request that
  //   takes some seconds: a radio started). An answer with a `done` of its own (the rabbit busy:
  //   app::play_now) says it in place of data-done.

  document.addEventListener('click', function (event) {
    var button = event.target.closest('button[data-post], button[data-put]');
    if (!button) return;
    var method = button.hasAttribute('data-post') ? 'POST' : 'PUT';
    var url = button.getAttribute(method === 'POST' ? 'data-post' : 'data-put');
    confirmed(button).then(function (yes) {
      if (!yes) return;
      busy(button, true);
      if (button.hasAttribute('data-doing')) notify(button.getAttribute('data-doing'), false, true);
      var body = new URLSearchParams(button.getAttribute('data-body') || '');
      (button.getAttribute('data-with') || '').split(' ').filter(Boolean).forEach(function (name) {
        body.set(name, button.form.elements[name].value);
      });
      request(method, url, body).then(checkedAnswer).then(function (answer) {
        if (button.getAttribute('data-then') === 'reload') location.reload();
        else if (button.hasAttribute('data-done-stay')) return doneForGood(button);
        else if (button.hasAttribute('data-done-tag')) return doneTagged(button, answer.message);
        else if (button.hasAttribute('data-done')) notify(answer.done || button.getAttribute('data-done'));
      }).catch(function (failure) {
        notify(failure.message, true);
      }).then(function (stays) { if (!stays) busy(button, false); });
    });
  });

  // data-done-stay: the zone is put in the page empty, then filled, so that screen readers say
  // it. True: the button stays disabled.
  function doneForGood(button) {
    var setting = button.closest('.setting');
    var said = document.createElement('p');
    said.className = 'note';
    said.setAttribute('role', 'status');
    button.classList.remove('busy');
    if (setting && setting.firstElementChild) setting.replaceChild(said, setting.firstElementChild);
    else button.parentNode.insertBefore(said, button);
    setTimeout(function () { said.textContent = button.getAttribute('data-done'); }, 100);
    return true;
  }

  // data-done-tag: the tag in place of the button, then the focus on the first button of its
  // line (Listen), not on <body>; `message` in a toast. True: the button is gone.
  function doneTagged(button, message) {
    var tag = document.createElement('span');
    tag.className = 'tag ok';
    tag.textContent = button.getAttribute('data-done-tag');
    var line = button.closest('li') || button.parentNode;
    button.replaceWith(tag);
    var first = line.querySelector('button');
    if (first) first.focus();
    if (message) notify(message);
    return true;
  }

  // ---------- Menu badges ----------
  // The badge shows a short mark (a number, a version, "!"), hidden from screen readers, and
  // says it in words for them; its title says it to a mouse.

  function fillBadge(badge, mark, words, title) {
    var shown = document.createElement('span');
    shown.setAttribute('aria-hidden', 'true');
    shown.textContent = mark;
    var said = document.createElement('span');
    said.className = 'visually-hidden';
    said.textContent = words;
    badge.replaceChildren(shown, said);
    badge.title = title;
    badge.hidden = false;
  }

  function updateBadges() {
    var upgrade = document.getElementById('badge-upgrade');
    if (upgrade) {
      request('GET', '/upgrade/status').then(acceptedAnswer).then(function (answer) {
        // 'installing': DietPi installs itself, no upgrade before the end.
        if (answer.status === 'installing') return;
        if (answer.status === 'ok') {
          if (!answer.newer) return;
          fillBadge(upgrade, answer.latest, pageText('upgrade-available') + ' ' + answer.latest, pageText('upgrade-available'));
        } else {
          upgrade.classList.add('warn');
          fillBadge(upgrade, '!', pageText('version-not-found'), answer.message || pageText('releases-unknown'));
        }
      }).catch(function () { /* the menu stays as it is */ });
    }
    var services = document.getElementById('badge-services');
    if (services) {
      request('GET', '/services/status').then(acceptedAnswer).then(function (answer) {
        if (!answer.problems) return;
        // The plural of English and French alike: a badge counts 1 or more.
        var words = pageText(answer.problems === 1 ? 'services-to-check-one' : 'services-to-check-many');
        services.classList.add('warn');
        fillBadge(services, String(answer.problems), words.replace('%(count)s', answer.problems), pageText('service-problem'));
      }).catch(function () { /* the menu stays as it is */ });
    }
  }

  // ---------- Rabbit page: state, sleep, volume, sounds ----------

  // One revolution takes TURN_MS by default (the simulator's 4 s); a live stream gives the
  // rabbit's own (turn_ms: 4.5 s for a real one, per nabd-rs). The 17 encoder stops occupy
  // 20 equal sectors: the gap between 13 and 14 spans four sectors.
  // The sprite has six views per sector, laid out in 12 columns: 120 views a revolution.
  var TURN_MS = 4000;
  var earTurns = new WeakMap();
  function earView(position) {
    return (position + (position >= 14 ? 3 : 0)) * 6;
  }
  function reducedMotion() {
    return window.matchMedia('(prefers-reduced-motion: reduce)').matches;
  }

  // Turns `ear` from the view `start` by `distance` views in `direction` (1 forward, -1
  // backward), `viewsPerMs`, to the view `target`. A later call takes over from where the ear
  // is drawn (`at`).
  function turnEar(ear, start, target, direction, distance, viewsPerMs) {
    var previous = earTurns.get(ear);
    if (previous) cancelAnimationFrame(previous.animation);
    var shown;
    function show(angle) {
      // The sheet was rendered backwards. Forward brings the tip towards the viewer.
      var frame = (120 - Math.round(angle) % 120) % 120;
      if (frame === shown) return;
      shown = frame;
      var x = (frame % 12) * 480;
      var y = Math.floor(frame / 12) * 500;
      ear.setAttribute('transform', 'translate(' + -x + ' ' + -y + ')');
    }
    var began = performance.now();
    function at(now) {
      var offset = Math.max(0, now - began) * viewsPerMs;
      if (offset >= distance) return target;
      return (start + direction * offset + 120) % 120;
    }
    var turn = { at: at, resting: distance === 0 ? target : null };
    earTurns.set(ear, turn);
    function advance(now) {
      show(at(now));
      if ((now - began) * viewsPerMs < distance) turn.animation = requestAnimationFrame(advance);
    }
    advance(began);
  }

  // Puts `ear` at `position` (0 to 16): at once, or (animate) turning there from where it is
  // drawn, forward or backward, at the default speed (also used by the Choreographies page).
  function drawEar(ear, position, backward, animate) {
    if (!ear) return;
    var target = earView(position % 17);
    var previous = earTurns.get(ear);
    var start = previous ? previous.at(performance.now()) : 0;
    var direction = backward ? -1 : 1;
    var distance = (120 + direction * (target - start)) % 120;
    if (!animate || Math.round(start) % 120 === target || reducedMotion()) distance = 0;
    turnEar(ear, start, target, direction, distance, 120 / TURN_MS);
  }

  // Joins a move that nabd-rs timed (live stream): `remainingMs` left before the ear stops at
  // `target`, negative when it turns backward, even mid-turn or on a full revolution. With
  // reduced motion, the ear goes there at once.
  function followEar(ear, target, remainingMs, turnMs) {
    if (!ear) return;
    var to = earView(target);
    var previous = earTurns.get(ear);
    // At rest where it is already drawn: nothing to redraw (most frames of a dance).
    if (!remainingMs && previous && previous.resting === to) return;
    var viewsPerMs = 120 / (turnMs || TURN_MS);
    var direction = remainingMs < 0 ? -1 : 1;
    var distance = reducedMotion() ? 0 : Math.abs(remainingMs) * viewsPerMs;
    turnEar(ear, (to - direction * (distance % 120) + 120) % 120, to, direction, distance, viewsPerMs);
  }

  // Writes only what changes: the stream sends up to 20 states a second, and a screen reader
  // may read again what is rewritten under its focus.
  function setText(element, text) {
    if (element.textContent !== text) element.textContent = text;
  }
  function setAttribute(element, name, value) {
    if (element.getAttribute(name) !== value) element.setAttribute(name, value);
  }

  // The LEDs: from the live stream (any rabbit of nabd-rs), or those of a simulated rabbit in a
  // single state. A single state of a real rabbit could freeze a frame of an animation: the
  // drawing then shows the configured heartbeat (CSS), as with pynab's nabd. Black is off; a
  // pulsing LED joins the cycle of the rabbit (phase_ms). With reduced motion, the colours
  // change at most once per LED_CALM_TIME, so that a fast choreography does not flash.
  var LEDS = ['nose', 'left', 'center', 'right', 'bottom'];
  var LED_CALM_TIME = 1000;
  var ledPaints = new WeakMap();
  function paintLeds(drawing, leds) {
    var paint = ledPaints.get(drawing) || { at: -Infinity };
    ledPaints.set(drawing, paint);
    clearTimeout(paint.timer);
    var wait = reducedMotion() ? paint.at + LED_CALM_TIME - performance.now() : 0;
    if (wait > 0) {
      paint.timer = setTimeout(function () { paintLeds(drawing, leds); }, wait);
      return;
    }
    paint.at = performance.now();
    drawing.classList.toggle('leds-known', !!leds);
    LEDS.forEach(function (name) {
      var led = drawing.querySelector('[data-led="' + name + '"]');
      if (!led) return;
      var shown = leds && leds[name];
      var lit = shown && shown.color !== '#000000';
      var look = lit ? shown.color + (shown.pulse ? ' pulse' : '') : '';
      if (led.getAttribute('data-look') === look) return;
      led.setAttribute('data-look', look);
      led.style.fill = lit ? shown.color : '';
      led.classList.toggle('pulsing', !!(lit && shown.pulse));
      if (lit && shown.phase_ms != null && led.getAnimations) {
        var pulse = led.getAnimations()[0];
        if (pulse) pulse.currentTime = shown.phase_ms;
      }
    });
  }

  // The drawing, from a state of the server: live (the stream: the moves of the ears) or a
  // single one (index.html, /nabz/state, the answers of the actions). An ear nabd does not
  // know: at the sleep or rest pose, or, while followed live, kept where it is drawn.
  function drawRabbit(panel, state, live) {
    var drawing = panel.querySelector('svg.rabbit');
    drawing.classList.toggle('awake', state.known && !state.asleep);
    paintLeds(drawing, (live || state.simulated === true) && state.leds);
    setAttribute(drawing, 'aria-label', state.description);
    ['left', 'right'].forEach(function (side, index) {
      var ear = drawing.querySelector('[data-ear="' + side + '"]');
      if (!ear) return;
      var motion = live && state.motion && state.motion[index];
      if (motion) followEar(ear, motion.target, motion.remaining_ms, state.turn_ms);
      else if (live && earTurns.has(ear)) cancelAnimationFrame(earTurns.get(ear).animation);
      else drawEar(ear, state.ears ? state.ears[index] : (state.asleep ? 10 : 0));
    });
  }

  // The state, as the server renders it at first (index.html), and the drawing (kept as it is
  // with keepDrawing: the last live one, while the stream is cut off). A button that hides with
  // the focus on it (Stop once the rabbit no longer plays) gives it to the state, which says
  // what the rabbit does now.
  function showRabbitState(panel, state, live, keepDrawing) {
    if (!keepDrawing) drawRabbit(panel, state, live);
    var light = panel.querySelector('.light');
    light.classList.toggle('asleep', state.asleep);
    light.classList.toggle('unknown', !state.known);
    setText(panel.querySelector('[data-state-label]'), state.label);
    function hide(button, hidden) {
      if (!button || button.hidden === hidden) return;
      var focused = document.activeElement === button;
      button.hidden = hidden;
      if (hidden && focused) panel.querySelector('[data-state-title]').focus();
    }
    hide(panel.querySelector('[data-stop]'), !state.playing);
    var sleep = panel.querySelector('[data-sleep]');
    if (sleep) {
      hide(sleep, !state.known);
      setAttribute(sleep, 'data-sleep', state.asleep ? 'false' : 'true');
      setText(sleep, sleep.getAttribute(state.asleep ? 'data-wake-label' : 'data-sleep-label'));
    }
  }

  // While the page is visible, the drawing follows the rabbit through /nabz/live: nabd-rs sends
  // its LEDs and the moves of its ears as they change.
  // - A stream that lived STEADY_TIME at least and ends (the server ends each one after
  //   10 min; nabweb or nabd restarts) is opened again at once. Otherwise (it fails, or gives a
  //   state and falls at once) it is opened again after RETRY_TIME, doubled up to
  //   RETRY_LONGEST. From the first failure of such a series, the last drawing stays, with a
  //   note ([data-connection-lost], said once by screen readers); the state is asked once,
  //   for the label and the buttons only.
  // - A stream refused from the start (pynab's nabd, or LIVE_STREAMS pages already following)
  //   is tried once more after RETRY_TIME if nabd answered (a stream refused in passing: nabd
  //   restarting, nginx), then only when the page is shown again: the rabbit is shown without
  //   being followed. A state asked to nabd costs it a connection and, on a real rabbit, a
  //   reading of the ears: it is asked when the page is shown again and after Stop, Go to
  //   sleep and Wake up, never in a loop; until nabd has answered once (it may still be
  //   starting, under Docker or qemu), every WAIT_TIME, and its first answer opens the
  //   stream.
  // Only visibilitychange: browsers send it when the page is hidden (another tab, a locked
  // phone, and before pagehide when leaving) and shown again (back from the cache too).
  // The trial of the Gestures section (index.html) rides on the same stream: nabd-rs sends the
  // gestures to the connection that watches, /nabz/live hands them as events named "gesture".
  // The sentence says the gesture (the label of its row) and what the rabbit did: the action of
  // its list, nothing (none chosen), or nothing because it was not idle (nabd-rs acts while
  // idle only), from the last state shown, or within GESTURE_REFRACTORY_MS of the last action
  // (nabd-rs then does none). It stays until the next gesture: no time to read it in. The time
  // of the gesture ends it: the same gesture again is a new sentence, read again by screen
  // readers (a status region does not repeat a text unchanged). Asleep, or the rabbit not
  // followed, a note takes the place of the trial.
  var GESTURE_REFRACTORY_MS = 5000;
  function setUpGestures() {
    var section = document.getElementById('gestures');
    var said = section && section.querySelector('[data-gestures-said]');
    if (!said) return null;
    var trial = section.querySelector('[data-gestures-trial]');
    var asleepNote = section.querySelector('[data-gestures-asleep]');
    var unfollowedNote = section.querySelector('[data-gestures-unfollowed]');
    var last = null;
    var followed = true;
    var actedAt = -Infinity;
    function show() {
      var asleep = Boolean(last && last.asleep);
      asleepNote.hidden = !asleep;
      unfollowedNote.hidden = asleep || followed;
      trial.hidden = asleep || !followed;
    }
    return {
      state: function (state) { last = state; show(); },
      followed: function (yes) { followed = yes; show(); },
      gesture: function (gesture) {
        var row = section.querySelector('[data-gesture="' + gesture + '"]');
        var select = row && row.querySelector('select');
        if (!select) return; /* the lists not loaded yet */
        var now = performance.now();
        var resting = last && last.idle && now - actedAt >= GESTURE_REFRACTORY_MS;
        var key = !select.value ? 'nothing' : resting ? 'done' : 'busy';
        if (key === 'done') actedAt = now;
        var name = row.querySelector('label').textContent.trim();
        var action = select.options[select.selectedIndex].text.trim();
        var time = new Date().toLocaleTimeString(document.documentElement.lang || undefined);
        setText(said, section.getAttribute('data-text-' + key)
          .replace('%(gesture)s', function () { return name; })
          .replace('%(action)s', function () { return action; }) + ' (' + time + ')');
      }
    };
  }

  var WAIT_TIME = 5000;
  var RETRY_TIME = 1000;
  var RETRY_LONGEST = 30000;
  var STEADY_TIME = 5000;
  function setUpRabbitPanel() {
    var panel = document.getElementById('rabbit-status');
    if (!panel) return;
    var lost = panel.querySelector('[data-connection-lost]');
    var gestures = setUpGestures();
    var stream = null;
    // States received on the stream open now, and on any since the page was loaded.
    var streaming = false;
    var everStreamed = false;
    // When the stream open now gave its first state.
    var streamingSince = 0;
    var retryDelay = RETRY_TIME;
    var retryTimer;
    // Failed openings since the stream last lived STEADY_TIME; the try left for a stream
    // refused from the start.
    var failures = 0;
    var spareTry = true;
    var answered = false;
    var waitTimer;
    var asking = false;
    // Counts the states shown: an answer to a state asked before another was shown is old.
    var shownStates = 0;

    function closeStream() {
      clearTimeout(retryTimer);
      if (stream) stream.close();
      stream = null;
      streaming = false;
    }
    function waitForNabd() {
      clearTimeout(waitTimer);
      if (!answered && !streaming && !document.hidden) waitTimer = setTimeout(refresh, WAIT_TIME);
    }
    function openStream() {
      if (!window.EventSource && gestures) gestures.followed(false);
      if (document.hidden || stream || !window.EventSource) return;
      clearTimeout(retryTimer);
      var current = new EventSource('/nabz/live');
      stream = current;
      current.onmessage = function (event) {
        if (stream !== current) return;
        var state;
        try {
          state = JSON.parse(event.data);
        } catch (error) {
          return; /* wait for a valid one */
        }
        if (!streaming) streamingSince = performance.now();
        streaming = true;
        everStreamed = true;
        answered = true;
        clearTimeout(waitTimer);
        if (lost) lost.hidden = true;
        shownStates += 1;
        showRabbitState(panel, state, true);
        if (gestures) {
          gestures.followed(true);
          gestures.state(state);
        }
      };
      current.addEventListener('gesture', function (event) {
        if (stream !== current || !gestures) return;
        try {
          gestures.gesture(JSON.parse(event.data).gesture);
        } catch (error) { /* not a gesture: nothing said */ }
      });
      current.onerror = function () {
        if (stream !== current) return;
        var lived = streaming && performance.now() - streamingSince >= STEADY_TIME;
        closeStream();
        if (lived) {
          failures = 0;
          retryDelay = RETRY_TIME;
          openStream();
          return;
        }
        if (everStreamed) {
          failures += 1;
          if (failures === 1) {
            if (lost) lost.hidden = false;
            refresh();
          }
        } else if (spareTry && answered) {
          spareTry = false;
        } else {
          if (gestures) gestures.followed(false);
          return; /* refused from the start: not followed */
        }
        retryTimer = setTimeout(openStream, retryDelay);
        retryDelay = Math.min(retryDelay * 2, RETRY_LONGEST);
      };
    }
    // A state from a request: the stream, when it runs, is newer.
    function showAnswer(state) {
      if (streaming) return;
      shownStates += 1;
      showRabbitState(panel, state, false, !!lost && !lost.hidden);
      if (gestures) gestures.state(state);
      if (state.known && !answered) {
        answered = true;
        openStream();
      }
      waitForNabd();
    }
    function refresh() {
      if (asking || streaming || document.hidden) return;
      asking = true;
      var since = shownStates;
      request('GET', '/nabz/state').then(checkedAnswer)
        .then(function (state) {
          asking = false;
          if (shownStates === since) showAnswer(state);
          else waitForNabd();
        })
        .catch(function () { asking = false; waitForNabd(); /* the drawing shown stays */ });
    }
    // The server rendered the texts; the drawing is drawn here.
    var initial = panel.getAttribute('data-state');
    if (initial) {
      try {
        var state = JSON.parse(initial);
        drawRabbit(panel, state, false);
        answered = state.known === true;
      } catch (error) { /* no drawing: the texts of the server stay */ }
    }
    openStream();
    waitForNabd();
    document.addEventListener('visibilitychange', function () {
      if (document.hidden) {
        closeStream();
        clearTimeout(waitTimer);
      } else {
        retryDelay = RETRY_TIME;
        failures = 0;
        openStream();
        refresh();
      }
    });
    // Stop: as a click on the head while the rabbit plays. The button then hides
    // (showRabbitState gives the focus to the state).
    var stop = panel.querySelector('[data-stop]');
    if (stop) {
      stop.addEventListener('click', function () {
        busy(stop, true);
        request('POST', '/nabz/stop')
          .then(checkedAnswer).then(showAnswer)
          .catch(function (failure) { notify(failure.message, true); })
          .then(function () {
            busy(stop, false);
            if (stop.hidden && (!document.activeElement || document.activeElement === document.body)) {
              panel.querySelector('[data-state-title]').focus();
            }
          });
      });
    }
    var sleep = panel.querySelector('[data-sleep]');
    if (sleep) {
      sleep.addEventListener('click', function () {
        busy(sleep, true);
        var asleep = sleep.getAttribute('data-sleep') === 'true';
        request('POST', '/nabz/sleep', { asleep: asleep })
          .then(checkedAnswer).then(function (state) {
            showAnswer(state);
            // Its lights off: said, so that a sleeping rabbit does not look broken.
            if (asleep && state.asleep) notify(sleep.getAttribute('data-asleep-done'));
          })
          .catch(function (failure) { notify(failure.message, true); })
          .then(function () { busy(sleep, false); });
      });
    }
  }

  function setUpVolume() {
    var slider = document.getElementById('volume');
    if (!slider) return;
    var show = function (volume) {
      document.querySelectorAll('#volume-value, [data-volume-shown]').forEach(function (shown) {
        shown.textContent = volume + ' %';
      });
    };
    var timer;
    request('GET', '/nabz/volume').then(checkedAnswer).then(function (answer) {
      slider.value = answer.volume;
      show(answer.volume);
      slider.disabled = false;
    }).catch(function () {
      // The tool of the volume does not answer: said quietly, in words.
      var shown = document.getElementById('volume-value');
      if (shown) {
        shown.textContent = pageText('volume-unavailable');
        shown.className = 'note';
      }
      document.querySelectorAll('[data-volume-shown]').forEach(function (measure) { measure.textContent = '—'; });
    });
    slider.addEventListener('input', function () {
      show(slider.value);
      clearTimeout(timer);
      timer = setTimeout(function () {
        request('POST', '/nabz/volume', { volume: parseInt(slider.value, 10) }).then(checkedAnswer)
          .then(function (answer) { show(answer.volume); })
          .catch(function (failure) { notify(failure.message, true); });
      }, 450);
    });
    var test = document.getElementById('volume-test');
    if (test) test.addEventListener('click', function () { playSound({ folder: 'nabsurprised' }, test); });
  }

  // Bass and treble (GET/POST /nabz/tone, whole dB from -6 to 6): the sliders are enabled
  // once nabd-rs has said the setting; each change is sent 450 ms after the last move. Only
  // the answer to the last change sent is shown: an older one, arriving late, would move the
  // sliders back.
  function setUpTone() {
    var section = document.getElementById('tone');
    if (!section) return;
    var sliders = section.querySelectorAll('input[type="range"]');
    var show = function (tone) {
      sliders.forEach(function (slider) {
        var gain = Number(tone[slider.name]);
        slider.value = gain;
        section.querySelector('[data-tone-shown="' + slider.name + '"]').textContent =
          (gain > 0 ? '+' : '') + gain + ' dB';
      });
    };
    var current = function () {
      var tone = {};
      sliders.forEach(function (slider) { tone[slider.name] = parseInt(slider.value, 10); });
      return tone;
    };
    var timer;
    var sent = 0;
    request('GET', '/nabz/tone').then(checkedAnswer).then(function (answer) {
      show(answer);
      sliders.forEach(function (slider) { slider.disabled = false; });
    }).catch(function () {
      section.querySelectorAll('[data-tone-shown]').forEach(function (shown) { shown.textContent = '—'; });
    });
    sliders.forEach(function (slider) {
      slider.addEventListener('input', function () {
        show(current());
        clearTimeout(timer);
        timer = setTimeout(function () {
          var number = ++sent;
          request('POST', '/nabz/tone', current()).then(checkedAnswer)
            .then(function (answer) { if (number === sent) show(answer); })
            .catch(function (failure) { if (number === sent) notify(failure.message, true); });
        }, 450);
      });
    });
  }

  function playSound(body, button) {
    busy(button, true);
    request('POST', '/nabz/sounds/play', body).then(checkedAnswer)
      // A function: a "$" in the name of the sound is not a pattern of replace().
      .then(function (answer) { notify(pageText('playing').replace('%(sound)s', function () { return answer.sound; })); })
      .catch(function (failure) { notify(failure.message, true); })
      .then(function () { busy(button, false); });
  }

  function setUpSounds() {
    var folders = document.getElementById('sound-folders');
    if (!folders) return;
    var list = document.getElementById('sound-list');
    var random = document.getElementById('sound-random');
    request('GET', '/nabz/sounds').then(checkedAnswer).then(function (answer) {
      answer.folders.forEach(function (folder) {
        var option = document.createElement('option');
        option.value = folder.folder;
        option.textContent = folder.folder + ' (' + folder.count + ')';
        folders.appendChild(option);
      });
      folders.disabled = false;
    }).catch(function (failure) { notify(failure.message, true); });
    folders.addEventListener('change', function () {
      list.textContent = '';
      random.disabled = !folders.value;
      if (!folders.value) return;
      request('GET', '/nabz/sounds?folder=' + encodeURIComponent(folders.value)).then(checkedAnswer).then(function (answer) {
        // 300 buttons at most: more would be slow on an old phone.
        answer.sounds.slice(0, 300).forEach(function (sound) {
          var button = document.createElement('button');
          button.type = 'button';
          button.className = 'btn small';
          button.textContent = sound.split('/').pop();
          button.addEventListener('click', function () { playSound({ sound: sound }, button); });
          list.appendChild(button);
        });
      }).catch(function (failure) { notify(failure.message, true); });
    });
    random.addEventListener('click', function () {
      if (folders.value) playSound({ folder: folders.value }, random);
    });
  }

  // ---------- NFC tags page ----------
  // Read a tag (POST /rfid/read: the next tag put on the nose), show what it holds, load the
  // rows of its application (GET <data-url of the application>?data=…&uid=…), then write it:
  // the application turns its rows into the data of the tag (POST to the same address,
  // {"data": …}), and /rfid/write writes tech, uid, picture, app and data. A tag that cannot
  // be written is remembered by the rabbit instead (/rfid/remember, /rfid/forget), with the
  // name typed (kept by nabweb-rs only, given back by /rfid/read). The
  // answers of read, write and remember: {"status": "ok" | "timeout" | "error", "message"}.
  // New in 1.16: what the tag read plays may be shared with the family (/rfid/read gives it
  // in "shareable"): POST /rfid/share, then GET /rfid/share says what became of it.

  function setUpTags() {
    var section = document.getElementById('tag');
    var readButton = section && section.querySelector('[data-tag-read]');
    if (!readButton) return;
    var sectionText = function (name) { return pageText(name, section); };
    var details = section.querySelector('[data-tag]');
    var form = document.getElementById('tag-form');
    var appForm = document.getElementById('tag-app-form');
    var appChoice = form.elements.app;
    var writeButton = section.querySelector('[data-tag-write]');
    var rememberButton = section.querySelector('[data-tag-remember]');
    var forgetButton = section.querySelector('[data-tag-forget]');
    var share = section.querySelector('[data-share]');
    var alone = section.querySelector('[data-share-alone]');
    var shareable = null;   // what the tag read plays, if the family may have it
    var foreignData = false;
    var locked = false;   // a locked tag: read, never written
    var ready = false;    // the rows of the application are there
    var appLoads = 0;
    // An application and its data chosen on another page (Make a tag of the Audio books page:
    // ?app=nablibrivox&data=<book>): given to the tag read, in place of what it holds.
    var asked = new URLSearchParams(location.search);

    prepareFields(section);

    // Shows the messages named (with their text, if given), hides the others.
    function show(messages) {
      section.querySelectorAll('[data-message]').forEach(function (slot) {
        var name = slot.getAttribute('data-message');
        slot.hidden = !(name in messages);
        if (typeof messages[name] === 'string') slot.textContent = messages[name];
      });
    }

    // Write and Remember wait for the rows of the application: sent before, the tag would
    // get nothing (or a default) instead of what is chosen.
    function setAppReady(loaded) {
      ready = loaded;
      writeButton.disabled = !ready || locked;
      rememberButton.disabled = !ready;
    }

    // The rows of the application chosen, with the data of the tag.
    function loadApp(data) {
      var url = appChoice.selectedOptions[0].getAttribute('data-url');
      var load = ++appLoads;
      appForm.textContent = '';
      setAppReady(!url);
      if (!url) return;
      var query = new URLSearchParams({ data: data || '', uid: form.elements.uid.value });
      request('GET', url + '?' + query).then(accepted).then(function (response) {
        return response.text();
      }).then(function (html) {
        if (load !== appLoads) return;   // another application was chosen meanwhile
        var template = document.createElement('template');
        template.innerHTML = html;       // a fragment of the server, its values escaped
        appForm.replaceChildren(template.content);
        prepareFields(section);
        setAppReady(true);
      }).catch(function (error) {
        if (load === appLoads) show({ 'write-error': error.message });
      });
    }

    function showTag(tag) {
      var writable = ['formatted', 'empty', 'foreign-data'].indexOf(tag.support) >= 0;
      var picture = form.querySelector('#tag-picture option[value="' + Number(tag.picture) + '"]');
      var option = function (name) {
        return name && Array.prototype.find.call(appChoice.options, function (choice) { return choice.value === name; });
      };
      var chosen = option(asked.get('app'));
      var app = chosen || option(tag.app);
      form.elements.tech.value = tag.tech || '';
      form.elements.uid.value = tag.uid || '';
      section.querySelector('[data-tag-tech]').textContent = tag.tech || '—';
      section.querySelector('[data-tag-uid]').textContent = tag.uid || '—';
      var status = !writable || tag.locked ? sectionText('not-writable') :
        tag.support === 'foreign-data' ? sectionText('foreign') : sectionText('supported');
      if (tag.remembered) status += ' – ' + sectionText('remembered');
      section.querySelector('[data-tag-status]').textContent = status;
      form.elements.picture.value = picture ? picture.value : '255';
      form.elements.name.value = tag.name || '';   // only a remembered tag has one
      appChoice.value = app ? app.value : '255';
      foreignData = tag.support === 'foreign-data';
      locked = Boolean(tag.locked);
      writeButton.hidden = !writable;
      rememberButton.hidden = false;
      loadApp(chosen ? asked.get('data') : tag.data);
      forgetButton.hidden = !tag.remembered;
      show(writable && !tag.locked ? {} : { 'remember-help': true });
      details.hidden = false;
      prepareFields(section);
    }

    function read() {
      show({});
      details.hidden = true;
      busy(readButton, true);
      request('POST', '/rfid/read').then(acceptedAnswer).then(function (answer) {
        if (answer.status === 'ok') {
          readButton.textContent = readButton.getAttribute('data-label-again');
          readButton.classList.remove('primary');
          section.querySelector('[data-help="read"]').hidden = true;
          section.querySelector('[data-help="write"]').hidden = false;
          showTag(answer.event);
          showShare(answer.shareable);
        } else if (answer.status === 'timeout') {
          show({ 'read-timeout': true });
        } else if (answer.status === 'error') {
          show({ 'read-error': answer.message || sectionText('server-error') });
        } else {
          show({ 'read-error': sectionText('unknown-response') + answer.status });
        }
      }).catch(function (error) {
        show({ 'read-error': error.message });
      }).then(function () { busy(readButton, false); });
    }

    // The data of the tag, as its application makes it from its rows ('' without one).
    function appData() {
      var url = appChoice.selectedOptions[0].getAttribute('data-url');
      if (!url) return Promise.resolve('');
      return request('POST', url, formFields(appForm)).then(checkedAnswer).then(function (answer) {
        return answer.data;
      });
    }

    // Sends the tag to `url` (write or remember), its data made first by its application.
    function send(url, button) {
      busy(button, true);
      readButton.disabled = true;
      return appData().then(function (data) {
        form.elements.data.value = data;
        return request('POST', url, formFields(form)).then(acceptedAnswer);
      }).catch(function (error) {
        return { status: 'error', message: error.message };
      }).then(function (answer) {
        busy(button, false);
        setAppReady(ready);   // busy() enabled it, even on a locked tag
        readButton.disabled = false;
        return answer;
      });
    }

    function write() {
      show({});
      send('/rfid/write', writeButton).then(function (answer) {
        if (answer.status === 'ok') show({ 'write-ok': true });
        else if (answer.status === 'timeout') show({ 'write-timeout': true });
        else if (answer.status === 'error') show({ 'write-error': answer.message || sectionText('server-error') });
        else show({ 'write-error': sectionText('unknown-response') + answer.status });
      });
    }

    function remember() {
      show({});
      send('/rfid/remember', rememberButton).then(function (answer) {
        if (answer.status === 'ok') {
          forgetButton.hidden = false;
          show({ 'remember-ok': sectionText('remember-ok') });
        } else {
          show({ 'remember-error': answer.message || sectionText('server-error') });
        }
      });
    }

    function forget() {
      show({});
      busy(forgetButton, true);
      request('POST', '/rfid/forget', new URLSearchParams({ uid: form.elements.uid.value })).then(checkedAnswer).then(function () {
        forgetButton.hidden = true;
        show({ 'remember-ok': sectionText('forget-ok') });
      }).catch(function (error) {
        show({ 'remember-error': error.message });
      }).then(function () { busy(forgetButton, false); });
    }

    // The block « Share with the family », for what the tag read plays (none: hidden);
    // without a family ({alone: true}), the note that says how to have one.
    function showShare(item) {
      shareable = item && !item.alone ? item : null;
      if (alone) alone.hidden = !(item && item.alone);
      if (!share) return;
      share.hidden = !shareable;
      var message = share.querySelector('[data-share-message]');
      message.hidden = true;
      if (shareable) share.querySelector('[data-share-what]').textContent = shareable.what;
    }

    function sayShared(text, failed) {
      sayIn(share.querySelector('[data-share-message]'), text, failed ? 'bad' : 'info');
    }

    // nabz reads the request at once (SIGUSR1): asked again each second, 15 times at most;
    // `to`, the rabbit chosen, is named in the answer.
    function followShare(button, to, tries) {
      request('GET', '/rfid/share?' + new URLSearchParams({ to: to })).then(checkedAnswer).then(function (answer) {
        if (answer.state === 'waiting' && tries > 0) {
          setTimeout(function () { followShare(button, to, tries - 1); }, 1000);
          return;
        }
        if (answer.state === 'waiting') sayShared(pageText('late', share), true);
        else sayShared(answer.message, answer.state !== 'sent');
        busy(button, false);
      }).catch(function (error) {
        sayShared(error.message, true);
        busy(button, false);
      });
    }

    function sendShare() {
      var button = share.querySelector('[data-share-send]');
      busy(button, true);
      var to = share.querySelector('#share-to').value;
      var fields = new URLSearchParams({ type: shareable.type, ref: shareable.ref, to: to });
      request('POST', '/rfid/share', fields).then(checkedAnswer).then(function (answer) {
        sayShared(answer.message, false);
        followShare(button, to, 15);
      }).catch(function (error) {
        sayShared(error.message, true);
        busy(button, false);
      });
    }

    if (share) share.querySelector('[data-share-send]').addEventListener('click', sendShare);
    readButton.addEventListener('click', read);
    appChoice.addEventListener('change', function () { loadApp(''); showShare(null); });
    writeButton.addEventListener('click', function () {
      var asked = foreignData ? confirmAction(sectionText('foreign-question'), writeButton.textContent.trim(), sectionText('foreign-note')) : Promise.resolve(true);
      asked.then(function (yes) { if (yes) write(); });
    });
    rememberButton.addEventListener('click', remember);
    forgetButton.addEventListener('click', function () {
      confirmed(forgetButton).then(function (yes) { if (yes) forget(); });
    });
  }

  // ---------- NFC tags page: received from the family (1.16) ----------
  // Each offer of the section #offers: Put on a tag reads the next tag put on the nose
  // (/rfid/read; a tag that already does something is asked first), then POST
  // /rfid/offers/accept {id, uid, picture} puts the offer on it; without an NFC reader, the
  // same without a tag (added to the lists). A name taken in the list: {"status": "taken",
  // "name"} proposes another, in the field shown, sent with the next press (with the tag read
  // already: it is not put on the nose again). Decline: POST /rfid/offers/decline; the focus
  // goes to the next offer (or the title), and the section says it.

  function setUpOffers() {
    var section = document.getElementById('offers');
    if (!section) return;
    var text = function (name) { return pageText(name, section); };
    var title = section.querySelector('[data-offers-title]');
    var said = section.querySelector('[data-offers-said]');

    section.querySelectorAll('[data-offer]').forEach(function (item) {
      var take = item.querySelector('[data-offer-take]');
      var decline = item.querySelector('[data-offer-decline]');
      var nameField = item.querySelector('[data-offer-name]');
      var message = item.querySelector('[data-offer-message]');
      var lastTag = null;   // the tag read at the last press, kept while a name is asked
      var say = function (words, failed) { sayIn(message, words, failed ? 'bad' : 'ok'); };
      // Done: the offer is gone from the list of the rabbit; its buttons go too, the focus to
      // what is said.
      var done = function (words) {
        item.querySelector('.actions').remove();
        nameField.hidden = true;
        sayIn(message, words, 'ok', true);
      };

      // The tag put on the nose, null if none came; asked first if it already does something.
      function readTag() {
        sayIn(message, text('put'), 'info');
        return request('POST', '/rfid/read').then(acceptedAnswer).then(function (answer) {
          if (answer.status === 'timeout') throw new Error(text('no-tag') + ' ' + text('another'));
          if (answer.status !== 'ok') throw new Error(answer.message || pageText('server-error'));
          var tag = answer.event;
          if ((!tag.app || tag.app === 'none') && tag.support !== 'foreign-data') return tag;
          return confirmAction(text('in-use-question'), text('use'), item.getAttribute('data-in-use')).then(function (yes) {
            return yes ? tag : null;
          });
        }).then(function (tag) {
          lastTag = tag;
          return tag;
        });
      }

      function accept(tag) {
        var fields = new URLSearchParams({ id: item.getAttribute('data-offer') });
        if (tag) {
          fields.set('uid', tag.uid);
          fields.set('picture', tag.picture === undefined ? '255' : String(tag.picture));
        }
        if (!nameField.hidden) fields.set('name', nameField.querySelector('input').value);
        return request('POST', '/rfid/offers/accept', fields).then(acceptedAnswer).then(function (answer) {
          if (answer.status === 'taken') {
            nameField.hidden = false;
            var input = nameField.querySelector('input');
            input.value = answer.name;
            input.focus();
            say(answer.message, true);
          } else if (answer.status === 'ok') {
            done(item.getAttribute(tag ? 'data-done' : 'data-added'));
          } else {
            throw new Error(answer.message || pageText('server-error'));
          }
        });
      }

      take.addEventListener('click', function () {
        busy(take, true);
        var tagged = !take.hasAttribute('data-with-tag') ? Promise.resolve(undefined)
          : !nameField.hidden && lastTag ? Promise.resolve(lastTag) : readTag();
        tagged.then(function (tag) {
          if (tag === null) { say(text('another'), false); return null; }   // not this tag
          return accept(tag);
        }).catch(function (error) {
          say(error.message, true);
        }).then(function () { busy(take, false); });
      });

      decline.addEventListener('click', function () {
        confirmed(decline).then(function (yes) {
          if (!yes) return;
          busy(decline, true);
          request('POST', '/rfid/offers/decline', new URLSearchParams({ id: item.getAttribute('data-offer') }))
            .then(checkedAnswer).then(function () {
              var next = item.nextElementSibling || item.previousElementSibling;
              var button = next && next.querySelector('button');
              item.remove();
              if (!section.querySelector('[data-offer]')) {
                section.querySelectorAll('.intro, .lines').forEach(function (part) { part.hidden = true; });
              }
              (button || title).focus();
              sayIn(said, text('declined'), 'ok');
            }).catch(function (error) {
              say(error.message, true);
              busy(decline, false);
            });
        });
      });
    });
  }

  // ---------- System page: the upgrade, the update of the rabbit's system ----------

  // The button `startId` confirms, then POSTs to `url` and shows `dialogId` while GET `url`
  // tells the step ("Step - 2/7": the step, and the bar at 2/7), until done (data-done, then
  // the page reloaded) or failed (said; the button data-progress-close, if any, reloads).
  function setUpProgress(startId, dialogId, url) {
    var start = document.getElementById(startId);
    var dialog = document.getElementById(dialogId);
    if (!start || !dialog) return;
    var status = dialog.querySelector('[data-upgrade-status]');
    var bar = dialog.querySelector('.progress');
    var close = dialog.querySelector('[data-progress-close]');
    function report(message) {
      var step = /(.+) - ([0-9]+)\/([0-9]+)$/.exec(message);
      status.textContent = step ? step[1] : message;
      bar.classList.toggle('indeterminate', !step);
      bar.firstElementChild.style.width = step ? (100 * step[2] / step[3]) + '%' : '';
    }
    // The interface restarts during an upgrade of nabz: failed requests are expected.
    function follow() {
      request('GET', url).then(acceptedAnswer).then(function (answer) {
        if (answer.status === 'done') {
          report(dialog.getAttribute('data-done'));
          setTimeout(function () { location.reload(); }, 2000);
        } else if (answer.status === 'error') {
          // Said plainly: the rabbit went back to how it was.
          report(answer.message || dialog.getAttribute('data-failed'));
          bar.classList.add('failed');
          if (close) {
            close.hidden = false;
            close.querySelector('button').focus();
          }
        } else {
          // 'starting': systemd has not run it yet, nothing new to show.
          if (answer.status === 'ok') report(answer.message);
          setTimeout(follow, 1000);
        }
      }).catch(function () {
        report(dialog.getAttribute('data-restarting'));
        setTimeout(follow, 5000);
      });
    }
    dialog.addEventListener('cancel', function (event) { event.preventDefault(); });
    if (close) close.addEventListener('click', function () { location.reload(); });
    start.addEventListener('click', function () {
      confirmed(start).then(function (yes) {
        if (!yes) return;
        busy(start, true);
        dialog.showModal();
        request('POST', url).then(checkedAnswer).then(function () {
          setTimeout(follow, 1000);
        }).catch(function (failure) {
          if (failure.network) {
            // The interface out of reach: it may be restarting for the upgrade.
            report(failure.message);
            setTimeout(follow, 5000);
          } else {
            // Refused (a backup running, sudo): nothing started.
            dialog.close();
            busy(start, false);
            notify(failure.message, true);
          }
        });
      });
    });
  }

  // ---------- System page: the restore of a backup ----------
  // The archive is sent as the body (its CSRF token in the header, as request() does), then
  // /system-info/restore/now is asked until the end. nabzctl stops the interface during the
  // restore: failed requests are expected. The end of the session (401) also means it is
  // over and done: a restore that fails changes nothing, the key of the sessions included,
  // while a backup of another card brings its own. Once restored, the rabbit restarts: the
  // page asks for the login page until it answers, then goes to it.

  function setUpRestore() {
    var dialog = document.getElementById('restore-dialog');
    if (!dialog) return;
    var form = dialog.querySelector('form[data-restore]');
    var status = dialog.querySelector('[data-restore-status]');
    var bar = dialog.querySelector('.progress');
    var buttons = form.querySelectorAll('button');
    var running = false;
    function report(message, failed) {
      status.textContent = message;
      bar.hidden = !running;
      bar.classList.toggle('failed', !!failed);
    }
    function stop(message) {
      running = false;
      report(message, true);
      buttons.forEach(function (button) { button.disabled = false; });
    }
    function backAfterRestart() {
      fetch('/login', { credentials: 'same-origin' }).then(function (response) {
        if (response.ok) location.assign('/');
        else setTimeout(backAfterRestart, 5000);
      }, function () { setTimeout(backAfterRestart, 5000); });
    }
    function restored() {
      running = false;
      report(dialog.getAttribute('data-done'));
      setTimeout(backAfterRestart, 20000);
    }
    function follow() {
      fetch('/system-info/restore/now', {
        headers: { 'X-Requested-With': 'XMLHttpRequest' }, credentials: 'same-origin'
      }).then(function (response) {
        if (response.status === 401) return { status: 'done' };
        return acceptedAnswer(response);
      }).then(function (answer) {
        if (answer.status === 'done') restored();
        else if (answer.status === 'error') stop(answer.message || dialog.getAttribute('data-failed'));
        else setTimeout(follow, 2000);
      }).catch(function () {
        report(dialog.getAttribute('data-restarting'));
        setTimeout(follow, 5000);
      });
    }
    dialog.addEventListener('cancel', function (event) { if (running) event.preventDefault(); });
    form.addEventListener('submit', function (event) {
      event.preventDefault();
      var file = form.querySelector('input[type="file"]').files[0];
      if (!file || running) return;
      running = true;
      buttons.forEach(function (button) { button.disabled = true; });
      report(dialog.getAttribute('data-sending'));
      fetch('/system-info/restore', {
        method: 'POST',
        headers: { 'X-CSRFToken': csrfToken(), 'X-Requested-With': 'XMLHttpRequest',
          'Content-Type': 'application/gzip' },
        body: file,
        credentials: 'same-origin'
      }).then(checkedAnswer, function () { throw unreachable(); }).then(function () {
        report(dialog.getAttribute('data-restarting'));
        setTimeout(follow, 2000);
      }).catch(function (failure) { stop(failure.message); });
    });
  }

  // ---------- The banner « Installation in progress » ----------

  // While DietPi installs itself, the state is asked every 30 s: once over, the banner says the
  // rabbit is ready (the System page is reloaded: its upgrade was greyed). During the
  // installation, the interface answers, maybe slowly: a failed request is asked again later.
  function setUpInstallBanner() {
    var banner = document.getElementById('installing-banner');
    if (!banner) return;
    function ask() {
      request('GET', '/install/status').then(acceptedAnswer).then(function (answer) {
        if (answer.status === 'installing') {
          setTimeout(ask, 30000);
          return;
        }
        banner.textContent = banner.getAttribute('data-ready');
        banner.classList.remove('warn');
        banner.classList.add('ok');
        if (document.getElementById('upgrade')) setTimeout(function () { location.reload(); }, 3000);
      }).catch(function () { setTimeout(ask, 30000); });
    }
    setTimeout(ask, 30000);
  }

  // ---------- Colour choice ----------

  // select[data-colour-choice="<id>"]: colours by name (value #rrggbb) and "other", for the
  // input[type=color] of that id (the heartbeat of the Rabbit page). Choosing a name shows its
  // colour in the field; picking a colour in the field chooses "other". The server reads the
  // field only for "other".
  function setUpColourChoice() {
    document.querySelectorAll('select[data-colour-choice]').forEach(function (list) {
      var field = document.getElementById(list.getAttribute('data-colour-choice'));
      if (!field) return;
      list.addEventListener('change', function () {
        if (list.value.charAt(0) === '#') field.value = list.value;
      });
      field.addEventListener('input', function () {
        var named = Array.prototype.some.call(list.options, function (option) {
          return option.value === field.value;
        });
        list.value = named ? field.value : 'other';
      });
    });
  }

  // ---------- Countries ----------
  // [data-country="fr"] (the page Find a radio): the name of the country in the language of the
  // page (Intl.DisplayNames), the code as written by the server without it; select[data-countries
  // ="n"]: its options sorted by these names, the first n kept first (All countries, and the
  // country of the interface).

  function setUpCountries() {
    var names;
    try {
      names = new Intl.DisplayNames([root.lang || 'en'], { type: 'region' });
    } catch (error) {
      return;
    }
    document.querySelectorAll('[data-country]').forEach(function (element) {
      var code = element.getAttribute('data-country').toUpperCase();
      var name;
      try { name = names.of(code); } catch (error) { name = null; }
      if (name && name !== code) element.textContent = name;
    });
    document.querySelectorAll('select[data-countries]').forEach(function (select) {
      var kept = parseInt(select.getAttribute('data-countries'), 10) || 0;
      var options = Array.prototype.slice.call(select.options, kept);
      options.sort(function (a, b) { return a.textContent.localeCompare(b.textContent, root.lang); });
      options.forEach(function (option) { select.appendChild(option); });
    });
  }

  // ---------- Start ----------

  function start() {
    forgetRefusal();
    applyTheme(currentTheme());
    setUpThemeChoice();
    updateBadges();
    loadCards();
    setUpRabbitPanel();
    setUpVolume();
    setUpTone();
    setUpSounds();
    setUpColourChoice();
    setUpTags();
    setUpOffers();
    setUpProgress('upgrade-start', 'upgrade-dialog', '/upgrade/now');
    setUpProgress('system-update-start', 'system-update-dialog', '/upgrade/system');
    setUpRestore();
    setUpInstallBanner();
    setUpCountries();
  }
  if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', start);
  else start();

  // For the scripts of the pages (Micro, Choreographies).
  window.nabz = { request: request, checkedAnswer: checkedAnswer, pageText: pageText, confirmAction: confirmAction, drawEar: drawEar };

})();
