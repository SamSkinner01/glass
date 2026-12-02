// Glass docs site: theme toggle, mobile nav, copy buttons, search, table-of-contents tracking.
(function () {
  "use strict";
  var root = window.GLASS_ROOT || "";
  var docEl = document.documentElement;

  // Theme toggle (the initial theme is set inline in <head> to avoid a flash).
  document.querySelector(".theme-toggle").addEventListener("click", function () {
    var next = docEl.dataset.theme === "dark" ? "light" : "dark";
    docEl.dataset.theme = next;
    try { localStorage.setItem("glass-theme", next); } catch (e) { /* storage unavailable */ }
  });

  // Mobile navigation.
  document.querySelector(".menu-toggle").addEventListener("click", function () {
    document.body.classList.toggle("nav-open");
  });

  // Copy buttons on code blocks.
  document.querySelectorAll("pre > code").forEach(function (code) {
    var btn = document.createElement("button");
    btn.className = "copy";
    btn.type = "button";
    btn.textContent = "Copy";
    btn.addEventListener("click", function () {
      var text = code.innerText;
      function done() {
        btn.textContent = "Copied";
        setTimeout(function () { btn.textContent = "Copy"; }, 1200);
      }
      function fallback() {
        var area = document.createElement("textarea");
        area.value = text;
        document.body.appendChild(area);
        area.select();
        try { document.execCommand("copy"); done(); } catch (e) { /* ignore */ }
        document.body.removeChild(area);
      }
      if (navigator.clipboard && window.isSecureContext) {
        navigator.clipboard.writeText(text).then(done, fallback);
      } else {
        fallback();
      }
    });
    code.parentNode.appendChild(btn);
  });

  // Search over the prebuilt index in search-index.js.
  var input = document.querySelector(".search input");
  var box = document.querySelector(".search .results");
  var index = window.GLASS_SEARCH || [];
  var selected = -1;

  function esc(s) {
    return s.replace(/[&<>"]/g, function (c) {
      return { "&": "&amp;", "<": "&lt;", ">": "&gt;", "\"": "&quot;" }[c];
    });
  }

  function search(query) {
    var terms = query.toLowerCase().split(/\s+/).filter(Boolean);
    if (!terms.length) return [];
    var hits = [];
    index.forEach(function (entry) {
      var h = entry.h.toLowerCase(), t = entry.t.toLowerCase(), x = entry.x.toLowerCase();
      var score = 0;
      for (var i = 0; i < terms.length; i++) {
        var term = terms[i];
        var inH = h.indexOf(term) >= 0, inT = t.indexOf(term) >= 0, inX = x.indexOf(term) >= 0;
        if (!inH && !inT && !inX) return;
        score += (inH ? 10 : 0) + (inT ? 2 : 0) + (inX ? 1 : 0);
      }
      hits.push({ entry: entry, score: score });
    });
    hits.sort(function (a, b) { return b.score - a.score; });
    return hits.slice(0, 12);
  }

  function snippet(text, term) {
    var at = text.toLowerCase().indexOf(term);
    if (at < 0) at = 0;
    var start = Math.max(0, at - 50);
    var piece = text.slice(start, start + 160);
    var html = esc(piece);
    if (term) {
      var lower = piece.toLowerCase(), pos = lower.indexOf(term);
      if (pos >= 0) {
        html = esc(piece.slice(0, pos)) + "<mark>" + esc(piece.slice(pos, pos + term.length)) +
          "</mark>" + esc(piece.slice(pos + term.length));
      }
    }
    return (start > 0 ? "…" : "") + html + (text.length > start + 160 ? "…" : "");
  }

  function render() {
    var query = input.value.trim();
    if (!query) { box.hidden = true; return; }
    var hits = search(query);
    selected = hits.length ? 0 : -1;
    if (!hits.length) {
      box.innerHTML = '<div class="empty">No results for “' + esc(query) + '”</div>';
      box.hidden = false;
      return;
    }
    var first = query.toLowerCase().split(/\s+/)[0];
    box.innerHTML = hits.map(function (hit, i) {
      var e = hit.entry;
      var where = esc(e.t) + (e.h && e.h !== e.t ? " › " + esc(e.h) : "");
      return '<a class="result' + (i === 0 ? " selected" : "") + '" href="' + root + e.u + '">' +
        '<span class="where">' + where + "</span>" +
        '<span class="snippet">' + snippet(e.x, first) + "</span></a>";
    }).join("");
    box.hidden = false;
  }

  input.addEventListener("input", render);
  input.addEventListener("focus", function () { if (input.value.trim()) render(); });
  input.addEventListener("keydown", function (ev) {
    var items = box.querySelectorAll(".result");
    if (ev.key === "ArrowDown" || ev.key === "ArrowUp") {
      if (!items.length) return;
      ev.preventDefault();
      if (items[selected]) items[selected].classList.remove("selected");
      selected = (selected + (ev.key === "ArrowDown" ? 1 : -1) + items.length) % items.length;
      items[selected].classList.add("selected");
      items[selected].scrollIntoView({ block: "nearest" });
    } else if (ev.key === "Enter") {
      if (items[selected]) window.location.href = items[selected].getAttribute("href");
    } else if (ev.key === "Escape") {
      input.value = "";
      box.hidden = true;
      input.blur();
    }
  });
  document.addEventListener("keydown", function (ev) {
    if (ev.key === "/" && document.activeElement !== input) {
      ev.preventDefault();
      input.focus();
    }
  });
  document.addEventListener("click", function (ev) {
    if (!ev.target.closest(".search")) box.hidden = true;
    if (!ev.target.closest(".sidebar") && !ev.target.closest(".menu-toggle")) {
      document.body.classList.remove("nav-open");
    }
  });

  // Highlight the current section in "On this page".
  var tocLinks = Array.prototype.slice.call(document.querySelectorAll(".toc a"));
  var headings = Array.prototype.slice.call(document.querySelectorAll("article h2[id], article h3[id]"));
  if (tocLinks.length && headings.length) {
    var byId = {};
    tocLinks.forEach(function (a) { byId[a.getAttribute("href").slice(1)] = a; });
    var update = function () {
      var current = headings[0].id;
      var limit = window.innerHeight * 0.3;
      for (var i = 0; i < headings.length; i++) {
        if (headings[i].getBoundingClientRect().top <= limit) current = headings[i].id;
        else break;
      }
      tocLinks.forEach(function (a) { a.classList.remove("active"); });
      if (byId[current]) byId[current].classList.add("active");
    };
    window.addEventListener("scroll", update, { passive: true });
    update();
  }
})();
