# 0049: the site in English

Status: implemented

Wave 2: "The site in English, switched in the header". Foreign teachers, and anyone a Bulgarian
school shows the site to, can use all of it.

## What

- A switch in the header, on every page: `EN` on the Bulgarian site, `БГ` on the English one. The
  choice is a cookie (`swarm-lang`) for a year; without it the site is in Bulgarian, whatever the
  browser's language is, as a phone set to English is common here.
- Everything the site says is in English: pages, titles, refusals of the server, dates and
  numbers, files it makes, the name on a phone's home screen.

## How

- The source stays in Bulgarian. `web/english.json` has the English of every phrase, by file, and
  `web/english.ts` puts it in place of the Bulgarian before the code is compiled: text, attributes,
  strings and template strings, found by parsing and not by searching, so comments and patterns stay
  as they are. `{0}`, `{1}` in a phrase are the values inside it, which may change places.
- The site is therefore built twice (`build/`, `build-en/`) and a page carries one language only.
  `web/languages.js` decides which build answers. Scripts are under `/_app/` and `/_en/`, so a page
  already open works on after the language is changed in another tab.
- `node english.ts` in `web/` lists the phrases without English and those no longer used.
- `SITE_LANG=en pnpm dev` serves the English site in development.
- A plan's headings and days are read in both languages, whichever the site is in.

## Not translated

- What people wrote: names of networks, jobs, schools. The public network's name is ours, so it is.
- Descriptions that a computer's own agent sends about a problem it healed (spec 0034).
- The Рояк app for computers and the competition's documents.

## Accepted when

- A phrase added without English fails the unit tests and the build (`english.spec.ts`).
- Every page opened in English, at the width of a phone, has no Cyrillic outside what people wrote
  and does not scroll sideways (`everyone.e2e.ts`).
- Changing the language and back works, and a device can help from the English page
  (`english.e2e.ts`).
