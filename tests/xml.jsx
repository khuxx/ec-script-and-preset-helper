// Self-check of the XML object in src/header.js: run it through the helper in EffectCraft; it throws when something is off.
var x = new XML('<?xml version="1.0"?><s a="1 &amp; 2"><!-- c --><p>one</p><p b="x">two</p><q><r>5</r></q><e/></s>');
function same(a, b) { if (a !== b) throw new Error(a + " is not " + b); }
same(x.p.length(), 2); same(x.p[1].toString(), "two"); same(x.p[1]["@b"] + "", "x"); same(x["@a"] + "", "1 & 2"); same(x.missing.toString(), "");
x.p = "only"; x.q.r = "6<7"; x.n.m = "deep"; x["@z"] = 9; x.e.appendChild(new XML("<k>v</k>"));
same(x.toXMLString(), '<s a="1 &amp; 2" z="9"><p>only</p><q><r>6&lt;7</r></q><e><k>v</k></e><n><m>deep</m></n></s>');
same(new XML(String(x)).q.r + "", "6<7");
var bad = false; try { new XML("<a><b></a>"); } catch (e) { bad = true; } same(bad, true);
"XML OK";
