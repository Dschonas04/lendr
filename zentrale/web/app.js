// Spreadr-Zentrale: holt alle drei Sekunden die Lage und zeichnet die aktuelle Seite.
(function () {
  "use strict";
  var lage = null, seite = "verbund", offen = {};

  function esc(s) {
    return String(s == null ? "" : s).replace(/[&<>"']/g, function (c) {
      return { "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c];
    });
  }
  function gb(mib) { return (mib / 1024).toFixed(1).replace(".", ",") + " GB"; }
  function gbBytes(b) { return (b / 1073741824).toFixed(1).replace(".", ",") + " GB"; }
  function el(id) { return document.getElementById(id); }

  function melden(text, gut) {
    var m = el("meldung");
    m.textContent = text;
    m.className = gut ? "hinweis gut" : "fehler schlecht";
    m.hidden = false;
    clearTimeout(melden.t);
    melden.t = setTimeout(function () { m.hidden = true; }, gut ? 3500 : 9000);
  }

  function api(methode, pfad, daten) {
    var o = { method: methode, headers: { "X-Zentrale": "1" } };
    if (daten !== undefined) { o.headers["Content-Type"] = "application/json"; o.body = JSON.stringify(daten); }
    return fetch(pfad, o).then(function (a) {
      if (a.status === 401) { location.href = "/sso/seite?ziel=/"; throw new Error("Bitte anmelden"); }
      return a.json().then(function (j) {
        if (!a.ok) throw new Error(j.fehler || ("Fehler " + a.status));
        return j;
      });
    });
  }

  function aktion(methode, pfad, daten, gutText, knopf) {
    if (knopf) knopf.disabled = true;
    return api(methode, pfad, daten).then(function (j) {
      lage = j; zeichnen(true);
      if (gutText) melden(gutText, true);
    }).catch(function (e) { melden(e.message, false); })
      .finally(function () { if (knopf) knopf.disabled = false; });
  }

  // ---- Bausteine ----
  function phase(z, fehlerText) {
    if (!z) return '<span class="pille schlecht"><span class="punkt schlecht"></span>' + esc(fehlerText || "nicht erreichbar") + "</span>";
    var m = { laeuft: ["gut", "freigegeben"], vorbereitung: ["warn", z.schritt || "bereitet vor"], aus: ["", "nicht freigegeben"], fehler: ["schlecht", "Fehler"] }[z.phase] || ["", z.phase];
    return '<span class="pille ' + m[0] + '"><span class="punkt ' + m[0] + '"></span>' + esc(m[1]) + "</span>";
  }

  function gpuListe(liste) {
    if (!liste || !liste.length) return '<div class="muted klein">Grafikkarten erscheinen nach dem ersten Freigeben.</div>';
    return liste.map(function (g) {
      var name = g.beschreibung.replace(/\s*\(.*\)$/, "");
      return '<div class="gpu">' + esc(name) + ' <span class="muted">' + esc(g.name) +
        (g.gesamt_mib ? " · " + gb(g.gesamt_mib) + (g.frei_mib != null ? ", frei " + gb(g.frei_mib) : "") : "") + "</span></div>";
    }).join("");
  }

  // Auslastung eines Rechners als kleine Balken.
  function auslastung(a) {
    if (!a) return "";
    function zeile(titel, anteil, text) {
      var p = Math.max(0, Math.min(100, Math.round(anteil * 100)));
      var k = p > 90 ? "s3" : p > 70 ? "s4" : "s0";
      return '<div class="last"><span class="klein">' + esc(titel) + '</span><span class="muted klein">' + esc(text) + '</span></div><div class="balken"><span class="' + k + '" style="width:' + p + '%"></span></div>';
    }
    var h = '<div class="auslastung">';
    (a.grafik || []).forEach(function (g) {
      h += zeile(g.name.replace(/^(NVIDIA )?GeForce /, ""), g.belegt_mib / Math.max(1, g.gesamt_mib), gb(g.belegt_mib) + " / " + gb(g.gesamt_mib) + (g.last != null ? " · " + g.last + " %" : ""));
    });
    h += zeile("Arbeitsspeicher", a.ram_belegt_mib / Math.max(1, a.ram_gesamt_mib), gb(a.ram_belegt_mib) + " / " + gb(a.ram_gesamt_mib));
    h += zeile("Prozessor", a.cpu / 100, Math.round(a.cpu) + " %");
    return h + "</div>";
  }

  // Grafikspeicher im Verbund: Server-Karten und Rechner, die gerade mitmachen.
  function speicherTeile() {
    var teile = [], geplant = lage.geplant || [];
    ((lage.server && lage.server.grafik) || []).forEach(function (g) {
      teile.push({ name: g.beschreibung.replace("NVIDIA GeForce ", ""), mib: g.gesamt_mib, wo: "Server" });
    });
    (lage.geraete || []).forEach(function (g) {
      var z = g.zustand;
      if (!z || !z.geraete) return;
      var dabei = geplant.some(function (a) { return a.indexOf(g.adresse + ":") === 0; });
      if (!dabei) return;
      z.geraete.forEach(function (x) {
        teile.push({ name: x.beschreibung.replace(/\s*\(.*\)$/, "").replace("NVIDIA GeForce ", ""), mib: x.frei_mib || x.gesamt_mib || 0, wo: kurzName(g.name) });
      });
    });
    return teile;
  }

  function speicherBalken(teile, bedarfMib) {
    var summe = teile.reduce(function (s, t) { return s + t.mib; }, 0);
    var skala = Math.max(summe, bedarfMib || 0) || 1;
    var html = '<div class="balken" title="' + gb(summe) + '">' + teile.map(function (t, i) {
      return '<span class="s' + (i % 5) + '" style="width:' + (100 * t.mib / skala) + '%"></span>';
    }).join("") + "</div>";
    html += '<div class="legende">' + teile.map(function (t, i) {
      return '<span><i class="s' + (i % 5) + '" style="background:' + farbe(i) + '"></i>' + esc(t.name) + " (" + esc(t.wo) + ") " + gb(t.mib) + "</span>";
    }).join("") + "</div>";
    return html;
  }
  function farbe(i) {
    return ["var(--akzent)", "color-mix(in srgb, var(--akzent) 60%, var(--gut))", "var(--gut)", "var(--warn)", "var(--info)"][i % 5];
  }

  // ---- Seiten ----
  function kurzName(n) { return String(n || "").replace(/\.(fritz\.box|local|lan|home)$/i, ""); }
  function dauer(sek) {
    if (!sek) return "nie";
    return sek % 60 === 0 ? (sek / 60) + " min" : sek + " s";
  }
  // Status eines Server-Modells als Pille.
  function modellStatus(st) {
    var m = {
      loaded: ["gut", "geladen", "belegt gerade Grafikspeicher"],
      loading: ["warn", "lädt …", "wird gerade geladen"],
      sleeping: ["info", "schläft", "Grafikspeicher frei, wacht bei der nächsten Anfrage auf"],
      unloaded: ["", "aus", "lädt bei der nächsten Anfrage"]
    }[st] || ["", st || "?", ""];
    return '<span class="pille ' + m[0] + '" title="' + esc(m[2]) + '">' + (m[0] ? '<span class="punkt ' + m[0] + '"></span>' : "") + esc(m[1]) + "</span>";
  }
  function serverModelle() { return ((lage.server || {}).modelle || []); }
  function ruheZeit() {
    var r = serverModelle().map(function (m) { return m.ruhe || 0; }).filter(Boolean);
    return r.length ? Math.max.apply(null, r) : 0;
  }
  function dateiGroesse(pfad) {
    var d = ((lage.server || {}).dateien || []).filter(function (x) { return x.pfad === pfad; })[0];
    return d ? d.bytes : 0;
  }
  function entladenKnopf(m) {
    return m.status === "loaded" || m.status === "sleeping"
      ? '<button class="klein" data-entladen="' + esc(m.id) + '" title="Sofort aus dem Speicher nehmen">Entladen</button>' : "";
  }

  function seiteVerbund() {
    var s = lage.server || {}, geraete = lage.geraete || [];
    var frei = geraete.filter(function (g) { return g.zustand && g.zustand.phase === "laeuft"; }).length;
    var teile = speicherTeile();
    var summe = teile.reduce(function (a, t) { return a + t.mib; }, 0);
    var aktiv = serverModelle().filter(function (m) { return m.status !== "unloaded"; });
    var geladen = aktiv.filter(function (m) { return m.status === "loaded"; });
    var gleich = JSON.stringify(lage.geplant || []) === JSON.stringify(lage.angewendet || []);
    var ruhe = ruheZeit();

    var h = '<div class="leiste"><h1>Übersicht</h1></div>';
    if ((lage.anfragen || []).length) h += '<div class="hinweis">' + lage.anfragen.length + ' Rechner möchte' + (lage.anfragen.length > 1 ? "n" : "") + ' sich koppeln. <a href="#rechner">Zu den Rechnern</a></div>';
    if (!s.erreichbar) h += '<div class="fehler">llama-server ist nicht erreichbar.</div>';
    if (!gleich && !lage.automatisch) h += '<div class="hinweis">Die Rechner haben sich geändert. <button class="klein primaer" id="anwenden">Jetzt übernehmen</button> <span class="muted klein">llama-server startet dafür kurz neu.</span></div>';

    h += '<div class="zahlen">' +
      '<div class="zahl"><strong>' + geladen.length + '</strong><span>Modell' + (geladen.length === 1 ? "" : "e") + " geladen" + (aktiv.length > geladen.length ? ", " + (aktiv.length - geladen.length) + " schläft" + (aktiv.length - geladen.length > 1 ? "en" : "") : "") + "</span></div>" +
      '<div class="zahl"><strong>' + gb(summe) + "</strong><span>Grafikspeicher im Verbund</span></div>" +
      '<div class="zahl"><strong>' + frei + " / " + geraete.length + "</strong><span>Rechner freigegeben</span></div>" +
      '<div class="zahl"><strong>' + dauer(ruhe) + "</strong><span>bis ein Modell schläft</span></div>" +
      "</div>";

    h += '<div class="abschnitt-kopf"><h2>Gerade aktiv</h2><a class="klein" href="#modelle">Alle Modelle</a></div>';
    if (!aktiv.length) {
      h += '<div class="karte leise"><span class="muted">Kein Modell im Speicher. Die nächste Anfrage lädt das gewünschte Modell von selbst.</span></div>';
    } else {
      h += '<div class="liste">' + aktiv.map(function (m) {
        return '<div class="listenzeile"><div class="haupt"><strong>' + esc(m.id) + '</strong><span class="muted klein">' +
          (m.verbund ? "Verbund" : "Server") + (m.kontext ? " · " + m.kontext.toLocaleString("de-DE") + " Token" : "") + "</span></div>" +
          modellStatus(m.status) + entladenKnopf(m) + "</div>";
      }).join("") + "</div>";
      if (ruhe) h += '<p class="muted klein">Nach ' + dauer(ruhe) + " ohne Anfrage gibt ein Modell den Grafikspeicher von selbst frei.</p>";
    }

    h += '<div class="abschnitt-kopf"><h2>Grafikspeicher</h2></div><div class="karte">' + speicherBalken(teile) +
      '<p class="muted klein">Bei den Rechnern zählt der gerade freie Speicher. Verbund-Modelle verteilen ihre Schichten danach.</p></div>';

    h += '<div class="abschnitt-kopf"><h2>Rechner</h2><a class="klein" href="#rechner">Verwalten</a></div>';
    if (!geraete.length) {
      h += '<div class="karte leise"><span class="muted">Noch kein Rechner gekoppelt.</span> <a href="#rechner">Spreadr herunterladen</a></div>';
    } else {
      h += '<div class="liste">' + geraete.map(function (g) {
        var z = g.zustand, a = z && z.auslastung, gr = a && a.grafik && a.grafik[0];
        var mini = gr ? '<div class="mini"><div class="balken"><span class="s0" style="width:' + Math.round(100 * gr.belegt_mib / Math.max(1, gr.gesamt_mib)) + '%"></span></div><span class="muted klein">' + gb(gr.belegt_mib) + " / " + gb(gr.gesamt_mib) + "</span></div>" : "";
        return '<div class="listenzeile"><div class="haupt"><strong>' + esc(kurzName(g.name)) + '</strong><span class="muted klein">' +
          esc(gr ? gr.name.replace(/^NVIDIA /, "") : (z && z.geraete && z.geraete[0] ? z.geraete[0].beschreibung : g.adresse)) + (g.im_verbund ? " · im Verbund" : "") + "</span></div>" + mini + phase(z, g.fehler) + "</div>";
      }).join("") + "</div>";
    }

    h += '<details class="karte technik" id="d-technik"' + (offen["d-technik"] ? " open" : "") + '><summary><strong>Technik</strong> <span class="muted klein">llama-server ' + esc(s.build || "?") + "</span></summary>" +
      '<div class="knoepfe" style="margin:12px 0"><label class="schalter"><input type="checkbox" id="automatisch"' + (lage.automatisch ? " checked" : "") + "> Rechner automatisch übernehmen</label>" +
      (gleich ? "" : '<button class="klein primaer" id="anwenden">Jetzt übernehmen</button>') + "</div>" +
      '<label>Verbund-Modelle laufen mit</label><div class="code-zeile">' + ((lage.angewendet || []).length ? "--rpc " + esc(lage.angewendet.join(",")) : "nur den Server-Grafikkarten") + "</div>" +
      (gleich ? "" : '<label>Bereit</label><div class="code-zeile">' + ((lage.geplant || []).length ? "--rpc " + esc(lage.geplant.join(",")) : "nur den Server-Grafikkarten") + "</div>" +
        '<p class="muted klein">' + (lage.automatisch ? "Wird übernommen, wenn das 20 Sekunden so bleibt." : "Mit „Jetzt übernehmen“ startet llama-server neu.") + "</p>") +
      '<p class="muted klein">Build ' + esc(s.build || "?") + ", RPC-Protokoll " + esc(s.rpc_protokoll || "?") + ". Die übrigen Modelle des Servers laufen nur auf seinen eigenen Karten.</p></details>";
    return h;
  }

  // Eine Tabelle für alle Modelle: Server und Verbund, mit Status und Aktionen.
  function modellTabelle() {
    var verbund = {};
    (lage.modelle || []).forEach(function (m) { verbund[m.name] = m; });
    var summe = speicherTeile().reduce(function (a, t) { return a + t.mib; }, 0);
    var reihen = serverModelle().slice();
    // Verbund-Modelle, die der Server noch nicht kennt (vor dem Neustart).
    (lage.modelle || []).forEach(function (m) { if (!reihen.some(function (r) { return r.id === m.name; })) reihen.push({ id: m.name, status: "neu", verbund: true, datei: m.datei, kontext: m.kontext }); });
    var rang = { loaded: 0, loading: 1, sleeping: 2, neu: 3, unloaded: 4 };
    reihen.sort(function (a, b) { return (rang[a.status] - rang[b.status]) || a.id.localeCompare(b.id); });
    var zeilen = reihen.map(function (m) {
      var v = verbund[m.id], datei = (v && v.datei) || m.datei || "";
      var bytes = dateiGroesse(datei);
      var passt = v && bytes && summe ? (bytes / 1048576 * 1.15 < summe ? "" : ' <span class="pille warn">knapp</span>') : "";
      var ex = v ? Object.keys(v.extra || {}).map(function (k) { return k + " = " + v.extra[k]; }) : [];
      var st = m.status === "neu" ? '<span class="pille warn">nach Neustart</span>' : modellStatus(m.status);
      return "<tr><td><strong>" + esc(m.id) + '</strong><div class="muted klein">' + esc(datei.split("/").pop()) + "</div>" +
        (ex.length ? '<div class="muted klein"><code>' + ex.map(esc).join("<br>") + "</code></div>" : "") + "</td>" +
        "<td>" + (v ? '<span class="pille akzent">Verbund</span>' : '<span class="muted">Server</span>') + "</td>" +
        '<td class="zahlspalte">' + (bytes ? gbBytes(bytes) : "") + passt + "</td>" +
        '<td class="zahlspalte">' + ((v && v.kontext) || m.kontext ? ((v && v.kontext) || m.kontext).toLocaleString("de-DE") : "") + "</td>" +
        "<td>" + st + '</td><td class="aktionen">' + entladenKnopf(m) +
        (v ? '<button class="klein gefahr" data-modell-weg="' + esc(m.id) + '" title="Aus dem Verbund nehmen, die Datei bleibt">Aus dem Verbund</button>' : "") + "</td></tr>";
    }).join("");
    return '<div class="tabellenrahmen"><table><tr><th>Modell</th><th>Läuft auf</th><th class="zahlspalte">Größe</th><th class="zahlspalte">Kontext</th><th>Status</th><th></th></tr>' + zeilen + "</table></div>";
  }

  function anfragenKarten() {
    var a = lage.anfragen || [];
    if (!a.length) return "";
    return "<h2>Möchten sich koppeln</h2><div class=\"raster\">" + a.map(function (x) {
      return '<div class="karte rechner"><div class="kopf"><span class="punkt warn"></span><h3>' + esc(x.name) + "</h3></div>" +
        '<div class="muted klein">' + esc(x.adresse) + " · Spreadr " + esc(x.version || "?") + "</div>" +
        '<div><span class="muted klein">Code</span><div class="kopplungscode">' + esc(x.code) + "</div></div>" +
        '<p class="muted klein">Nur bestätigen, wenn Spreadr auf dem Rechner denselben Code zeigt.</p>' +
        '<div class="knoepfe"><button class="primaer klein" data-anfrage="' + esc(x.id) + '" data-ok="true">Bestätigen</button>' +
        '<button class="klein gefahr" data-anfrage="' + esc(x.id) + '" data-ok="false">Ablehnen</button></div></div>';
    }).join("") + "</div>";
  }

  function datum(t) {
    if (!t || t.indexOf("0001-") === 0) return "";
    var d = new Date(t);
    return d.toLocaleDateString("de-DE") + " " + d.toLocaleTimeString("de-DE", { hour: "2-digit", minute: "2-digit" });
  }

  function agentenKarte() {
    var z = lage.zentrale;
    if (!z) return "";
    var knoepfe = (z.dateien || []).map(function (d) {
      if (d.stand === "bereit") return '<a class="knopf primaer klein" href="/herunterladen/' + esc(d.system) + '">' + esc(d.titel) + "</a>";
      return '<span class="knopf klein" title="' + esc(d.stand) + '" style="opacity:.55">' + esc(d.titel) + " (" + esc(d.stand) + ")</span>";
    }).join(" ");
    var tls = z.tls && z.tls.aktiv
      ? "HTTPS mit X25519MLKEM768" + (z.tls.nur_pq ? " (nur PQ)" : "") + ", Zertifikat SHA-256 " + esc(z.tls.fingerabdruck.slice(0, 16)) + "…" + (z.tls.eigenes ? "" : " (selbst erzeugt)")
      : "HTTPS über den Proxy davor";
    var h = '<details class="karte" id="d-agenten"' + ((offen["d-agenten"] || !(lage.geraete || []).length) ? " open" : "") + "><summary><strong>Spreadr herunterladen</strong> <span class='muted klein'>Windows, macOS, Linux</span></summary>" +
      '<p class="muted klein">Jeder Download enthält eine eigene Einladung (7 Tage, ein Rechner). Spreadr installieren und starten genügt: es findet diese Zentrale, beide weisen sich gegenseitig nach und der Rechner erscheint unten. Unter macOS die Datei Spreadr-Einladung.spreadr neben Spreadr.app lassen oder ins Spreadr-Fenster ziehen.</p>' +
      '<div class="knoepfe" style="flex-wrap:wrap">' + knoepfe + "</div>" +
      '<p class="muted klein">Identität der Zentrale: ML-DSA-65, Fingerabdruck <code>' + esc((z.fingerabdruck || "").slice(0, 16)) + "</code> · Beitritt mit X25519 + ML-KEM-768 · " + tls + "</p>";
    var e = (z.einladungen || []).slice(0, 8);
    if (e.length) {
      h += "<table><tr><th>Einladung</th><th>System</th><th>Erstellt</th><th>Status</th><th></th></tr>" + e.map(function (x) {
        var st = x.status === "benutzt" ? '<span class="pille gut">benutzt von ' + esc(x.rechner) + "</span>"
          : x.status === "offen" ? '<span class="pille info">offen bis ' + esc(datum(x.bis)) + "</span>"
          : '<span class="pille">' + esc(x.status) + "</span>";
        return "<tr><td><code>" + esc(x.id.slice(0, 8)) + "</code></td><td>" + esc(x.system) + "</td><td>" + esc(datum(x.erstellt)) + (x.von ? " · " + esc(x.von) : "") + "</td><td>" + st + "</td><td>" +
          (x.status === "offen" ? '<button class="klein gefahr" data-widerrufen="' + esc(x.id) + '">Widerrufen</button>' : "") + "</td></tr>";
      }).join("") + "</table>";
    }
    return h + "</details>";
  }

  function seiteRechner() {
    var h = '<div class="leiste"><h1>Rechner</h1></div>' + anfragenKarten();
    var geraete = lage.geraete || [];
    if (!geraete.length) {
      h += '<div class="leer"><strong>Noch kein Rechner gekoppelt</strong>Unten Spreadr herunterladen und auf dem Rechner starten, er meldet sich dann von selbst. Oder in Spreadr unter „Server“ diese Zentrale wählen und hier den Code bestätigen.</div>';
    } else {
      h += '<div class="raster breit">' + geraete.map(rechnerKarte).join("") + "</div>";
    }
    var gefunden = lage.gefunden || [];
    if (gefunden.length) {
      h += "<h2>Im Netz gefunden</h2><div class=\"raster\">" + gefunden.map(function (f, i) {
        return '<div class="karte rechner"><div class="kopf"><span class="punkt warn"></span><h3>' + esc(kurzName(f.name)) + "</h3></div>" +
          '<div class="muted klein">' + esc(f.adresse) + " · Spreadr " + esc(f.version || "?") + "</div>" +
          '<label for="fs' + i + '">Schlüssel aus Spreadr (Einstellungen, Fernverwaltung)</label><input id="fs' + i + '" type="password" autocomplete="off">' +
          '<div class="knoepfe"><button class="primaer klein" data-koppeln="' + i + '">Koppeln</button></div></div>';
      }).join("") + "</div>";
    }
    h += '<div class="abschnitt-kopf"><h2>Weitere Rechner</h2></div>' + agentenKarte();
    h += '<details class="karte" style="margin-top:10px" id="d-hand"' + (offen["d-hand"] ? " open" : "") + '><summary><strong>Von Hand koppeln</strong></summary>' +
      '<div class="feld-reihe"><div><label for="h-adresse">Adresse</label><input id="h-adresse" placeholder="10.0.0.7"></div>' +
      '<div><label for="h-port">Port der Fernverwaltung</label><input id="h-port" type="number" value="50053"></div>' +
      '<div><label for="h-name">Name (optional)</label><input id="h-name"></div></div>' +
      '<label for="h-schluessel">Schlüssel</label><input id="h-schluessel" type="password" autocomplete="off">' +
      '<p><button class="primaer" id="h-koppeln">Koppeln</button></p></details>';
    return h;
  }

  function rechnerKarte(g) {
    var z = g.zustand, s = lage.server || {};
    var an = z && z.phase === "laeuft";
    var warn = "";
    if (z && s.rpc_protokoll && z.rpc_protokoll && z.rpc_protokoll.replace(/^v/, "").split(".")[0] !== s.rpc_protokoll.replace(/^v/, "").split(".")[0]) {
      warn = '<div class="fehler klein">RPC-Protokoll ' + esc(z.rpc_protokoll) + " passt nicht zum Server (" + esc(s.rpc_protokoll) + "). Build auf " + esc(s.build || "die des Servers") + " stellen.</div>";
    } else if (z && z.phase === "fehler") {
      warn = '<div class="fehler klein">' + esc(z.fehler) + "</div>";
    }
    var e = (z && z.einstellungen) || {};
    var varianten = [["Automatisch", "Automatisch"], ["Cuda13", "NVIDIA CUDA 13"], ["Cuda12", "NVIDIA CUDA 12"], ["Vulkan", "Vulkan"], ["Cpu", "Nur Prozessor"], ["Metal", "Apple Metal"]]
      .filter(function (v) { return !z || (z.system === "macos" ? ["Automatisch", "Metal"] : ["Automatisch", "Cuda13", "Cuda12", "Vulkan", "Cpu"]).indexOf(v[0]) >= 0; });
    var did = "d-" + g.id;
    return '<div class="karte rechner"><div class="kopf"><h3 title="' + esc(g.name) + '">' + esc(kurzName(g.name)) + "</h3>" + phase(z, g.fehler) + "</div>" +
      '<div class="muted klein">' + esc(g.adresse) + (z ? " · " + esc({ windows: "Windows", macos: "macOS", linux: "Linux" }[z.system] || z.system) + " · Spreadr " + esc(z.lendr) + (z.build ? " · " + esc(z.build) : "") : "") + "</div>" +
      (z ? (z.auslastung ? auslastung(z.auslastung) : gpuListe(z.geraete)) : "") + warn +
      (z && z.verbunden && z.verbunden.length ? '<div class="klein"><span class="punkt gut"></span>' + z.verbunden.length + " Verbindung" + (z.verbunden.length > 1 ? "en" : "") + " aktiv</div>" : "") +
      '<label class="schalter"><input type="checkbox" data-verbund="' + g.id + '"' + (g.im_verbund ? " checked" : "") + "> im Verbund, wenn freigegeben</label>" +
      '<div class="knoepfe">' + (z ? '<button class="klein' + (an ? "" : " primaer") + '" data-freigabe="' + g.id + '" data-an="' + (!an) + '">' + (an ? "Freigabe beenden" : "Freigeben") + "</button>" : "") +
      '<button class="klein gefahr" data-entkoppeln="' + g.id + '">Entfernen</button></div>' +
      (z ? '<details class="einstellen" id="' + did + '"' + (offen[did] ? " open" : "") + "><summary>Einstellungen</summary>" +
        '<div class="feld-reihe"><div><label>Build</label><input data-feld="build" value="' + esc(e.build) + '" placeholder="neueste"></div>' +
        '<div><label>Fassung</label><select data-feld="variante">' + varianten.map(function (v) { return '<option value="' + v[0] + '"' + (e.variante === v[0] ? " selected" : "") + ">" + v[1] + "</option>"; }).join("") + "</select></div></div>" +
        '<label>Nur diese Geräte (leer = alle)</label><input data-feld="geraete" value="' + esc(e.geraete) + '" placeholder="z. B. CUDA0">' +
        '<label class="schalter" style="margin-top:10px"><input type="checkbox" data-feld="wach_halten"' + (e.wach_halten ? " checked" : "") + "> Rechner wach halten</label>" +
        '<p class="knoepfe"><button class="klein primaer" data-speichern="' + g.id + '">Speichern</button>' +
        (s.build && e.build !== s.build ? '<button class="klein" data-build-server="' + g.id + '">Build des Servers (' + esc(s.build) + ")</button>" : "") + "</p></details>" : "") +
      "</div>";
  }

  function seiteModelle() {
    var s = lage.server || {}, l = lage.laden || {};
    var ruhe = ruheZeit();
    var h = '<div class="leiste"><h1>Modelle</h1></div>';
    h += '<p class="muted">Aufruf über <code>https://10.0.2.16:11434/v1</code> mit dem Namen als <code>model</code>. ' +
      "Ein Modell lädt bei der ersten Anfrage" + (ruhe ? " und schläft nach " + dauer(ruhe) + " ohne Anfrage wieder ein" : "") + ".</p>";
    h += modellTabelle();

    var dateien = (s.dateien || []).filter(function (d) { return !(lage.modelle || []).some(function (m) { return m.datei === d.pfad; }); });
    h += '<div class="abschnitt-kopf"><h2>Hinzufügen</h2></div>';
    h += '<details class="karte" id="d-verbund"' + (offen["d-verbund"] ? " open" : "") + '><summary><strong>In den Verbund nehmen</strong> <span class="muted klein">läuft dann auch über die Spreadr-Rechner</span></summary>';
    if (!dateien.length) {
      h += '<p class="muted">Keine weitere GGUF-Datei im Modellordner. Unten eine laden.</p>';
    } else {
      h += '<div class="feld-reihe"><div><label for="m-datei">Datei</label><select id="m-datei">' + dateien.map(function (d) {
        return '<option value="' + esc(d.pfad) + '" data-name="' + esc(d.name.toLowerCase().replace(/[^a-z0-9._-]/g, "-")) + '">' + esc(d.name) + " (" + gbBytes(d.bytes) + ")</option>";
      }).join("") + "</select></div>" +
        '<div><label for="m-name">Name</label><input id="m-name" placeholder="aus der Datei"></div>' +
        '<div><label for="m-kontext">Kontext (Token)</label><input id="m-kontext" type="number" value="32768" step="1024"></div></div>' +
        '<label for="m-extra">Weitere llama-server-Einstellungen (optional, je Zeile <code>schlüssel = wert</code>)</label><textarea id="m-extra" rows="2" placeholder="temp = 0.7"></textarea>' +
        '<p><button class="primaer" id="m-dazu">In den Verbund</button> <span class="muted klein">llama-server startet dafür kurz neu.</span></p>';
    }
    h += "</details>";

    h += '<details class="karte" style="margin-top:10px" id="d-laden"' + (offen["d-laden"] || l.laeuft ? " open" : "") + '><summary><strong>Modell herunterladen</strong> <span class="muted klein">' +
      (l.laeuft ? "läuft: " + esc(l.datei) : "frei auf der Platte: " + gbBytes(s.frei_platte || 0)) + "</span></summary>";
    if (l.laeuft) {
      var p = l.gesamt ? 100 * l.fertig / l.gesamt : 0;
      var rest = l.tempo && l.gesamt ? Math.round((l.gesamt - l.fertig) / l.tempo / 60) : null;
      h += "<div><strong>" + esc(l.datei) + "</strong>" + (l.teile > 1 ? ' <span class="muted klein">Teil ' + (l.teil + " von " + l.teile) + "</span>" : "") + '</div><div class="balken"><span class="s0" style="width:' + p + '%"></span></div>' +
        '<div class="muted klein">' + gbBytes(l.fertig) + (l.gesamt ? " von " + gbBytes(l.gesamt) : "") + (l.tempo ? " · " + (l.tempo / 1048576).toFixed(0) + " MB/s" : "") + (rest != null ? " · noch etwa " + rest + " min" : "") + "</div>" +
        '<p><button class="klein gefahr" id="l-abbrechen">Abbrechen</button></p>';
    } else {
      if (l.fehler) h += '<div class="fehler">' + esc(l.datei) + ": " + esc(l.fehler) + "</div>";
      else if (l.datei) h += '<div class="hinweis">' + esc(l.datei) + " ist da.</div>";
      h += '<label for="l-adresse">Adresse einer GGUF-Datei (Hugging Face; bei geteilten Modellen die erste Datei, die übrigen kommen mit)</label>' +
        '<input id="l-adresse" type="url" placeholder="https://huggingface.co/…/resolve/main/modell-Q4_K_M.gguf">' +
        '<p><button class="primaer" id="l-start">Herunterladen</button></p>';
    }
    h += "</details>";
    return h;
  }

  function seiteProtokoll() {
    return '<div class="leiste"><h1>Protokoll</h1></div><div class="karte"><pre class="protokoll">' +
      esc((lage.meldungen || []).join("\n") || "Noch nichts passiert.") + "</pre></div>";
  }

  // ---- Zeichnen ----
  function zeichnen(erzwingen) {
    if (!lage) return;
    var a = document.activeElement;
    // Nicht mitten ins Tippen hinein neu zeichnen.
    if (!erzwingen && a && el("seite").contains(a) && /INPUT|SELECT|TEXTAREA/.test(a.tagName)) return;
    document.querySelectorAll("#seite details[id]").forEach(function (d) { offen[d.id] = d.open; });
    var f = { verbund: seiteVerbund, rechner: seiteRechner, modelle: seiteModelle, protokoll: seiteProtokoll }[seite] || seiteVerbund;
    el("seite").innerHTML = f();
    document.querySelectorAll(".leistenmenue a[data-seite]").forEach(function (x) { x.classList.toggle("aktiv", x.dataset.seite === seite); });
    var n = lage.nutzer || {}, wer = n.name || n.nutzer;
    if (wer) {
      el("kontoname").textContent = wer;
      el("kuerzel").textContent = wer.split(/\s+/).map(function (t) { return t[0]; }).join("").slice(0, 2).toUpperCase();
      el("kuerzel").hidden = false;
      el("abmelden").hidden = false;
    }
  }

  function holen() {
    api("GET", "/api/lage").then(function (j) { lage = j; zeichnen(false); }).catch(function () {});
  }

  function seiteAusAdresse() {
    var h = location.hash.replace("#", "");
    seite = ["verbund", "rechner", "modelle", "protokoll"].indexOf(h) >= 0 ? h : "verbund";
    zeichnen(true);
  }

  document.addEventListener("click", function (ev) {
    var t = ev.target.closest("button");
    if (!t || !el("seite").contains(t)) return;
    var d = t.dataset;
    if (d.anfrage) aktion("POST", "/api/anfragen/" + d.anfrage, { ok: d.ok === "true" }, d.ok === "true" ? "Gekoppelt" : "Abgelehnt", t);
    else if (d.widerrufen) { if (confirm("Einladung widerrufen? Der Download funktioniert dann nicht mehr.")) aktion("DELETE", "/api/einladungen/" + d.widerrufen, undefined, "Widerrufen", t); }
    else if (t.id === "anwenden") aktion("POST", "/api/verbund/anwenden", undefined, "Übernommen, llama-server startet neu", t);
    else if (d.freigabe) aktion("POST", "/api/geraete/" + d.freigabe + "/freigabe", { an: d.an === "true" }, d.an === "true" ? "Freigabe gestartet" : "Freigabe beendet", t);
    else if (d.entkoppeln) { if (confirm("Rechner aus der Zentrale entfernen?")) aktion("DELETE", "/api/geraete/" + d.entkoppeln, undefined, "Entfernt", t); }
    else if (d.speichern || d.buildServer) {
      var karte = t.closest(".einstellen"), e = {};
      karte.querySelectorAll("[data-feld]").forEach(function (f) { e[f.dataset.feld] = f.type === "checkbox" ? f.checked : f.value; });
      if (d.buildServer) e.build = lage.server.build;
      aktion("POST", "/api/geraete/" + (d.speichern || d.buildServer) + "/einstellungen", e, "Gespeichert", t);
    }
    else if (d.koppeln !== undefined) {
      var f = lage.gefunden[+d.koppeln];
      aktion("POST", "/api/geraete", { name: f.name, adresse: f.adresse, port: f.port, schluessel: el("fs" + d.koppeln).value }, "Gekoppelt", t);
    }
    else if (t.id === "h-koppeln") aktion("POST", "/api/geraete", { name: el("h-name").value, adresse: el("h-adresse").value, port: +el("h-port").value, schluessel: el("h-schluessel").value }, "Gekoppelt", t);
    else if (t.id === "m-dazu") {
      var sel = el("m-datei");
      var extra = {};
      el("m-extra").value.split("\n").forEach(function (z) { var i = z.indexOf("="); if (i > 0) extra[z.slice(0, i).trim()] = z.slice(i + 1).trim(); });
      aktion("POST", "/api/modelle", { datei: sel.value, name: el("m-name").value || sel.selectedOptions[0].dataset.name, kontext: +el("m-kontext").value, extra: extra }, "Im Verbund, llama-server startet neu", t);
    }
    else if (d.entladen) aktion("POST", "/api/server/modelle/" + encodeURIComponent(d.entladen) + "/entladen", undefined, d.entladen + " entladen", t);
    else if (d.modellWeg) { if (confirm("Modell " + d.modellWeg + " aus dem Verbund nehmen? Die Datei bleibt.")) aktion("DELETE", "/api/modelle/" + encodeURIComponent(d.modellWeg), undefined, "Entfernt", t); }
    else if (t.id === "l-start") aktion("POST", "/api/laden", { adresse: el("l-adresse").value }, "Download läuft", t);
    else if (t.id === "l-abbrechen") aktion("DELETE", "/api/laden", undefined, "Abgebrochen", t);
  });

  document.addEventListener("change", function (ev) {
    var t = ev.target;
    if (t.id === "automatisch") aktion("POST", "/api/verbund/automatisch", { an: t.checked }, t.checked ? "Passt sich jetzt selbst an" : "Nur noch von Hand");
    else if (t.dataset && t.dataset.verbund) aktion("POST", "/api/geraete/" + t.dataset.verbund + "/verbund", { an: t.checked });
  });

  window.addEventListener("hashchange", seiteAusAdresse);
  seiteAusAdresse();
  holen();
  setInterval(holen, 3000);
})();
