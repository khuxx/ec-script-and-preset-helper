// ec-script-helper: After Effects mode (host name and array maths for this script only).
(function () {
  if (typeof BridgeTalk !== "undefined") { try { BridgeTalk.appName = __HOST__; } catch (e) {} }
})();
function __aeEach(a, b, f) {
  var A = a instanceof Array, B = b instanceof Array, r = [], i, n;
  if (A && B) {
    n = Math.max(a.length, b.length);
    for (i = 0; i < n; i++) r[i] = f(i < a.length ? a[i] : 0, i < b.length ? b[i] : 0);
    return r;
  }
  if (A && typeof b === "number") { for (i = 0; i < a.length; i++) r[i] = f(a[i], b); return r; }
  if (B && typeof a === "number") { for (i = 0; i < b.length; i++) r[i] = f(a, b[i]); return r; }
  return f(a, b);
}
function __add(a, b) {
  if (typeof a === "number" && typeof b === "number") return a + b;
  if (typeof a === "string" || typeof b === "string") return a + b;
  return __aeEach(a, b, function (x, y) { return x + y; });
}
function __sub(a, b) { return typeof a === "number" && typeof b === "number" ? a - b : __aeEach(a, b, function (x, y) { return x - y; }); }
function __mul(a, b) { return typeof a === "number" && typeof b === "number" ? a * b : __aeEach(a, b, function (x, y) { return x * y; }); }
function __div(a, b) { return typeof a === "number" && typeof b === "number" ? a / b : __aeEach(a, b, function (x, y) { return x / y; }); }
function __neg(a) {
  if (!(a instanceof Array)) return -a;
  for (var r = [], i = 0; i < a.length; i++) r[i] = -a[i];
  return r;
}
// ExtendScript writes a number in another base without its decimals: (44.98).toString(16) is "2c".
(function () {
  var plain = Number.prototype.toString;
  if (plain.__whole) return;
  Number.prototype.toString = function (base) { return base === undefined || +base === 10 ? plain.call(this, 10) : plain.call(Math.trunc(this), base); };
  Number.prototype.toString.__whole = true;
})();
// A pattern with an optional group: `whole` (the group takes all or nothing) goes first, as in ExtendScript; see `optional_groups`.
function __opt(re, whole) {
  re.exec = function (s) { return whole.exec(s) || RegExp.prototype.exec.call(re, s); };
  return re;
}
// ExtendScript's XML object: elements, text, attributes ("@name") and lists of them.
// shortcut: no namespaces, filters or "..", comments are dropped; add them when a script needs them.
if (typeof XML === "undefined") {
  var XML = (function () {
    var ENT = { amp: "&", lt: "<", gt: ">", quot: '"', apos: "'" };
    function plain(s) { return s.replace(/&(?:#x([0-9a-f]+)|#(\d+)|(\w+));/gi, function (all, h, d, n) { return h ? String.fromCharCode(parseInt(h, 16)) : d ? String.fromCharCode(+d) : ENT[n] || all; }); }
    function safe(s) { return String(s).replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;"); }
    function parse(text) {
      var re = /<!\[CDATA\[([\s\S]*?)\]\]>|<!--[\s\S]*?-->|<[?!][^>]*>|<\/([^\s>]+)\s*>|<([^\s\/>]+)((?:\s+[^\s=>\/]+\s*=\s*(?:"[^"]*"|'[^']*'))*)\s*(\/?)>|([^<]+)/g;
      var top = { kids: [] }, open = [top], m, at = 0, here, e;
      while ((m = re.exec(text))) {
        if (m.index !== at) break;
        at = re.lastIndex; here = open[open.length - 1];
        if (m[1] !== undefined) here.kids.push(m[1]);
        else if (m[2]) { if (here.name !== m[2]) throw new Error("XML: </" + m[2] + "> closes no element"); open.pop(); }
        else if (m[3]) {
          e = { name: m[3], attrs: {}, kids: [] };
          m[4].replace(/([^\s=]+)\s*=\s*(?:"([^"]*)"|'([^']*)')/g, function (all, k, a, b) { e.attrs[k] = plain(a === undefined ? b : a); });
          here.kids.push(e); if (!m[5]) open.push(e);
        } else if (m[6] && /\S/.test(m[6])) here.kids.push(plain(m[6]));
      }
      if (at !== text.length || open.length > 1) throw new Error("XML: not well formed");
      return top.kids;
    }
    function simple(n) { return typeof n === "string" || !n.kids.some(function (k) { return typeof k !== "string"; }); }
    function source(n) {
      if (typeof n === "string") return safe(n);
      var a = Object.keys(n.attrs).map(function (k) { return " " + k + '="' + safe(n.attrs[k]).replace(/"/g, "&quot;") + '"'; }).join("");
      return "<" + n.name + a + (n.kids.length ? ">" + n.kids.map(source).join("") + "</" + n.name + ">" : "/>");
    }
    function nodes(v) { return v instanceof XML ? parse(v.toXMLString()) : [String(v)]; }
    // `make` adds the element a missing name stands for, when something is put in it.
    function view(list, make) {
      function first() { if (!list.length && make) list = [make()]; if (typeof list[0] !== "object") throw new Error("XML: no element to change"); return list[0]; }
      function kids(name) { return [].concat.apply([], list.map(function (n) { return typeof n === "string" ? [] : n.kids.filter(function (k) { return name === "*" ? true : k.name === name; }); })); }
      function child(name) { return view(kids(name), name === "*" ? null : function () { var e = { name: name, attrs: {}, kids: [] }; first().kids.push(e); return e; }); }
      function attribute(name) { return view(list.filter(function (n) { return n.attrs && name in n.attrs; }).map(function (n) { return n.attrs[name]; })); }
      var does = {
        toXMLString: function () { return list.map(source).join("\n"); },
        toString: function () { return list.every(simple) ? list.map(function (n) { return typeof n === "string" ? n : n.kids.join(""); }).join("") : does.toXMLString(); },
        valueOf: function () { return does.toString(); },
        length: function () { return list.length; },
        name: function () { return list.length && list[0].name || null; }, localName: function () { return does.name(); },
        children: function () { return child("*"); }, child: child, elements: function (n) { return view(kids(n || "*").filter(function (k) { return typeof k !== "string"; })); },
        text: function () { return view(kids("*").filter(function (k) { return typeof k === "string"; })); },
        attribute: attribute, attributes: function () { return view(list.length ? Object.keys(list[0].attrs || {}).map(function (k) { return list[0].attrs[k]; }) : []); },
        appendChild: function (v) { first().kids = first().kids.concat(nodes(v)); return me; },
        hasSimpleContent: function () { return list.every(simple); }, hasComplexContent: function () { return !list.every(simple); },
        copy: function () { return view(parse(does.toXMLString())); }
      };
      var me = new Proxy(Object.create(XML.prototype), {
        get: function (t, k) {
          if (typeof k !== "string") return k === Symbol.toPrimitive ? does.toString : undefined;
          if (/^\d+$/.test(k)) return +k < list.length ? view([list[k]]) : undefined;
          if (does.hasOwnProperty(k)) return does[k];
          return k.charAt(0) === "@" ? attribute(k.slice(1)) : child(k);
        },
        set: function (t, k, v) {
          if (/^\d+$/.test(k)) { if (!list[k] || typeof list[k] === "string") throw new Error("XML: no element " + k); list[k].kids = nodes(v); return true; }
          var e = first();
          if (k.charAt(0) === "@") { e.attrs[k.slice(1)] = String(v); return true; }
          var old = e.kids.filter(function (n) { return n.name === k; }), put = nodes(v);
          if (typeof put[0] === "string") put = [{ name: k, attrs: old.length ? old[0].attrs : {}, kids: put }];
          if (old.length) e.kids.splice.apply(e.kids, [e.kids.indexOf(old[0]), 1].concat(put)); else e.kids = e.kids.concat(put);
          e.kids = e.kids.filter(function (n) { return old.indexOf(n) < 0; });
          return true;
        }
      });
      return me;
    }
    function XML(text) { return text instanceof XML ? text.copy() : view(parse(text === undefined || text === null ? "" : String(text))); }
    return XML;
  })();
}
// Adobe's XMP script library (`new ExternalObject("lib:AdobeXMPScript")`): simple properties of an XMP packet.
// The packet stays text and only the asked property is read or changed, so everything else in it is kept.
// shortcut: no arrays, structures, qualifiers or files (XMPFile); add them when a script needs them.
if (typeof ExternalObject === "undefined") {
  var ExternalObject = function (name) { if (name !== "lib:AdobeXMPScript") throw new Error("ExternalObject: " + name + " is not available"); };
  ExternalObject.prototype.unload = function () {};
}
if (typeof XMPMeta === "undefined") {
  var XMPConst = {
    NS_XMP: "http://ns.adobe.com/xap/1.0/", NS_DC: "http://purl.org/dc/elements/1.1/", NS_DM: "http://ns.adobe.com/xmp/1.0/DynamicMedia/",
    STRING: "string", INTEGER: "integer", NUMBER: "number", BOOLEAN: "boolean", XMPDATE: "xmpdate", PROP_IS_ARRAY: 0x200
  };
  var XMPMeta = (function () {
    var EMPTY = '<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"><rdf:Description rdf:about=""/></rdf:RDF></x:xmpmeta>';
    var NAMES = { "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "\n": "&#xA;", "\r": "&#xD;" };
    function escaped(v) { return String(v).replace(/[&<>"\n\r]/g, function (c) { return NAMES[c]; }); }
    function plain(v) {
      return v.replace(/&(?:#x([0-9a-f]+)|#(\d+)|(\w+));/gi, function (all, hex, dec, name) {
        if (hex || dec) return String.fromCodePoint(hex ? parseInt(hex, 16) : +dec);
        return { amp: "&", lt: "<", gt: ">", quot: '"', apos: "'" }[name] || all;
      });
    }
    function XMPMeta(packet) { this.__text = packet === undefined ? EMPTY : String(packet); }
    // [where it starts, its whole text, its value], or null
    function find(text, ns, name) {
      var m, at = /xmlns:([\w.-]+)\s*=\s*(?:"([^"]*)"|'([^']*)')/g;
      while ((m = at.exec(text))) {
        if ((m[2] === undefined ? m[3] : m[2]) !== ns) continue;
        var tag = (m[1] + ":" + name).replace(/[.\-]/g, "\\$&");
        var hit = new RegExp("<" + tag + "(?:\\s[^<>]*)?(?:/>|>([^<]*)</" + tag + "\\s*>)").exec(text);
        if (hit) return [hit.index, hit[0], hit[1] || ""];
        hit = new RegExp("\\s" + tag + "\\s*=\\s*(?:\"([^\"]*)\"|'([^']*)')").exec(text);
        if (hit) return [hit.index, hit[0], hit[1] === undefined ? hit[2] : hit[1]];
      }
      return null;
    }
    XMPMeta.prototype.doesPropertyExist = function (ns, name) { return !!find(this.__text, ns, name); };
    XMPMeta.prototype.getProperty = function (ns, name, type) {
      var hit = find(this.__text, ns, name); if (!hit) return undefined;
      var v = plain(hit[2]), value = type === "integer" || type === "number" ? Number(v) : type === "boolean" ? /^(true|1)$/i.test(v) : v;
      return { namespace: ns, path: name, value: value, options: 0, toString: function () { return v; } };
    };
    XMPMeta.prototype.deleteProperty = function (ns, name) {
      var hit = find(this.__text, ns, name); if (hit) this.__text = this.__text.slice(0, hit[0]) + this.__text.slice(hit[0] + hit[1].length);
    };
    XMPMeta.prototype.setProperty = function (ns, name, value) {
      if (value instanceof Array) throw new Error("XMPMeta: lists are not supported");
      this.deleteProperty(ns, name);
      if (typeof value === "boolean") value = value ? "True" : "False";
      var put = '<ns0:' + name + ' xmlns:ns0="' + ns + '">' + escaped(value) + "</ns0:" + name + ">", text = this.__text;
      var end = text.indexOf("</rdf:Description>"), open = /<rdf:Description\b((?:[^>"']|"[^"]*"|'[^']*')*?)\/>/.exec(text);
      if (open && (end < 0 || open.index < end)) this.__text = text.slice(0, open.index) + "<rdf:Description" + open[1] + ">" + put + "</rdf:Description>" + text.slice(open.index + open[0].length);
      else if (end >= 0) this.__text = text.slice(0, end) + put + text.slice(end);
      else throw new Error("XMPMeta: not an XMP packet");
    };
    XMPMeta.prototype.serialize = function () { return this.__text; };
    return XMPMeta;
  })();
}
// Pseudo effects (control sets) come from preset files (.ffx). After Effects knows one by its match name
// once its preset was applied; here `files` remembers the preset, and adding the effect applies it again.
var __ffx = {
  files: __FILES__,
  // The effect match name stored in a preset file (the first `tdmn` record of its control list, without "-0000").
  read: function (file) {
    file.encoding = "BINARY";
    if (!file.open("r")) return "";
    var b = file.read();
    file.close();
    var t = b.indexOf("parT"), i = t < 0 ? -1 : b.indexOf("tdmn", t);
    if (i < 0) return "";
    var end = b.indexOf("\0", i + 8);
    return b.substring(i + 8, end < 0 ? i + 48 : end).replace(/-\d{4}$/, "");
  }
};
(function () {
  if (typeof PropertyGroup === "undefined" || typeof Layer === "undefined") return;
  var G = PropertyGroup.prototype, canAdd = G.canAddProperty, add = G.addProperty, apply = Layer.prototype.applyPreset;
  function known(g, k) { return g.matchName === "ADBE Effect Parade" && __ffx.files.hasOwnProperty(k); }
  G.canAddProperty = function (k) { return known(this, k) || canAdd.call(this, k); };
  G.addProperty = function (k) {
    if (!known(this, k)) return add.apply(this, arguments);
    apply.call(this.parentProperty, new File(__ffx.files[k]));
    return this.property(this.numProperties);
  };
  // A null layer's source: EffectCraft nulls have no footage item; scripts that delete it get a
  // stand-in. Set on each layer object as made (the prototype's property can't be replaced).
  var src = Object.getOwnPropertyDescriptor(AVLayer.prototype, "source"), init = Layer.prototype.__init;
  if (src && src.get && init) Layer.prototype.__init = function (comp, id, kind) {
    var r = init.call(this, comp, id, kind);
    if (kind === "AVLayer") Object.defineProperty(r, "source", { configurable: true, get: function () {
      var v = src.get.call(this);
      if (v !== null || !this.nullLayer) return v;
      return { name: this.name, typeName: "Footage", width: this.width, height: this.height, usedIn: [this.containingComp], parentFolder: app.project.rootFolder, mainSource: { color: [1, 1, 1] }, remove: function () {} };
    } });
    return r;
  };
  // Scripts often delete their preset right after its effect is registered; keep a copy to apply again.
  var remove = File.prototype.remove;
  File.prototype.remove = function () {
    for (var k in __ffx.files) if (__ffx.files[k] === this.fsName) {
      var kept = new File(Folder.temp.fsName + "/ec-script-helper_" + k.replace(/[^\w.-]+/g, "_") + ".ffx");
      if (kept.fsName !== this.fsName && this.copy(kept)) __ffx.files[k] = kept.fsName;
    }
    return remove.call(this);
  };
  Layer.prototype.applyPreset = function (f) {
    var file = f instanceof File ? f : new File(String(f)), m = /\.ffx$/i.test(file.name) && file.exists ? __ffx.read(file) : "";
    var done = apply.call(this, f);
    if (m.indexOf("Pseudo/") === 0) __ffx.files[m] = file.fsName;
    return done;
  };
})();
// After Effects menu ids scripts hard-code: [menu name, EffectCraft command, params]. No command:
// nothing to do (3739 opens the Layer Styles menu, which only primes After Effects' styles).
(function () {
  if (typeof app === "undefined" || !app.run) return;
  var ids = {
    18: ["Cut", "edit.cut"], 19: ["Copy", "edit.copy"], 20: ["Paste", "edit.paste"], 2080: ["Duplicate", "edit.duplicate"],
    10310: ["Copy with Property Links", "edit.copyWithPropertyLinks"],
    2359: ["General", "prefs.open", { page: "general" }], 3131: ["Scripting & Expressions", "prefs.open", { page: "scripting" }],
    2435: ["Layer Controls", "view.layerControls"], 2639: ["Convert Expression to Keyframes", "prop.convertExpressionToKeyframes"],
    2731: ["Reveal Expression Errors", "layer.revealExpressionErrors"], 4218: ["Convert Audio to Keyframes", "keys.audioToKeyframes"],
    3739: ["Layer Styles"], 9000: ["Drop Shadow", "layer.style.dropShadow"]
  }, find = app.findMenuCommandId, exec = app.executeCommand;
  app.findMenuCommandId = function (name) {
    var n = String(name).replace(/(\.\.\.|\u2026)$/, "");
    for (var id in ids) if (ids[id][0] === n) return Number(id);
    return find.call(app, name);
  };
  app.executeCommand = function (id) {
    var m = ids[id];
    return m ? (m[1] ? app.run(m[1], m[2] || {}) : undefined) : exec.call(app, id);
  };
})();
// The default label colours After Effects keeps in its preferences (the same ones EffectCraft gives new items and layers).
(function () {
  if (typeof app === "undefined" || !app.preferences) return;
  var p = app.preferences, have = p.havePref, long = p.getPrefAsLong, str = p.getPrefAsString, section = /^Label Preference Indices/;
  var labels = { Adjustment: 5, Audio: 7, Camera: 4, Comp: 15, Folder: 2, Light: 4, Null: 1, Shape: 8, Solid: 1, Still: 5, Text: 1, Video: 3 };
  function label(sec, key) { return section.test(sec) ? labels[String(key).split(" ")[0]] : undefined; }
  p.havePref = function (sec, key) { return label(sec, key) !== undefined || have.apply(p, arguments); };
  p.getPrefAsLong = function (sec, key) { var v = label(sec, key); return v === undefined ? long.apply(p, arguments) : v; };
  p.getPrefAsString = function (sec, key) { var v = label(sec, key); return v === undefined ? str.apply(p, arguments) : String(v); };
})();
