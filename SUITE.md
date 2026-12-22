# The suite's Blitz fork

This fork is the Blitz that Arda's app suite uses. An AI coding agent wrote its patches, and they
had only minimal human review. The suite pins a commit
of the `suite` branch. `main` follows upstream (DioxusLabs/blitz) unchanged.

## Our patches (on `suite`)

| Commit | What it changes |
|---|---|
| `899755c` | Text inputs show their `placeholder` (Chromium's #757575; `::placeholder` styles not yet). |
| `SharedResourceCache` | Optional `DocumentConfig::shared_resources` to share decoded `ImageData` (and `Blob` IDs) and deduplicate `@font-face` registrations across documents and rebuilds. |
| `layout::snap` | Boxes snap to device pixels, not whole CSS px (replaces `taffy::round_layout`), so a child never covers its parent's 1px border at a fractional scale. |
| `Viewport::set_paint_zoom` | Off by default. Shows a page magnified, as a design canvas does: style, text and layout do not depend on the zoom, only the device pixels that boxes and text are painted at. |

Keep each patch small and on its own commit, so upstream merges stay easy.

## Take in upstream's fixes

1. `git fetch upstream`
2. `git switch suite && git merge upstream/main`
3. Run `cargo test -p blitz-dom -p blitz-paint`.
4. Push `suite`, then move the suite's pin to the new commit.

The suite's cargo setup refuses crates published less than 7 days ago. If
`upstream/main` needs a newer crate, merge an older upstream commit instead.

We don't open pull requests upstream.
