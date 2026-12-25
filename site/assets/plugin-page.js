/* Live-load the plugin owner's README (registry readme_url) and render it
   safely: raw HTML is escaped, only http(s) links/images survive. The static
   snapshot in the page stays if the fetch fails, so SEO/no-JS still work. */
(function () {
  var el = document.getElementById('plugin-readme');
  if (!el || !el.dataset.readmeUrl) return;
  var base = el.dataset.readmeUrl;
  function esc(s) { return s.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;'); }
  function resolve(u) { try { var x = new URL(u, base); return /^https?:$/.test(x.protocol) ? x.href : '#'; } catch (e) { return '#'; } }
  function inline(s) {
    s = esc(s); var codes = [];
    s = s.replace(/`([^`]+)`/g, function (m, c) { codes.push(c); return '\x00' + (codes.length - 1) + '\x00'; });
    s = s.replace(/!\[([^\]]*)\]\(([^)\s]+)\)/g, function (m, a, u) { return '<img src="' + esc(resolve(u)) + '" alt="' + a + '" loading="lazy">'; });
    s = s.replace(/\[([^\]]+)\]\(([^)\s]+)\)/g, function (m, t, u) { return '<a href="' + esc(resolve(u)) + '" rel="noopener">' + t + '</a>'; });
    s = s.replace(/\*\*([^*]+)\*\*/g, '<strong>$1</strong>').replace(/(^|[^*])\*([^*\n]+)\*/g, '$1<em>$2</em>');
    return s.replace(/\x00(\d+)\x00/g, function (m, i) { return '<code>' + codes[+i] + '</code>'; });
  }
  function render(md) {
    var lines = md.replace(/\r\n/g, '\n').split('\n'), out = [], para = [], i = 0;
    function flush() { if (para.length) { out.push('<p>' + inline(para.join(' ')) + '</p>'); para = []; } }
    while (i < lines.length) {
      var line = lines[i], m;
      if (line.indexOf('```') === 0) { flush(); var buf = []; i++; while (i < lines.length && lines[i].indexOf('```') !== 0) buf.push(lines[i++]); i++; out.push('<pre><code>' + esc(buf.join('\n')) + '</code></pre>'); continue; }
      if ((m = line.match(/^(#{1,6})\s+(.*)/))) { flush(); var l = Math.min(m[1].length + 1, 6); out.push('<h' + l + '>' + inline(m[2]) + '</h' + l + '>'); i++; continue; }
      if (/^\s*([-*_])(\s*\1){2,}\s*$/.test(line)) { flush(); out.push('<hr>'); i++; continue; }
      if (line.indexOf('|') > -1 && i + 1 < lines.length && /^\s*\|?[\s:|-]+\|?\s*$/.test(lines[i + 1])) {
        flush(); var cells = function (r) { return r.trim().replace(/^\||\|$/g, '').split('|').map(function (c) { return c.trim(); }); };
        var head = cells(line); i += 2; var rows = [];
        while (i < lines.length && lines[i].indexOf('|') > -1 && lines[i].trim()) rows.push(cells(lines[i++]));
        out.push('<div class="tblwrap"><table><tr>' + head.map(function (c) { return '<th>' + inline(c) + '</th>'; }).join('') + '</tr>' +
          rows.map(function (r) { return '<tr>' + r.map(function (c) { return '<td>' + inline(c) + '</td>'; }).join('') + '</tr>'; }).join('') + '</table></div>'); continue;
      }
      if (/^\s*[-*+]\s+/.test(line) || /^\s*\d+[.)]\s+/.test(line)) {
        flush(); var ordered = /^\s*\d+[.)]\s+/.test(line), pat = ordered ? /^\s*\d+[.)]\s+/ : /^\s*[-*+]\s+/, items = [];
        while (i < lines.length && pat.test(lines[i])) { items.push(lines[i].replace(pat, '')); i++; while (i < lines.length && /^(  |\t)/.test(lines[i]) && lines[i].trim()) items[items.length - 1] += ' ' + lines[i++].trim(); }
        out.push((ordered ? '<ol>' : '<ul>') + items.map(function (x) { return '<li>' + inline(x) + '</li>'; }).join('') + (ordered ? '</ol>' : '</ul>')); continue;
      }
      if (line.indexOf('>') === 0) { flush(); out.push('<blockquote>' + inline(line.replace(/^>\s?/, '')) + '</blockquote>'); i++; continue; }
      if (!line.trim()) { flush(); i++; continue; }
      para.push(line.trim()); i++;
    }
    flush(); return out.join('\n');
  }
  fetch(base, { cache: 'no-cache' }).then(function (r) { if (!r.ok) throw new Error(r.status); return r.text(); })
    .then(function (md) { if (md.trim()) el.innerHTML = render(md.slice(0, 512000)); })
    .catch(function () { /* keep indexed static snapshot */ });
})();
