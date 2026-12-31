// Le site de nabz : deux petites choses, et la page reste lisible sans elles.
// 1. Le bouton « Stop the animation / Arrêter l'animation » met en pause le lapin dessiné
//    (classe .still, voir site.css) ; son libellé de reprise est dans data-restart. Le choix
//    est retenu d'une page à l'autre (localStorage, s'il est permis). Sans JavaScript, ou si
//    le système demande moins de mouvement, le bouton reste caché.
// 2. Le lien vers l'autre langue garde l'ancre de la section lue (mêmes id dans les deux pages).
(function () {
  'use strict';
  var KEY = 'nabz-site-still';

  function remembered() {
    try { return localStorage.getItem(KEY) === '1'; } catch (e) { return false; }
  }
  function remember(still) {
    try { localStorage.setItem(KEY, still ? '1' : '0'); } catch (e) { /* stockage refusé */ }
  }

  var button = document.querySelector('.pause');
  var rabbit = button && document.getElementById(button.getAttribute('aria-controls'));
  if (rabbit) {
    var labels = [button.textContent, button.dataset.restart];
    var show = function (still) {
      rabbit.classList.toggle('still', still);
      button.textContent = labels[still ? 1 : 0];
    };
    show(remembered());
    button.hidden = false;
    button.addEventListener('click', function () {
      var still = !rabbit.classList.contains('still');
      show(still);
      remember(still);
    });
  }

  var other = document.querySelector('.lang a[hreflang]');
  if (other) {
    other.addEventListener('click', function () { other.hash = location.hash; });
  }
})();
