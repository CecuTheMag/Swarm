# 0072: installing the app from the site

Status: implemented

## What

A person who wants the desktop app (spec 0030) used to need the guide, then a list of files
on GitHub, and to know which one is theirs. `/download` offers one button.

- The page recognises Windows, macOS or Linux and offers that system's file with its size;
  the other systems are one press away. Linux has three files, each with who it is for.
- The steps after the button say what the system asks on the way, above all its warning
  about a program without a paid signature, and end when the computer helps.
- A network's page links here with its code (`?code=`), and the page shows the link to
  paste in the app.
- A phone is told there is nothing to install, and gets its button and the link to open on
  a computer.
- Links: the header, the footer, the home page, a network's „Добави компютри“, the
  volunteer's page (computers only) and the guide.

The files are the ones on GitHub Releases, by version (`web/src/lib/app-release.ts`).
Deploy the site with a new version only after that release is out.

Same change, the console: the footer under it is only links; a recording or an experiment in
the public network says what to do instead of only refusing; the guide is in the sidebar.
In the app, „Агент“ means only the one that writes code.

## Acceptance

1. Windows, macOS and Linux each get their file; phones and iPads get none.
   `app-release.spec.ts`, `e2e/download.e2e.ts`
2. The version offered is the version of `desktop/`. `app-release.spec.ts`
3. Only a code made of letters and digits is taken from the address. `app-release.spec.ts`
4. The page passes the accessibility rules, light and dark, wide and narrow, in both
   languages. `e2e/everyone.e2e.ts`
