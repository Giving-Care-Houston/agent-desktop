const { readFileSync, writeFileSync } = require('node:fs');
const { resolve } = require('node:path');
const { DOCS_PATH, renderDocsChangelog } = require('./docs-changelog');

const root = process.cwd();
const changelog = readFileSync(resolve(root, 'CHANGELOG.md'), 'utf8');
writeFileSync(resolve(root, DOCS_PATH), renderDocsChangelog(changelog));
console.log(`wrote ${DOCS_PATH} from CHANGELOG.md`);
