const DOCS_PATH = 'apps/docs/content/docs/changelog.mdx';

const HEADER = [
  '---',
  'title: Changelog',
  'navTitle: Changelog',
  'description: Release history of agent-desktop, from the GitHub releases and CHANGELOG.md.',
  '---',
  '',
  'Every release of agent-desktop, newest first. The same history is in [CHANGELOG.md](https://github.com/vercel-labs/agent-desktop/blob/main/CHANGELOG.md) and on [GitHub Releases](https://github.com/vercel-labs/agent-desktop/releases).',
  '',
].join('\n');

function escapeProse(text) {
  return text
    .replaceAll(' — ', ': ')
    .replaceAll('<', '&lt;')
    .replaceAll('{', '\\{')
    .replaceAll('}', '\\}');
}

function escapeInline(text) {
  let out = '';
  let codeFence = 0;
  for (const part of text.split(/(`+)/)) {
    if (/^`+$/.test(part)) {
      if (codeFence === 0) codeFence = part.length;
      else if (part.length === codeFence) codeFence = 0;
      out += part;
      continue;
    }
    out += codeFence === 0 ? escapeProse(part) : part;
  }
  return out;
}

function collapseBlankLines(lines) {
  const out = [];
  let blank = false;
  for (const line of lines) {
    const trimmed = line.replace(/\s+$/, '');
    if (trimmed === '') {
      if (blank) continue;
      blank = true;
    } else {
      blank = false;
    }
    out.push(trimmed);
  }
  while (out.length > 0 && out[0] === '') out.shift();
  while (out.length > 0 && out[out.length - 1] === '') out.pop();
  return out;
}

function renderDocsChangelog(changelog) {
  const lines = changelog.replaceAll('\r\n', '\n').split('\n');
  const body = [];
  let inFence = false;
  for (const line of lines) {
    if (/^\s*(```|~~~)/.test(line)) {
      inFence = !inFence;
      body.push(line);
      continue;
    }
    if (inFence) {
      body.push(line);
      continue;
    }
    if (/^#\s+Changelog\s*$/.test(line)) continue;
    body.push(escapeInline(line));
  }
  return `${HEADER}\n${collapseBlankLines(body).join('\n')}\n`;
}

function changelogReleases(changelog) {
  const releases = [];
  for (const line of changelog.replaceAll('\r\n', '\n').split('\n')) {
    const match = line.match(/^## \[([^\]]+)\]\(([^)]+)\) \(([^)]+)\)/);
    if (match) releases.push({ version: match[1], compare: match[2], date: match[3] });
  }
  return releases;
}

module.exports = {
  DOCS_PATH,
  renderDocsChangelog,
  changelogReleases,
};
