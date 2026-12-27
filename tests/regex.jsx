// Self-check of optional groups in patterns (`optional_groups`, `__opt`): run it through the helper in EffectCraft. The answers are After Effects 2027's.
function same(re, s, want) { var m = s.match(re), o = []; for (var i = 1; i < m.length; i++) o.push(m[i] === undefined ? "-" : m[i]); if (o.join("|") !== want) throw new Error(re.source + " on " + s + ": " + o.join("|")); }
same(/^(.*)?\.(\w+)$/, "file.txt", "file|txt"); same(/^(\w+)?\s(\w+)/, "ab cd", "ab|cd"); same(/^(\d+)?(\d)$/, "123", "12|3"); same(/^(a*)?(a+)$/, "aaaa", "-|aaaa");
same(/^(a+)?ab/, "aaab", "aa"); same(/^(a+)?a?b/, "aaab", "aaa"); same(/^(.+)?_(\d+)$/, "x_1_22", "x_1|22"); same(/^([a-z]+)?([a-z]+)?$/, "abcd", "abcd|-");
var NAME = /^([^<>|\[\]]+)?(?:\s*[<|])?\s*([^<>|\[\]]+)?(?:\s*[|]\s*)?([^<>|\[\]]+)\s*(?:\s*[>])?\s*\[?([a-zA-Z.]+)?\]?\s*(\d*)$/;
same(NAME, "Left Hand", "-|-|Left Hand|-|"); same(NAME, "B < Hand > [Fr.L]", "B |-|Hand |Fr.L|"); same(NAME, "C | Hand", "C |-|Hand|-|");
if ("file.txt".replace(/^(.*)?\.(\w+)$/, "$1-$2") !== "file-txt" || !/^(a+)?b/.test("ab") || /^(a+)?b/.test("ac")) throw new Error("replace or test");
"REGEX OK";
