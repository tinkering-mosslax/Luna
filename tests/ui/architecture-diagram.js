// docs/architecture.svg is what tools/architecture-diagram.js draws: a change to the
// architecture updates the description there, and the saved image with it.
const fs = require('fs');
const { draw, OUT } = require('../../tools/architecture-diagram.js');
const saved = fs.existsSync(OUT) ? fs.readFileSync(OUT, 'utf8').replace(/\r\n/g, '\n') : null;
const ok = saved === draw();
console.log(`${ok ? 'PASS' : 'FAIL'} docs/architecture.svg matches tools/architecture-diagram.js${ok ? '' : ' :: run node tools/architecture-diagram.js'}`);
console.log(ok ? 'ALL PASS' : 'SOME FAILED');
process.exit(ok ? 0 : 1);
