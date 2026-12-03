# Open Sans

The apps' typeface (SPEC.md D40): Open Sans 1.10 by Steve Matteson,
Copyright 2010–2011 Google Corporation, under the Apache License 2.0
(the same licence as remotouch, in `/LICENSE`).

Taken from the `open-sans-fontface` 1.4.0 package (FontFaceKit), files
`fonts/Regular/OpenSans-Regular.ttf` and `fonts/Semibold/OpenSans-Semibold.ttf`.

Changed: each file's name table now carries the typographic family
"Open Sans" (name IDs 16 and 17), so both weights load as one family
and `font-weight: 600` finds the SemiBold. The outlines are unchanged.

`theme.slint` imports both; every app embeds them.
