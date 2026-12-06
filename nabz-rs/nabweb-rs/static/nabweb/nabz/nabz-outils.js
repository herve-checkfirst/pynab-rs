/* Thème nabz : outils ajoutés à l'interface (routes /nabz/… de nabweb-rs, src/pages/nabz.rs).
   - Accueil : réglage du volume, écoute des sons du lapin.
   - Page NFC : comment créer un tag « Éteindre le lapin ».
   Code et textes en français, non traduits : c'est le thème personnel d'une famille, à
   l'écart de la convention de l'interface (code en anglais, textes traduits). Les vues
   répondent selon la convention de nabweb : {status, message} ; seuls les textes
   affichés sont en français. */
(function () {
  'use strict';
  var API = '/nabz';

  function jetonCsrf() {
    var meta = document.querySelector('meta[name="csrf-token"]');
    return meta ? meta.content : '';
  }

  function appel(methode, chemin, corps) {
    var entetes = { 'X-CSRFToken': jetonCsrf() };
    if (corps) entetes['Content-Type'] = 'application/json';
    return fetch(API + chemin, {
      method: methode,
      credentials: 'same-origin',
      headers: entetes,
      body: corps ? JSON.stringify(corps) : undefined
    }).then(function (http) {
      return http.json().catch(function () { return {}; }).then(function (reponse) {
        if (!http.ok) throw new Error(reponse.message || ('HTTP ' + http.status));
        return reponse;
      });
    });
  }

  function el(tag, attrs, enfants) {
    var e = document.createElement(tag);
    Object.keys(attrs || {}).forEach(function (k) {
      if (k === 'text') e.textContent = attrs[k];
      else if (k === 'class') e.className = attrs[k];
      else e.setAttribute(k, attrs[k]);
    });
    (enfants || []).forEach(function (c) { if (c) e.appendChild(c); });
    return e;
  }

  function carte(titre, id, corps, pied, large) {
    return el('div', { class: (large ? 'col-xl-8 col-lg-10 col-md-10' : 'col-md-6') + ' mb-3 nabz-outil' }, [
      el('div', { class: 'card', id: id }, [
        el('div', { class: 'card-header' }, [el('h5', { class: 'card-title', text: titre })]),
        el('div', { class: 'card-body' }, corps),
        pied ? el('div', { class: 'card-footer' }, pied) : null
      ])
    ]);
  }

  function etatTexte(noeud, texte, erreur) {
    noeud.textContent = texte;
    noeud.className = 'nabz-etat' + (erreur ? ' nabz-erreur' : '');
  }

  /* ---------- Volume ---------- */
  function carteVolume() {
    var valeur = el('output', { class: 'nabz-volume-valeur', text: '…' });
    var curseur = el('input', { type: 'range', min: '0', max: '100', step: '5', class: 'nabz-curseur', 'aria-label': 'Volume du lapin', disabled: '' });
    var etat = el('small', { class: 'nabz-etat' });
    var essai = el('button', { type: 'button', class: 'btn btn-outline-primary ml-2 float-right', text: 'Tester' });
    var minuteur;

    appel('GET', '/volume').then(function (reponse) {
      curseur.value = reponse.volume; valeur.textContent = reponse.volume + ' %';
      curseur.removeAttribute('disabled');
    }).catch(function (e) { etatTexte(etat, 'Volume indisponible : ' + e.message, true); });

    curseur.addEventListener('input', function () {
      valeur.textContent = curseur.value + ' %';
      clearTimeout(minuteur);
      minuteur = setTimeout(function () {
        etatTexte(etat, 'Réglage…');
        appel('POST', '/volume', { volume: parseInt(curseur.value, 10) })
          .then(function (reponse) { valeur.textContent = reponse.volume + ' %'; etatTexte(etat, 'Volume enregistré.'); })
          .catch(function (e) { etatTexte(etat, 'Échec : ' + e.message, true); });
      }, 450);
    });
    essai.addEventListener('click', function () {
      appel('POST', '/sounds/play', { folder: 'nabsurprised' })
        .then(function () { etatTexte(etat, 'Le lapin joue un son au hasard.'); })
        .catch(function (e) { etatTexte(etat, 'Échec : ' + e.message, true); });
    });

    return carte('Volume', 'nabz-volume', [
      el('p', { text: 'Volume du haut-parleur du lapin. Il est conservé après un redémarrage.' }),
      el('div', { class: 'nabz-volume-ligne' }, [
        el('span', { class: 'nabz-volume-icone', 'aria-hidden': 'true', text: '🔈' }), curseur,
        el('span', { class: 'nabz-volume-icone', 'aria-hidden': 'true', text: '🔊' }), valeur
      ]),
      etat
    ], [essai]);
  }

  /* ---------- Sons ---------- */
  function carteSons() {
    var choix = el('select', { 'aria-label': 'Dossier de sons', disabled: '' }, [el('option', { text: 'Chargement…' })]);
    var liste = el('ul', { class: 'nabz-sons-liste' });
    var etat = el('small', { class: 'nabz-etat' });
    var hasard = el('button', { type: 'button', class: 'btn btn-primary ml-2 float-right', text: 'Au hasard', disabled: '' });

    // corps : { sound: … } pour un son précis, { folder: … } pour un son du dossier au hasard.
    function jouer(corps, bouton) {
      if (bouton) bouton.classList.add('nabz-joue');
      appel('POST', '/sounds/play', corps)
        .then(function (reponse) { etatTexte(etat, '▶ ' + reponse.sound); })
        .catch(function (e) { etatTexte(etat, 'Échec : ' + e.message, true); })
        .then(function () { if (bouton) setTimeout(function () { bouton.classList.remove('nabz-joue'); }, 1500); });
    }

    appel('GET', '/sounds').then(function (reponse) {
      choix.innerHTML = '';
      choix.appendChild(el('option', { value: '', text: 'Choisir un dossier (' + reponse.folders.length + ')' }));
      reponse.folders.forEach(function (dossier) {
        choix.appendChild(el('option', { value: dossier.folder, text: dossier.folder + ' (' + dossier.count + ')' }));
      });
      choix.removeAttribute('disabled');
    }).catch(function (e) { etatTexte(etat, 'Liste indisponible : ' + e.message, true); });

    choix.addEventListener('change', function () {
      liste.innerHTML = '';
      if (!choix.value) { hasard.setAttribute('disabled', ''); return; }
      hasard.removeAttribute('disabled');
      etatTexte(etat, 'Chargement…');
      appel('GET', '/sounds?folder=' + encodeURIComponent(choix.value)).then(function (reponse) {
        etatTexte(etat, reponse.sounds.length + ' son(s). Cliquez pour l’écouter sur le lapin.');
        // Au plus 300 boutons : au-delà, la page devient lente sur un vieux téléphone.
        reponse.sounds.slice(0, 300).forEach(function (son) {
          var bouton = el('button', { type: 'button', class: 'nabz-son', title: 'Jouer sur le lapin', text: '▶ ' + son.split('/').pop() });
          bouton.addEventListener('click', function () { jouer({ sound: son }, bouton); });
          liste.appendChild(el('li', {}, [bouton]));
        });
      }).catch(function (e) { etatTexte(etat, 'Échec : ' + e.message, true); });
    });
    hasard.addEventListener('click', function () { if (choix.value) jouer({ folder: choix.value }, hasard); });

    return carte('Sons du lapin', 'nabz-sons', [
      el('p', { text: 'Écoutez les sons que le lapin utilise, service par service. Ils sont joués sur le lapin lui-même.' }),
      choix, liste, etat
    ], [hasard]);
  }


  /* ---------- Page NFC : tag « Éteindre » ---------- */
  function carteEteindre() {
    // Le webhook du tag est appelé par le lapin lui-même : adresse locale, valable sur tout lapin.
    var url = 'http://127.0.0.1' + API + '/shutdown?mode=shutdown';
    var urlRedem = 'http://127.0.0.1' + API + '/shutdown?mode=reboot';
    var copie = el('button', { type: 'button', class: 'btn btn-outline-primary btn-sm ml-2', text: 'Copier' });
    copie.addEventListener('click', function () {
      if (navigator.clipboard) navigator.clipboard.writeText(url).then(function () { copie.textContent = 'Copié'; });
    });
    var ol = el('ol', {}, [
      el('li', { text: 'Ci-dessous, choisissez l’application « Webhook » pour un tag.' }),
      el('li', {}, [document.createTextNode('Comme adresse, indiquez : '), el('code', { text: url }), copie]),
      el('li', { text: 'Écrivez le tag, puis posez-le sur le nez du lapin pour l’éteindre proprement.' })
    ]);
    return carte('Éteindre le lapin avec un tag', 'nabz-eteindre', [
      el('p', { text: 'Pour débrancher le lapin sans abîmer sa carte SD, éteignez-le d’abord avec un tag NFC.' }),
      ol,
      el('p', {}, [el('small', {}, [document.createTextNode('Pour redémarrer plutôt qu’éteindre : '), el('code', { text: urlRedem })])])
    ]);
  }

  function demarrer() {
    var conteneur = document.querySelector('.container-fluid');
    if (!conteneur || document.querySelector('.nabz-outil')) return;
    var chemin = location.pathname.replace(/\/+$/, '') || '/';
    if (chemin === '/') {
      var rangee = el('div', { class: 'row nabz-outils' }, [carteVolume(), carteSons()]);
      var apres = conteneur.querySelector('.row');
      if (apres && apres.nextSibling) conteneur.insertBefore(rangee, apres.nextSibling); else conteneur.appendChild(rangee);
    } else if (chemin === '/rfid') {
      conteneur.insertBefore(el('div', { class: 'row justify-content-center nabz-outils' }, [carteEteindre()]), conteneur.firstChild);
    }
  }
  if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', demarrer);
  else demarrer();
})();
