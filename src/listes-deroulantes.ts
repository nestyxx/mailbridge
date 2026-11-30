// @ts-nocheck
// Port de assets/js/listes-deroulantes.js du Webgest (mêmes menus déroulants dessinés, mêmes raccourcis clavier) : le menu natif d'un <select> n'est pas stylable.
/**
 * Listes déroulantes aux couleurs du Webgest (demande du 19/10) : le menu natif d'un <select> (dessiné par le système, non
 * stylable) est remplacé par un menu dessiné, de même style que le menu « Réponse type ». Le <select> reste l'élément du
 * formulaire (valeur, validation, libellé, onchange) et sert de bouton d'ouverture : seul l'affichage de la liste change.
 *
 * - souris : clic sur la liste = ouverture/fermeture ; clavier : Espace, F4 ou Alt+↓ ouvrent ; ↑ ↓ Début Fin naviguent,
 *   Entrée/Espace choisissent, Échap/Tab ferment ; saisie d'une lettre = saut à l'option correspondante ;
 * - écrans tactiles : le sélecteur natif est conservé (plus adapté) ;
 * - `data-natif` sur un <select> : conserve le menu natif ; les listes à choix multiples sont ignorées.
 *
 * Délégation d'évènements : les listes ajoutées après coup (rafraîchissements en direct, formulaires dynamiques) sont reprises.
 */
(function () {
  if (window.matchMedia && window.matchMedia('(pointer: coarse)').matches) { return; }

  var popup = null;      // menu ouvert
  var liste = null;      // <select> auquel il est rattaché
  var lignes = [];       // [{el, option, index}] lignes sélectionnables
  var actif = -1;        // ligne en surbrillance
  var saisie = '';       // saisie rapide (lettres)
  var delaiSaisie = null;

  function eligible(el) {
    return el && el.tagName === 'SELECT' && !el.multiple && !(el.size > 1) && !el.hasAttribute('data-natif');
  }

  function fermer() {
    if (popup) { popup.remove(); }
    popup = null; liste = null; lignes = []; actif = -1;
  }

  function surligner(i, defiler) {
    if (actif >= 0 && lignes[actif]) { lignes[actif].el.classList.remove('bg-slate-50'); }
    actif = i;
    if (i >= 0 && lignes[i]) {
      lignes[i].el.classList.add('bg-slate-50');
      if (defiler) { lignes[i].el.scrollIntoView({ block: 'nearest' }); }
    }
  }

  function choisir(i) {
    var l = lignes[i];
    var select = liste;
    if (!l || !select) { return; }
    var change = select.selectedIndex !== l.index;
    fermer();
    select.focus();
    if (change) {
      select.selectedIndex = l.index;
      select.dispatchEvent(new Event('input', { bubbles: true }));
      select.dispatchEvent(new Event('change', { bubbles: true }));
    }
  }

  function ligne(option, groupe) {
    var el = document.createElement('div');
    var choisie = option.selected;
    el.setAttribute('role', 'option');
    el.setAttribute('aria-selected', choisie ? 'true' : 'false');
    el.className = 'flex items-center justify-between gap-3 px-3 py-2 text-left text-sm text-ink transition'
      + (groupe ? ' pl-6' : '') + (choisie ? ' font-medium' : '')
      + (option.disabled ? ' cursor-not-allowed opacity-50' : ' cursor-pointer');
    var texte = document.createElement('span');
    texte.className = 'min-w-0 flex-1 truncate';
    texte.textContent = option.textContent;
    el.appendChild(texte);
    if (choisie) {
      var coche = document.createElement('span');
      coche.className = 'material-symbols-outlined shrink-0 text-[18px] text-brand';
      coche.textContent = 'check';
      el.appendChild(coche);
    }
    if (!option.disabled) {
      var i = lignes.length;
      el.addEventListener('mouseenter', function () { surligner(i, false); });
      el.addEventListener('mousedown', function (e) { e.preventDefault(); choisir(i); });
      lignes.push({ el: el, option: option, index: option.index });
    }
    popup.appendChild(el);
  }

  function ouvrir(select) {
    if (select.disabled) { return; }
    fermer();
    liste = select;
    popup = document.createElement('div');
    popup.setAttribute('role', 'listbox');
    popup.className = 'fixed z-[60] overflow-auto rounded-md border border-slate-200 bg-white py-1 shadow-sm';
    Array.prototype.forEach.call(select.children, function (n) {
      if (n.tagName === 'OPTGROUP') {
        var t = document.createElement('div');
        t.className = 'px-3 pb-1 pt-2 text-xs font-medium uppercase tracking-wide text-slate';
        t.textContent = n.label;
        popup.appendChild(t);
        Array.prototype.forEach.call(n.children, function (o) { ligne(o, true); });
      } else if (n.tagName === 'OPTION') {
        ligne(n, false);
      }
    });
    document.body.appendChild(popup);

    // Position : sous la liste (ou au-dessus s'il n'y a pas la place), largeur au moins égale à celle de la liste.
    var r = select.getBoundingClientRect();
    var maxH = 288;
    var bas = window.innerHeight - r.bottom - 8;
    var haut = r.top - 8;
    popup.style.minWidth = r.width + 'px';
    popup.style.maxWidth = Math.max(r.width, Math.min(480, window.innerWidth - 16)) + 'px';
    var largeur = popup.offsetWidth;
    popup.style.left = Math.max(8, Math.min(r.left, window.innerWidth - largeur - 8)) + 'px';
    if (popup.scrollHeight > bas && haut > bas) {
      popup.style.maxHeight = Math.min(maxH, haut) + 'px';
      popup.style.bottom = (window.innerHeight - r.top + 4) + 'px';
    } else {
      popup.style.maxHeight = Math.min(maxH, bas) + 'px';
      popup.style.top = (r.bottom + 4) + 'px';
    }
    var courant = lignes.findIndex(function (l) { return l.index === select.selectedIndex; });
    surligner(courant >= 0 ? courant : 0, true);
  }

  function deplacer(pas) {
    if (!lignes.length) { return; }
    surligner(Math.max(0, Math.min(lignes.length - 1, actif + pas)), true);
  }

  // Ouverture à la souris : le clic ne doit pas déclencher le menu natif.
  document.addEventListener('mousedown', function (e) {
    var select = e.target.closest ? e.target.closest('select') : null;
    if (eligible(select)) {
      e.preventDefault();
      select.focus();
      if (liste === select) { fermer(); } else { ouvrir(select); }
      return;
    }
    if (popup && !(e.target.closest && e.target.closest('[role="listbox"]'))) { fermer(); }
  }, true);

  document.addEventListener('keydown', function (e) {
    if (popup) {
      switch (e.key) {
        case 'ArrowDown': e.preventDefault(); deplacer(1); return;
        case 'ArrowUp': e.preventDefault(); deplacer(-1); return;
        case 'Home': e.preventDefault(); surligner(0, true); return;
        case 'End': e.preventDefault(); surligner(lignes.length - 1, true); return;
        case 'Enter': case ' ': e.preventDefault(); choisir(actif); return;
        case 'Escape': e.preventDefault(); { var s = liste; fermer(); if (s) { s.focus(); } } return;
        case 'Tab': fermer(); return;
        default:
          if (e.key.length === 1 && !e.ctrlKey && !e.metaKey && !e.altKey) {
            clearTimeout(delaiSaisie);
            saisie += e.key.toLowerCase();
            delaiSaisie = setTimeout(function () { saisie = ''; }, 700);
            var i = lignes.findIndex(function (l) { return l.option.textContent.trim().toLowerCase().indexOf(saisie) === 0; });
            if (i >= 0) { surligner(i, true); }
          }
          return;
      }
    }
    var cible = e.target;
    if (eligible(cible) && (e.key === ' ' || e.key === 'F4' || (e.altKey && e.key === 'ArrowDown'))) {
      e.preventDefault();
      ouvrir(cible);
    }
  }, true);

  window.addEventListener('resize', fermer);
  document.addEventListener('scroll', function (e) {
    if (popup && !(e.target && e.target.nodeType === 1 && e.target.closest && e.target.closest('[role="listbox"]'))) { fermer(); }
  }, true);
})();
