/* Thème nabz : sélecteur de thème (Auto / Jour / Nuit / Psyché) et décor.
   Inclus dans le <head> de nabweb/_base.html, après Bootstrap et nabweb.css.
   Le choix est mémorisé dans le navigateur (localStorage). */
(function () {
  'use strict';

  var CLE = 'nabz-theme';
  var CHOIX = ['auto', 'jour', 'nuit', 'psyche'];
  var html = document.documentElement;
  var sombre = window.matchMedia ? window.matchMedia('(prefers-color-scheme: dark)') : null;

  function lire() {
    var h = /nabz=(auto|jour|nuit|psyche)/.exec(location.hash);   /* ex. http://lapin/#nabz=psyche */
    if (h) return h[1];
    try { var t = localStorage.getItem(CLE); return CHOIX.indexOf(t) >= 0 ? t : 'auto'; }
    catch (e) { return 'auto'; }
  }
  function ecrire(t) { try { localStorage.setItem(CLE, t); } catch (e) { /* navigation privée */ } }
  function effectif(t) { return t === 'auto' ? (sombre && sombre.matches ? 'nuit' : 'jour') : t; }

  /* Posé tout de suite, avant l'affichage, pour éviter un flash du thème d'origine. */
  function appliquer(t) {
    var e = effectif(t);
    html.setAttribute('data-nabz', e);
    html.setAttribute('data-nabz-choix', t);
    if (document.body) {
      majBoutons(t);
      if (e === 'psyche') { chargerPolices(); construireDecor(); }
    }
  }
  appliquer(lire());
  if (sombre) {
    var suivre = function () { if (lire() === 'auto') appliquer('auto'); };
    if (sombre.addEventListener) sombre.addEventListener('change', suivre); else sombre.addListener(suivre);
  }

  /* ---------- Dessins SVG ---------- */
  var ENCRE = '#132e5d';
  var n = 0;

  /* Silhouette du Nabaztag : corps en cloche, deux oreilles, LED.
     fou = true : version psyché, yeux en spirale, sourire béat, bulles. */
  /* contour : [couleur, épaisseur] du trait ; par défaut l'encre de la version psyché. */
  function lapin(corps, oreilles, fou, extraClasse, contour) {
    var id = 'nz' + (++n);
    var c = contour || (fou ? [ENCRE, 2.5] : null);
    var trait = c ? ' stroke="' + c[0] + '" stroke-width="' + c[1] + '" stroke-linejoin="round"' : '';
    var s = '<svg class="' + (extraClasse || '') + '" viewBox="0 0 80 104" aria-hidden="true">' +
      '<defs><linearGradient id="' + id + '" x1="0" y1="0" x2="1" y2="1">' +
      corps.map(function (c, i) { return '<stop offset="' + (i / Math.max(1, corps.length - 1)) + '" stop-color="' + c + '"/>'; }).join('') +
      '</linearGradient></defs>' +
      '<g class="oreille-g"><ellipse cx="29" cy="24" rx="7.5" ry="21" transform="rotate(-14 29 42)" fill="' + oreilles + '"' + trait + '/></g>' +
      '<g class="oreille-d"><ellipse cx="51" cy="24" rx="7.5" ry="21" transform="rotate(16 51 42)" fill="' + oreilles + '"' + trait + '/></g>' +
      '<path d="M13 98 C11 66 22 45 40 45 C58 45 69 66 67 98 Z" fill="url(#' + id + ')"' + trait + '/>' +
      '<ellipse cx="40" cy="99" rx="29" ry="4" fill="' + (fou ? ENCRE : 'rgba(0,0,0,.12)') + '" opacity="' + (fou ? '.35' : '1') + '"/>';
    if (fou) {
      s += '<path class="spirale" d="M30 64 m-4 0 a4 4 0 1 1 8 0 a3 3 0 1 1 -6 0 a2 2 0 1 1 4 0" fill="none" stroke="' + ENCRE + '" stroke-width="1.6" stroke-linecap="round"/>' +
        '<path class="spirale inverse" d="M50 64 m-4 0 a4 4 0 1 1 8 0 a3 3 0 1 1 -6 0 a2 2 0 1 1 4 0" fill="none" stroke="' + ENCRE + '" stroke-width="1.6" stroke-linecap="round"/>' +
        '<circle cx="24" cy="73" r="3.2" fill="#ff7eb6" opacity=".7"/><circle cx="56" cy="73" r="3.2" fill="#ff7eb6" opacity=".7"/>' +
        '<path d="M33 74 Q40 82 47 74" fill="#fff" stroke="' + ENCRE + '" stroke-width="2" stroke-linecap="round"/>' +
        '<circle class="bulle" cx="62" cy="46" r="3" fill="#fff" stroke="' + ENCRE + '" stroke-width="1.2"/>' +
        '<circle class="bulle" cx="66" cy="40" r="2.2" fill="#fff" stroke="' + ENCRE + '" stroke-width="1.2"/>' +
        '<circle class="bulle" cx="60" cy="36" r="1.6" fill="#fff" stroke="' + ENCRE + '" stroke-width="1.2"/>';
    } else {
      s += '<circle class="led" cx="40" cy="58" r="3.4"/>' +
        '<circle class="led" cx="31" cy="80" r="3"/><circle class="led" cx="40" cy="84" r="3"/><circle class="led" cx="49" cy="80" r="3"/>';
    }
    return s + '</svg>';
  }

  /* Champignon penché à la thedrops : pied jaune courbé, chapeau orange à pois crème. */
  function champignon(chapeau, pois, pied) {
    pied = pied || '#edbc3c';
    var t = ' stroke="' + ENCRE + '" stroke-width="2.6" stroke-linejoin="round"';
    return '<svg viewBox="0 0 90 100" aria-hidden="true">' +
      '<path d="M30 98 C26 80 30 62 44 50 C50 46 56 46 58 50 C46 60 42 78 46 98 Z" fill="' + pied + '"' + t + '/>' +
      '<g transform="rotate(-16 52 34)">' +
      '<path d="M18 44 C14 20 34 4 54 6 C74 8 88 24 84 42 C78 50 70 46 64 48 C56 51 50 56 40 54 C30 52 24 50 18 44 Z" fill="' + chapeau + '"' + t + '/>' +
      '<ellipse cx="36" cy="22" rx="6" ry="5" fill="' + pois + '"' + t.replace('2.6', '1.6') + '/>' +
      '<ellipse cx="58" cy="16" rx="5" ry="4.5" fill="' + pois + '"' + t.replace('2.6', '1.6') + '/>' +
      '<ellipse cx="72" cy="34" rx="5.5" ry="5" fill="' + pois + '"' + t.replace('2.6', '1.6') + '/>' +
      '<ellipse cx="48" cy="40" rx="4.5" ry="4" fill="' + pois + '"' + t.replace('2.6', '1.6') + '/>' +
      '</g></svg>';
  }

  /* Macaron festonné, texte en cercle, comme le « 4.8 / 5 » de thedrops. */
  function macaron() {
    var bosses = 22, R = 96, r = 88, d = '';
    for (var i = 0; i <= bosses; i++) {
      var a = (i / bosses) * Math.PI * 2;
      var x = 100 + Math.cos(a) * R, y = 100 + Math.sin(a) * R;
      if (i === 0) { d = 'M' + x.toFixed(1) + ' ' + y.toFixed(1); continue; }
      var am = ((i - .5) / bosses) * Math.PI * 2;
      var cx = 100 + Math.cos(am) * (R + 9), cy = 100 + Math.sin(am) * (R + 9);
      d += ' Q' + cx.toFixed(1) + ' ' + cy.toFixed(1) + ' ' + x.toFixed(1) + ' ' + y.toFixed(1);
    }
    var texte = 'NABAZTAG • OH, WTF • NABAZTAG • OH, WTF •';
    return '<svg viewBox="-8 -8 216 216" aria-hidden="true">' +
      '<path d="' + d + ' Z" fill="#f77a3b"/>' +
      '<defs><path id="nabz-cercle" d="M100 100 m-' + (r - 14) + ' 0 a' + (r - 14) + ' ' + (r - 14) + ' 0 1 1 ' + (2 * (r - 14)) + ' 0 a' + (r - 14) + ' ' + (r - 14) + ' 0 1 1 -' + (2 * (r - 14)) + ' 0"/></defs>' +
      '<g class="tourne"><text font-family="DynaPuff, Fredoka, sans-serif" font-size="13.5" font-weight="600" letter-spacing="2.2" fill="#ffeab2">' +
      '<textPath href="#nabz-cercle">' + texte + '</textPath></text></g>' +
      '<text x="100" y="102" text-anchor="middle" font-family="DynaPuff, Fredoka, sans-serif" font-size="34" font-weight="700" fill="#fff">★ Nabz</text>' +
      '<text x="100" y="128" text-anchor="middle" font-family="DynaPuff, Fredoka, sans-serif" font-size="15" font-weight="600" fill="#fff">tag:tag:tag</text>' +
      '</svg>';
  }

  function fleur(petales, coeur) {
    var p = '';
    for (var i = 0; i < 8; i++) {
      p += '<ellipse cx="30" cy="13" rx="7" ry="12" transform="rotate(' + (i * 45) + ' 30 30)" fill="' + petales + '" stroke="' + ENCRE + '" stroke-width="2"/>';
    }
    return '<svg viewBox="0 0 60 60" aria-hidden="true">' + p +
      '<circle cx="30" cy="30" r="8" fill="' + coeur + '" stroke="' + ENCRE + '" stroke-width="2"/></svg>';
  }

  /* Arc-en-ciel seventies : bandes épaisses cernées d'encre. */
  function arc() {
    var couleurs = ['#db6c36', '#ffd64f', '#e18ab7', '#6184c2'];
    var s = '<svg viewBox="0 0 400 210" aria-hidden="true">';
    couleurs.forEach(function (c, i) {
      var r = 190 - i * 34;
      s += '<path d="M' + (200 - r) + ' 205 A' + r + ' ' + r + ' 0 0 1 ' + (200 + r) + ' 205" fill="none" stroke="' + ENCRE + '" stroke-width="34"/>' +
        '<path d="M' + (200 - r) + ' 205 A' + r + ' ' + r + ' 0 0 1 ' + (200 + r) + ' 205" fill="none" stroke="' + c + '" stroke-width="28"/>';
    });
    return s + '</svg>';
  }

  /* Bord de coulures : crème qui fond sur la bande bleue. */
  function coulures() {
    var d = 'M0 0 H1200 V40';
    var x = 1200;
    var gouttes = [[60, 70], [45, 120], [80, 55], [50, 140], [70, 80], [40, 105], [90, 60], [55, 130], [65, 75], [48, 115], [75, 90], [60, 60], [45, 100], [70, 125], [50, 70], [60, 95], [52, 80], [56, 110], [50, 65]];
    for (var i = 0; x > 0; i++) {
      var w = gouttes[i % gouttes.length][0], h = gouttes[i % gouttes.length][1];
      var x2 = Math.max(0, x - w);
      var m = (x + x2) / 2;
      d += ' C' + (x - 8) + ' 40 ' + (m + w * .32) + ' ' + h + ' ' + m + ' ' + h +
        ' C' + (m - w * .32) + ' ' + h + ' ' + (x2 + 8) + ' 40 ' + x2 + ' 40';
      x = x2;
    }
    d += ' V0 Z';
    return '<svg viewBox="0 0 1200 150" preserveAspectRatio="none" aria-hidden="true"><path d="' + d + '" fill="#f7ece3" stroke="#132e5d" stroke-width="0"/></svg>';
  }

  function icone(nom) {
    var p = {
      auto: '<circle cx="12" cy="12" r="8.5" fill="none" stroke="currentColor" stroke-width="2"/><path d="M12 3.5a8.5 8.5 0 0 1 0 17z" fill="currentColor"/>',
      jour: '<circle cx="12" cy="12" r="4.2" fill="currentColor"/><g stroke="currentColor" stroke-width="2" stroke-linecap="round"><path d="M12 2.5v2.2M12 19.3v2.2M2.5 12h2.2M19.3 12h2.2M5.3 5.3l1.6 1.6M17.1 17.1l1.6 1.6M5.3 18.7l1.6-1.6M17.1 6.9l1.6-1.6"/></g>',
      nuit: '<path d="M20 14.5A8.5 8.5 0 0 1 9.5 4a8.5 8.5 0 1 0 10.5 10.5z" fill="currentColor"/>',
      psyche: '<path d="M3 12a9 9 0 0 1 18 0c-3 1.5-15 1.5-18 0z" fill="currentColor"/><path d="M10 13.5c-.3 2.5-.6 4.8-1 7h6c-.4-2.2-.7-4.5-1-7" fill="none" stroke="currentColor" stroke-width="2"/>'
    }[nom];
    return '<svg viewBox="0 0 24 24" aria-hidden="true">' + p + '</svg>';
  }

  /* ---------- Interface ---------- */
  function majBoutons(t) {
    var bs = document.querySelectorAll('.nabz-switch button');
    for (var i = 0; i < bs.length; i++) bs[i].setAttribute('aria-pressed', bs[i].getAttribute('data-t') === t ? 'true' : 'false');
  }

  function ajouterSelecteur() {
    var nav = document.querySelector('header.navbar .navbar-collapse') || document.querySelector('header.navbar');
    if (!nav || document.querySelector('.nabz-switch')) return;
    var libelles = { auto: 'Auto', jour: 'Jour', nuit: 'Nuit', psyche: 'Psyché' };
    var g = document.createElement('div');
    g.className = 'nabz-switch';
    g.setAttribute('role', 'group');
    g.setAttribute('aria-label', 'Thème de l’interface');
    CHOIX.forEach(function (t) {
      var b = document.createElement('button');
      b.type = 'button';
      b.setAttribute('data-t', t);
      b.title = 'Thème : ' + libelles[t];
      b.innerHTML = icone(t) + '<span>' + libelles[t] + '</span>';
      b.addEventListener('click', function () { ecrire(t); appliquer(t); });
      g.appendChild(b);
    });
    var droite = nav.querySelector('.navbar-right');
    if (droite) nav.insertBefore(g, droite); else nav.appendChild(g);
  }

  function ajouterLogo() {
    var marque = document.querySelector('.navbar-brand');
    if (!marque || marque.querySelector('.nabz-logo')) return;
    var span = document.createElement('span');
    span.innerHTML = lapin(['#ffffff', '#ece8f7'], '#ffffff', false, 'nabz-logo', ['#6c6879', 2]);
    marque.insertBefore(span.firstChild, marque.firstChild);
  }

  function ajouterHeros() {
    var jumbo = document.querySelector('.jumbotron');
    if (!jumbo || jumbo.querySelector('.nabz-hero-lapin')) return;
    var span = document.createElement('span');
    span.innerHTML = lapin(['#ffffff', '#efeaf8'], '#ffffff', false, 'nabz-hero-lapin nabz-logo', ['#bdb6cf', 1.5]);
    jumbo.appendChild(span.firstChild);
    var m = document.createElement('div');
    m.className = 'nabz-macaron';
    m.setAttribute('aria-hidden', 'true');
    m.innerHTML = macaron() + '<div class="champi-macaron">' + champignon('#db6c36', '#fffcfa') + '</div>';
    jumbo.appendChild(m);
  }

  var POLICES = false;
  function chargerPolices() {
    if (POLICES) return;
    POLICES = true;
    var l = document.createElement('link');
    l.rel = 'stylesheet';
    l.href = '/static/nabweb/nabz/polices/polices.css';  /* hébergées sur le lapin : rien n'est demandé à Google */
    document.head.appendChild(l);
  }

  var DECOR = false;
  function construireDecor() {
    if (DECOR || !document.body) return;
    DECOR = true;
    var d = document.createElement('div');
    d.id = 'nabz-trip';
    d.setAttribute('aria-hidden', 'true');
    var h = '';

    h += '<div class="bande">' + coulures() + '</div>';
    h += '<div class="arc a1">' + arc() + '</div><div class="arc a2">' + arc() + '</div>';

    [[150, '9%', '95s', '-10s'], [230, '74%', '120s', '-70s'], [120, '40%', '80s', '-35s'], [190, '86%', '140s', '-100s']]
      .forEach(function (c) {
        h += '<div class="nuage" style="--w:' + c[0] + 'px;top:' + c[1] + ';--d:' + c[2] + ';--delai:' + c[3] + '"></div>';
      });

    [['#e18ab7', '#ffd64f', '2.5%', '30%'], ['#6184c2', '#ffd64f', '95%', '18%'], ['#ffd64f', '#db6c36', '94%', '50%'], ['#fffcfa', '#e18ab7', '1.5%', '64%'], ['#9ad7b5', '#ffd64f', '46%', '92%']]
      .forEach(function (f, i) {
        h += '<div class="fleur" style="left:' + f[2] + ';top:' + f[3] + ';--d:' + (14 + i * 4) + 's;width:' + (34 + (i % 3) * 14) + 'px">' + fleur(f[0], f[1]) + '</div>';
      });

    [['#db6c36', '#fffcfa', '6%', 84, '3.2s', '0s'], ['#e18ab7', '#fffcfa', '18%', 60, '2.7s', '-1s'], ['#6184c2', '#ffeab2', '80%', 74, '3.6s', '-.6s'],
     ['#f77a3b', '#fffcfa', '91%', 56, '2.9s', '-1.8s'], ['#5aa4e3', '#fffcfa', '68%', 48, '3.1s', '-2.3s']]
      .forEach(function (c) {
        h += '<div class="champi" style="left:' + c[2] + ';width:' + c[3] + 'px;--d:' + c[4] + ';--delai:' + c[5] + '">' + champignon(c[0], c[1]) + '</div>';
      });

    var lapins = [
      [['#ff5fa2', '#ffd64f'], '#6184c2', '1.2%', '12%', 70, '9s', '0s', '16s'],
      [['#6184c2', '#9ad7b5'], '#db6c36', '93%', '28%', 64, '11s', '-3s', '12s'],
      [['#ffd64f', '#db6c36'], '#e18ab7', '1.5%', '44%', 58, '8s', '-5s', '20s'],
      [['#9ad7b5', '#6184c2'], '#ffd64f', '93.5%', '58%', 62, '10s', '-2s', '14s'],
      [['#c4a8ff', '#ff5fa2'], '#9ad7b5', '30%', '80%', 72, '12s', '-7s', '18s'],
      [['#db6c36', '#e18ab7'], '#6184c2', '60%', '84%', 56, '9.5s', '-4s', '22s']
    ];
    lapins.forEach(function (l) {
      h += '<div class="lapin" style="left:' + l[2] + ';top:' + l[3] + ';width:' + l[4] + 'px;--d:' + l[5] + ';--delai:' + l[6] + ';--c:' + l[7] + '">' + lapin(l[0], l[1], true) + '</div>';
    });

    d.innerHTML = h;
    document.body.insertBefore(d, document.body.firstChild);
  }

  function demarrer() {
    ajouterLogo();
    ajouterHeros();
    ajouterSelecteur();
    appliquer(lire());
  }
  if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', demarrer);
  else demarrer();
})();
