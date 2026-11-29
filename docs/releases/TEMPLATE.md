<!--
Release notes: copy this file to docs/releases/v<version>.md and fill it in before tagging
(docs/DEVELOPMENT.md, "Releasing"). The text appears on the GitHub and Gitea release pages.
Comments like this one are left out. A release stops if any "##" section has no text; write
"None." where there is nothing to say.

- Regenerate the whole file before every tag, even if one already exists, and start it with the
  comment `Written <date> from <previous tag>..<last commit covered>`. The release stops unless
  the tagged commit changes this file.
- Cover everything since the previous release tag: `git log <previous tag>..HEAD`, the changes
  themselves where a commit message is unclear, and docs/STATUS.md.
- Write for people who use the app: what they will notice, not how the code changed. Leave out
  work they cannot see (tests, build setup, refactoring).
- Claim only what docs/STATUS.md shows was tried. Say so plainly when something that matters
  has not been tested.
-->

## Summary

<!-- A sentence on what this release is about, then the new features and changes as a list. -->

## Bug fixes

<!-- What was wrong, as someone using the app saw it. -->

## Platform changes

<!-- Changes on one system only; remove a heading with nothing under it. -->

### macOS

### Windows

### iPad

<!-- The iPad app is not among the downloads here; say how to get it if that matters. -->
