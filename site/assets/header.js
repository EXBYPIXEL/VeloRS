(function () {
  "use strict";
  var header = document.getElementById("siteHeader");
  if (!header) return;
  var shell = header.querySelector(".hdr-shell");
  var btn = header.querySelector(".hdr-menu-btn");
  var panel = header.querySelector(".hdr-panel");
  var icons = header.querySelectorAll(".hdr-cycle .ic");
  var reduced = window.matchMedia("(prefers-reduced-motion: reduce)");

  /* Real liquid glass: SDF bevel displacement map (edge refraction,
     clear centre), Chromium only; frosted fallback elsewhere.
     Applied only to the detached pill so scroll repaint stays cheap. */
  var canRefract = !!(window.CSS && CSS.supports &&
    CSS.supports("backdrop-filter", "url(#x)"));
  var lensSeq = 0, lensSvg = null, lensW = 0;
  function buildLens(w, h) {
    var scale = 0.5, cw = Math.max(2, Math.round(w * scale)),
        ch = Math.max(2, Math.round(h * scale));
    var cv = document.createElement("canvas");
    cv.width = cw; cv.height = ch;
    var ctx = cv.getContext("2d");
    var img = ctx.createImageData(cw, ch), d = img.data;
    var r = h / 2, half = Math.max(0, w / 2 - r), band = 16;
    for (var y = 0; y < ch; y++) {
      for (var x = 0; x < cw; x++) {
        var px = (x + 0.5) / scale - w / 2, py = (y + 0.5) / scale - h / 2;
        var cx = Math.max(-half, Math.min(half, px));
        var vx = px - cx, vy = py;
        var dist = Math.sqrt(vx * vx + vy * vy) || 0.0001;
        var inside = r - dist; /* px from the rim, inward */
        var t = Math.max(0, Math.min(1, 1 - inside / band));
        var s = t * t * (3 - 2 * t); /* smoothstep bevel profile */
        var i = (y * cw + x) * 4;
        d[i]     = 128 + (vx / dist) * s * 120;
        d[i + 1] = 128 + (vy / dist) * s * 120;
        d[i + 2] = 128;
        d[i + 3] = 255; /* alpha 0 would premultiply the map to zeros */
      }
    }
    ctx.putImageData(img, 0, 0);
    var id = "velors-liquid-" + (++lensSeq); /* fresh id: filters cache by id */
    var svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
    svg.setAttribute("width", "0"); svg.setAttribute("height", "0");
    svg.setAttribute("aria-hidden", "true");
    svg.style.position = "absolute";
    svg.innerHTML = '<filter id="' + id + '" filterUnits="userSpaceOnUse" ' +
      'color-interpolation-filters="sRGB" x="-32" y="-32" width="' + (w + 64) +
      '" height="' + (h + 64) + '">' +
      '<feImage href="' + cv.toDataURL() + '" result="map" x="0" y="0" width="' +
      w + '" height="' + h + '" preserveAspectRatio="none"/>' +
      '<feDisplacementMap in="SourceGraphic" in2="map" result="disp" scale="24" ' +
      'xChannelSelector="R" yChannelSelector="G"/>' +
      '<feMerge><feMergeNode in="disp"/></feMerge></filter>';
    document.body.appendChild(svg);
    if (lensSvg) lensSvg.remove();
    lensSvg = svg; lensW = w;
    return id;
  }
  function applyLens() {
    if (!canRefract || !shell || !header.classList.contains("is-scrolled") || header.classList.contains("is-open")) return;
    var w = Math.round(shell.offsetWidth), h = Math.round(shell.offsetHeight);
    if (!w || !h) return;
    var id = (Math.abs(w - lensW) > 2 || !lensSvg) ? buildLens(w, h)
      : lensSvg.querySelector("filter").id;
    var v = "url(#" + id + ") blur(3px) saturate(170%) brightness(1.08)";
    shell.style.backdropFilter = v;
    shell.style.webkitBackdropFilter = v;
  }
  function clearLens() {
    if (!shell) return;
    shell.style.backdropFilter = "";
    shell.style.webkitBackdropFilter = "";
  }
  var resizeTimer = null;
  window.addEventListener("resize", function () {
    clearTimeout(resizeTimer);
    resizeTimer = setTimeout(applyLens, 200);
  }, { passive: true });


  /* Threshold detach: header stays flush at top; once the user has
     scrolled a little (>72px) it peels off ONCE with a stretch
     animation into a floating pill, and reattaches near the top
     (<24px, hysteresis). No per-scroll style writes, so no lag. */
  var detached = false, animTimer = null, lensIdle = null;
  function setDetached(next) {
    if (next === detached) return;
    detached = next;
    header.classList.toggle("is-scrolled", detached);
    if (!reduced.matches) {
      var cls = detached ? "is-detaching" : "is-attaching";
      header.classList.remove("is-detaching", "is-attaching");
      void header.offsetWidth; /* restart animation */
      header.classList.add(cls);
      clearTimeout(animTimer);
      animTimer = setTimeout(function () {
        header.classList.remove(cls);
      }, detached ? 700 : 520);
    }
    clearTimeout(lensIdle);
    if (detached && !header.classList.contains("is-open")) {
      lensIdle = setTimeout(applyLens, 750); /* after peel settles */
    } else {
      clearLens();
    }
  }
  var ticking = false;
  function onScroll() {
    if (ticking) return;
    ticking = true;
    requestAnimationFrame(function () {
      ticking = false;
      var y = window.scrollY;
      if (!detached && y > 72) setDetached(true);
      else if (detached && y < 24) setDetached(false);
    });
  }
  window.addEventListener("scroll", onScroll, { passive: true });
  onScroll();

  /* Cycling icons on the menu button */
  var idx = 0, timer = null;
  function cycle() {
    if (!icons.length) return;
    icons[idx].classList.remove("is-on");
    idx = (idx + 1) % icons.length;
    icons[idx].classList.add("is-on");
  }
  function startCycle() {
    if (timer || reduced.matches || icons.length < 2) return;
    timer = setInterval(cycle, 1600);
  }
  function stopCycle() {
    if (timer) { clearInterval(timer); timer = null; }
  }
  if (icons.length) icons[0].classList.add("is-on");
  startCycle();
  document.addEventListener("visibilitychange", function () {
    if (document.hidden) stopCycle(); else startCycle();
  });
  if (reduced.addEventListener) reduced.addEventListener("change", function () {
    if (reduced.matches) stopCycle(); else startCycle();
  });

  /* Expand / collapse the section panel */
  function setOpen(open) {
    header.classList.toggle("is-open", open);
    if (btn) btn.setAttribute("aria-expanded", open ? "true" : "false");
    if (panel) panel.setAttribute("aria-hidden", open ? "false" : "true");
    if (open) { stopCycle(); clearLens(); } else { startCycle(); setTimeout(applyLens, 300); }
  }
  if (btn && panel) {
    btn.addEventListener("click", function () {
      setOpen(!header.classList.contains("is-open"));
    });
    panel.addEventListener("click", function (e) {
      if (e.target.closest("a")) setOpen(false);
    });
    document.addEventListener("click", function (e) {
      if (header.classList.contains("is-open") && !header.contains(e.target)) setOpen(false);
    });
    document.addEventListener("keydown", function (e) {
      if (e.key === "Escape" && header.classList.contains("is-open")) {
        setOpen(false);
        btn.focus();
      }
    });
  }
})();
