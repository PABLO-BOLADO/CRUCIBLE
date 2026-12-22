/* CRUCIBLE interactive product guide — navigation, lightbox, modes, notes, video. No dependencies. */
(function () {
  'use strict';

  var stage = document.getElementById('stage');
  var slides = Array.prototype.slice.call(document.querySelectorAll('.slide'));
  var slugs = slides.map(function (s) { return s.getAttribute('data-slug'); });
  var progressTop = document.getElementById('progressTop');
  var live = document.getElementById('live');
  var notesPanel = document.getElementById('notesPanel');
  var notesText = document.getElementById('notesText');
  var notesLabel = document.getElementById('notesLabel');
  var btnNotes = document.getElementById('btnNotes');
  var btnPrint = document.getElementById('btnPrint');
  var lightbox = document.getElementById('lightbox');
  var lightboxImg = document.getElementById('lightboxImg');
  var lightboxTitle = document.getElementById('lightboxTitle');
  var lightboxStage = document.getElementById('lightboxStage');
  var lightboxZoom = document.getElementById('lightboxZoom');
  var btnZoomIn = document.getElementById('btnZoomIn');
  var btnZoomOut = document.getElementById('btnZoomOut');
  var btnZoomReset = document.getElementById('btnZoomReset');
  var btnLightboxClose = document.getElementById('btnLightboxClose');
  var current = -1;
  var lastTrigger = null;
  var zoom = 1;

  /* ---------- Stage scaling (letterbox 16:9) ---------- */
  function fitStage() {
    var k = Math.min(window.innerWidth / 1920, window.innerHeight / 1080);
    if (!isFinite(k) || k <= 0) k = 1;
    stage.style.transform = 'translate(-50%, -50%) scale(' + k + ')';
  }
  window.addEventListener('resize', fitStage);
  fitStage();

  /* ---------- Hash routing ---------- */
  function normalize(raw) {
    var h = String(raw || '').replace(/^#\/?/, '').replace(/^\/+|\/+$/g, '').toLowerCase();
    try { h = decodeURIComponent(h); } catch (e) { /* keep raw */ }
    h = h.replace(/^#\/?/, '').replace(/^\/+|\/+$/g, '');
    var m = h.match(/^steps?[\/-]?(\d+)$/);
    if (m) h = 'step/' + parseInt(m[1], 10);
    var aliases = {
      '': 'cover', 'start': 'cover', 'cover': 'cover',
      'promise': 'promise',
      'route': 'route', 'routes': 'route', 'steps': 'route',
      'setup': 'setup', 'set-up': 'setup',
      'working': 'working',
      'close': 'close', 'project-close': 'close', 'projectclose': 'close',
      'decisions': 'decisions',
      'audit': 'audit', 'audit-trail': 'audit',
      'modes': 'modes', 'two-modes': 'modes',
      'results': 'results',
      'video': 'video',
      'limits': 'limits',
      'package': 'package'
    };
    if (aliases[h]) return slugs.indexOf(aliases[h]);
    return slugs.indexOf(h);
  }

  function indexFromLocation() {
    var i = normalize(location.hash);
    if (i < 0) {
      // tolerate "#/step/99" by clamping
      var m = String(location.hash).match(/(\d+)\s*$/);
      if (m && /step/i.test(location.hash)) {
        var n = parseInt(m[1], 10);
        if (n >= 1 && n <= 12) return slugs.indexOf('step/' + n);
      }
    }
    return i;
  }

  /* ---------- Show a slide ---------- */
  function updateNotes() {
    if (!notesPanel || notesPanel.hidden) return;
    var slide = slides[current];
    var notesEl = slide.querySelector('.slide-notes');
    notesText.textContent = notesEl ? notesEl.textContent.trim() : '';
    notesLabel.textContent = 'Speaker notes · Slide ' + (current + 1) + ' of ' + slides.length +
      ' · ' + (current + 1) + '/' + slides.length;
  }

  function show(i, opts) {
    opts = opts || {};
    if (i < 0 || i >= slides.length) return;
    if (i === current) return;
    if (current >= 0) {
      var prev = slides[current];
      prev.classList.remove('active');
      prev.setAttribute('aria-hidden', 'true');
      prev.setAttribute('inert', '');
    }
    current = i;
    var slide = slides[i];
    slide.classList.add('active');
    slide.removeAttribute('aria-hidden');
    slide.removeAttribute('inert');
    progressTop.style.width = (((i + 1) / slides.length) * 100).toFixed(3) + '%';
    var titleEl = slide.querySelector('.title');
    var title = titleEl ? titleEl.textContent.replace(/\s+/g, ' ').trim() : 'CRUCIBLE guide';
    document.title = (i + 1) + '/' + slides.length + ' · ' + title + ' · CRUCIBLE guide';
    if (live) live.textContent = 'Slide ' + (i + 1) + ' of ' + slides.length + ': ' + title;
    updateNotes();
    if (!opts.noFocus) {
      try { slide.focus({ preventScroll: true }); } catch (e) { slide.focus(); }
    }
  }

  function goTo(i) {
    if (i < 0) i = 0;
    if (i >= slides.length) i = slides.length - 1;
    var target = '#/' + slugs[i];
    if (location.hash === target) {
      show(i);
    } else {
      location.hash = target;
    }
  }

  window.addEventListener('hashchange', function () {
    var i = indexFromLocation();
    if (i < 0) {
      history.replaceState(null, '', '#/' + slugs[0]);
      show(0);
    } else {
      show(i);
    }
  });

  /* ---------- Notes ---------- */
  function setNotes(open) {
    if (!notesPanel) return;
    notesPanel.hidden = !open;
    if (btnNotes) btnNotes.setAttribute('aria-pressed', open ? 'true' : 'false');
    if (open) updateNotes();
  }
  function toggleNotes() {
    setNotes(notesPanel.hidden);
  }

  /* ---------- Lightbox ---------- */
  function layoutLightbox() {
    var rect = lightboxStage.getBoundingClientRect();
    var maxW = Math.max(200, rect.width - 48);
    var maxH = Math.max(120, rect.height - 24);
    var unit = Math.min(maxW / 16, maxH / 10);
    var w = Math.round(unit * 16 * zoom);
    lightboxImg.style.width = w + 'px';
    lightboxZoom.textContent = Math.round(zoom * 100) + '%';
  }

  function openLightbox(trigger) {
    var img = trigger.querySelector('img') || trigger;
    if (!img || !img.getAttribute('src')) return;
    lastTrigger = trigger;
    zoom = 1;
    lightboxImg.src = img.getAttribute('src');
    lightboxImg.alt = img.getAttribute('alt') || '';
    var label = trigger.getAttribute('data-shot-title') || img.getAttribute('alt') || 'Screenshot';
    lightboxTitle.textContent = label;
    lightbox.hidden = false;
    layoutLightbox();
    try { btnLightboxClose.focus(); } catch (e) {}
  }

  function closeLightbox() {
    if (lightbox.hidden) return;
    lightbox.hidden = true;
    lightboxImg.removeAttribute('src');
    zoom = 1;
    if (lastTrigger) {
      try { lastTrigger.focus({ preventScroll: true }); } catch (e) { lastTrigger.focus(); }
      lastTrigger = null;
    }
  }

  function setZoom(z) {
    zoom = Math.max(1, Math.min(4, z));
    layoutLightbox();
  }
  window.addEventListener('resize', function () {
    if (!lightbox.hidden) layoutLightbox();
  });

  /* ---------- Mode switcher (Guided / Technical) ---------- */
  function setMode(slide, mode) {
    var img = slide.querySelector('#modeBigImg');
    var cap = slide.querySelector('#modeCaption');
    if (!img) return;
    var src = slide.getAttribute('data-mode-' + mode);
    var alt = slide.getAttribute('data-mode-' + mode + '-alt');
    var caption = slide.getAttribute('data-mode-' + mode + '-caption');
    if (src) img.setAttribute('src', src);
    if (alt) img.setAttribute('alt', alt);
    if (cap && caption) cap.textContent = caption;
    var btn = slide.querySelector('.shot-btn');
    if (btn && alt) btn.setAttribute('data-shot-title', alt);
    Array.prototype.forEach.call(slide.querySelectorAll('[data-mode-btn]'), function (b) {
      b.setAttribute('aria-pressed', b.getAttribute('data-mode-btn') === mode ? 'true' : 'false');
    });
    slide.setAttribute('data-current-mode', mode);
  }

  /* ---------- Video chapters ---------- */
  function initVideo() {
    var video = document.getElementById('guideVideo');
    if (!video) return;
    var buttons = Array.prototype.slice.call(document.querySelectorAll('.chapter-btn'));
    if (!buttons.length) return;
    buttons.forEach(function (b) {
      b.addEventListener('click', function () {
        var t = parseFloat(b.getAttribute('data-start')) || 0;
        try { video.currentTime = t; } catch (e) {}
        var p = video.play();
        if (p && typeof p.catch === 'function') p.catch(function () {});
      });
    });
    function markActive() {
      var t = video.currentTime || 0;
      var active = buttons[0];
      buttons.forEach(function (b) {
        if ((parseFloat(b.getAttribute('data-start')) || 0) <= t + 0.05) active = b;
      });
      buttons.forEach(function (b) {
        var on = b === active;
        b.classList.toggle('active', on);
        if (on) b.setAttribute('aria-current', 'true'); else b.removeAttribute('aria-current');
      });
    }
    video.addEventListener('timeupdate', markActive);
    markActive();
  }

  /* ---------- Click delegation ---------- */
  document.addEventListener('click', function (e) {
    var t = e.target;
    if (!t || !t.closest) return;
    var nav = t.closest('[data-nav]');
    if (nav) {
      if (nav.disabled) return;
      e.preventDefault();
      var action = nav.getAttribute('data-nav');
      if (action === 'prev') goTo(current - 1);
      else if (action === 'next') goTo(current + 1);
      else if (action === 'route') goTo(slugs.indexOf('route'));
      return;
    }
    var shot = t.closest('.shot-btn');
    if (shot) {
      e.preventDefault();
      openLightbox(shot);
      return;
    }
    var modeBtn = t.closest('[data-mode-btn]');
    if (modeBtn) {
      var slide = modeBtn.closest('.slide');
      if (slide) setMode(slide, modeBtn.getAttribute('data-mode-btn'));
      return;
    }
  });

  btnNotes.addEventListener('click', toggleNotes);
  btnPrint.addEventListener('click', function () { window.print(); });
  document.getElementById('notesClose').addEventListener('click', function () { setNotes(false); });
  btnLightboxClose.addEventListener('click', closeLightbox);
  btnZoomIn.addEventListener('click', function () { setZoom(zoom + 0.5); });
  btnZoomOut.addEventListener('click', function () { setZoom(zoom - 0.5); });
  btnZoomReset.addEventListener('click', function () { setZoom(1); });
  lightbox.addEventListener('click', function (e) {
    if (e.target === lightbox || e.target === lightboxStage) closeLightbox();
  });
  lightboxImg.addEventListener('click', function () {
    setZoom(zoom >= 2 ? 1 : 2);
  });

  /* ---------- Keyboard ---------- */
  function isInteractive(el) {
    if (!el || !el.closest) return false;
    return !!el.closest('a, button, input, select, textarea, summary, video, [contenteditable="true"], [role="button"]');
  }

  document.addEventListener('keydown', function (e) {
    if (e.altKey || e.ctrlKey || e.metaKey) return;

    /* Lightbox captures the keyboard while open */
    if (!lightbox.hidden) {
      if (e.key === 'Escape') { e.preventDefault(); closeLightbox(); return; }
      if (e.key === '+' || e.key === '=') { e.preventDefault(); setZoom(zoom + 0.5); return; }
      if (e.key === '-' || e.key === '_') { e.preventDefault(); setZoom(zoom - 0.5); return; }
      if (e.key === '0') { e.preventDefault(); setZoom(1); return; }
      if (e.key === 'Tab') {
        var f = [btnZoomOut, btnZoomReset, btnZoomIn, btnLightboxClose];
        var idx = f.indexOf(document.activeElement);
        e.preventDefault();
        var next = e.shiftKey ? (idx <= 0 ? f.length - 1 : idx - 1) : (idx === -1 || idx === f.length - 1 ? 0 : idx + 1);
        f[next].focus();
        return;
      }
      return;
    }

    var target = e.target;
    var interactive = isInteractive(target);
    var isVideo = !!(target && target.closest && target.closest('video'));

    switch (e.key) {
      case 'ArrowRight':
      case 'PageDown':
        e.preventDefault();
        goTo(current + 1);
        break;
      case 'ArrowLeft':
      case 'PageUp':
        e.preventDefault();
        goTo(current - 1);
        break;
      case ' ':
      case 'Spacebar':
        if (interactive) return;
        e.preventDefault();
        goTo(current + 1);
        break;
      case 'Home':
        if (isVideo) return;
        e.preventDefault();
        goTo(0);
        break;
      case 'End':
        if (isVideo) return;
        e.preventDefault();
        goTo(slides.length - 1);
        break;
      case 'r':
      case 'R':
        if (interactive && target && target.tagName === 'INPUT') return;
        e.preventDefault();
        goTo(slugs.indexOf('route'));
        break;
      case 'p':
      case 'P':
        if (interactive && target && target.tagName === 'INPUT') return;
        e.preventDefault();
        toggleNotes();
        break;
      case 'Escape':
        if (notesPanel && !notesPanel.hidden) { e.preventDefault(); setNotes(false); }
        break;
      default:
        break;
    }
  });

  /* ---------- Initial state ---------- */
  slides.forEach(function (s) {
    s.setAttribute('aria-hidden', 'true');
    s.setAttribute('inert', '');
  });
  // Keep guided mode as the default on the Two modes slide (generator sets it, this is defensive)
  var modesSlide = slides[slugs.indexOf('modes')];
  if (modesSlide) setMode(modesSlide, modesSlide.getAttribute('data-current-mode') || 'guided');
  initVideo();

  var initial = indexFromLocation();
  if (initial < 0) {
    history.replaceState(null, '', '#/' + slugs[0]);
    initial = 0;
  } else {
    var canonical = '#/' + slugs[initial];
    if (location.hash !== canonical) history.replaceState(null, '', canonical);
  }
  // Mark initial slide without focus theft
  slides[initial].classList.add('active');
  slides[initial].removeAttribute('aria-hidden');
  slides[initial].removeAttribute('inert');
  current = initial;
  progressTop.style.width = (((initial + 1) / slides.length) * 100).toFixed(3) + '%';
  var initTitle = slides[initial].querySelector('.title');
  document.title = (initial + 1) + '/' + slides.length + ' · ' + (initTitle ? initTitle.textContent.replace(/\s+/g, ' ').trim() : 'CRUCIBLE guide') + ' · CRUCIBLE guide';
  if (live) live.textContent = 'Slide ' + (initial + 1) + ' of ' + slides.length + ': ' + (initTitle ? initTitle.textContent.replace(/\s+/g, ' ').trim() : '');
})();
