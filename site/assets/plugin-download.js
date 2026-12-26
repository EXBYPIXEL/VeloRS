/* velors Plugin Store: direct download of a ready-to-install plugin package.
   The button carries the plugin's package file list; on click the files are
   fetched and packed into a .zip right here in the browser, so the visitor
   downloads the plugin itself instead of being sent to GitHub. */
(function () {
  'use strict';
  var CRC = null;
  function crc32(bytes) {
    if (!CRC) {
      CRC = new Int32Array(256);
      for (var n = 0; n < 256; n++) {
        var c = n;
        for (var k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
        CRC[n] = c;
      }
    }
    var crc = -1;
    for (var i = 0; i < bytes.length; i++) crc = (crc >>> 8) ^ CRC[(crc ^ bytes[i]) & 0xff];
    return (crc ^ -1) >>> 0;
  }
  function zipStore(files) {
    var enc = new TextEncoder(), chunks = [], central = [], offset = 0;
    files.forEach(function (f) {
      var name = enc.encode(f.path), data = f.data, crc = crc32(data);
      var head = new DataView(new ArrayBuffer(30));
      head.setUint32(0, 0x04034b50, true); head.setUint16(4, 20, true);
      head.setUint16(6, 0x0800, true); head.setUint16(8, 0, true);
      head.setUint32(14, crc, true);
      head.setUint32(18, data.length, true); head.setUint32(22, data.length, true);
      head.setUint16(26, name.length, true);
      chunks.push(new Uint8Array(head.buffer), name, data);
      var cen = new DataView(new ArrayBuffer(46));
      cen.setUint32(0, 0x02014b50, true); cen.setUint16(4, 20, true);
      cen.setUint16(6, 20, true); cen.setUint16(8, 0x0800, true);
      cen.setUint32(16, crc, true);
      cen.setUint32(20, data.length, true); cen.setUint32(24, data.length, true);
      cen.setUint16(28, name.length, true); cen.setUint32(42, offset, true);
      central.push(new Uint8Array(cen.buffer), name);
      offset += 30 + name.length + data.length;
    });
    var cenSize = central.reduce(function (s, c) { return s + c.length; }, 0);
    var end = new DataView(new ArrayBuffer(22));
    end.setUint32(0, 0x06054b50, true);
    end.setUint16(8, files.length, true); end.setUint16(10, files.length, true);
    end.setUint32(12, cenSize, true); end.setUint32(16, offset, true);
    return new Blob(chunks.concat(central, [new Uint8Array(end.buffer)]),
                    { type: 'application/zip' });
  }
  function installNote(p) {
    return p.name + ' ' + p.version + ' for velors\n\n' +
      'Install: unzip this package and copy the "' + p.folder + '" folder into ' +
      'your velors server\'s plugins/ directory, then start (or restart) the ' +
      'server. No compiling needed - the package is ready to run.\n';
  }
  document.querySelectorAll('[data-plugin-download]').forEach(function (btn) {
    btn.addEventListener('click', function (ev) {
      ev.preventDefault();
      if (btn.dataset.busy) return;
      var p;
      try { p = JSON.parse(btn.dataset.pluginDownload); } catch (e) { return; }
      var label = btn.textContent;
      btn.dataset.busy = '1'; btn.textContent = 'Preparing download…';
      var jobs = p.files.map(function (path) { return { path: path, optional: false }; })
        .concat((p.optional || []).map(function (path) {
          return { path: path, optional: true };
        }));
      Promise.all(jobs.map(function (job) {
        return fetch(p.base + job.path).then(function (r) {
          if (!r.ok) {
            /* Optional files (e.g. a platform binary not published yet)
               are skipped instead of failing the whole package. */
            if (job.optional) return null;
            throw new Error(job.path + ' ' + r.status);
          }
          return r.arrayBuffer();
        }).then(function (buf) {
          if (!buf) return null;
          /* Compiled binaries ship base64-encoded in the repo
             (libmultiworld.so.b64); decode them back to the real
             binary inside the package. */
          if (job.path.slice(-4) === '.b64') {
            var bin = atob(new TextDecoder().decode(buf)
              .replace(/\s+/g, ''));
            var data = new Uint8Array(bin.length);
            for (var i = 0; i < bin.length; i++) {
              data[i] = bin.charCodeAt(i);
            }
            return { path: p.folder + '/' + job.path.slice(0, -4),
                     data: data };
          }
          return { path: p.folder + '/' + job.path,
                   data: new Uint8Array(buf) };
        }).catch(function (e) { if (job.optional) return null; throw e; });
      })).then(function (files) {
        files = files.filter(Boolean);
        files.push({ path: p.folder + '/INSTALL.txt',
                     data: new TextEncoder().encode(installNote(p)) });
        var url = URL.createObjectURL(zipStore(files));
        var a = document.createElement('a');
        a.href = url; a.download = p.folder + '-' + p.version + '.zip';
        document.body.appendChild(a); a.click(); a.remove();
        setTimeout(function () { URL.revokeObjectURL(url); }, 4000);
        btn.textContent = 'Downloaded ✓';
      }).catch(function () {
        btn.textContent = 'Download failed — try again';
      }).then(function () {
        setTimeout(function () { btn.textContent = label; delete btn.dataset.busy; }, 3000);
      });
    });
  });
})();
