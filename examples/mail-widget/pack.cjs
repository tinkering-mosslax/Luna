// node examples/mail-widget/pack.cjs <path-to-Mail.lunawidget>
const fs = require("node:fs");
const path = require("node:path");
const output = process.argv[2];
if (!output || path.extname(output) !== ".lunawidget") {
  console.error("Usage: node examples/mail-widget/pack.cjs <path-to-Mail.lunawidget>");
  process.exit(2);
}
const names = ["kind.json", "view.html", "mail.css", "mail.js"];
const files = Object.fromEntries(names.map((name) => [name, fs.readFileSync(path.join(__dirname, name)).toString("base64")]));
fs.writeFileSync(output, JSON.stringify({ luna: 1, id: "mail", files }) + "\n", { flag: "wx" });
