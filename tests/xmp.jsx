// Self-check of the XMP library in src/header.js: run it through the helper in EffectCraft; it throws when something is off.
function same(a, b) { if (a !== b) throw new Error(a + " is not " + b); }
var lib = new ExternalObject("lib:AdobeXMPScript"), NS = XMPConst.NS_XMP, x = new XMPMeta('<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="r"><rdf:Description rdf:about="" xmlns:xmp="' + NS + '" xmp:CreatorTool="A &amp; B"><xmp:Label>red</xmp:Label></rdf:Description></rdf:RDF></x:xmpmeta>');
same(x.getProperty(NS, "CreatorTool").value, "A & B"); same(x.getProperty(NS, "Label") + "", "red"); same(x.getProperty(NS, "None"), undefined);
x.setProperty(NS, "Label", '{"a":"1 < 2\n"}'); x.setProperty(NS, "N", 4, 0, XMPConst.INTEGER); x.setProperty(NS, "CreatorTool", "me");
x = new XMPMeta(x.serialize());
same(x.getProperty(NS, "Label").value, '{"a":"1 < 2\n"}'); same(x.getProperty(NS, "N", XMPConst.INTEGER).value, 4); same(x.getProperty(NS, "CreatorTool").value, "me");
x.deleteProperty(NS, "N"); same(x.doesPropertyExist(NS, "N"), false);
var p = new XMPMeta(app.project.xmpPacket); p.setProperty(NS, "Note", "kept"); app.project.xmpPacket = p.serialize(); same(new XMPMeta(app.project.xmpPacket).getProperty(NS, "Note").value, "kept");
"XMP OK";
