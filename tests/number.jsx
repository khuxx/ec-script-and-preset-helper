// Self-check of numbers in another base: run it through the helper in EffectCraft. The answers are After Effects 2027's.
[[44.982, 16, "2c"], [0.5, 16, "0"], [254.72, 2, "11111110"], [-3.7, 16, "-3"], [255, 36, "73"], [10000000000.25, 36, "4ldqpds"], [0.1, 8, "0"], [44.5, 10, "44.5"]].forEach(function (t) { if (t[0].toString(t[1]) !== t[2]) throw new Error(t[0] + " in base " + t[1] + ": " + t[0].toString(t[1])); });
if ((1.25).toString() !== "1.25" || String(0.1) !== "0.1" || 2.5 + "" !== "2.5") throw new Error("plain numbers");
"NUMBER OK";
