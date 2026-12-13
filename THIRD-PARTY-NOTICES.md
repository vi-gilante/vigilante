# Third-party notices

Code and assets that VIgilante ships or builds in, with their licences. Per-crate notices that live beside their code:
`crates/truekeys/THIRD-PARTY.md`, `crates/vg-gpu/d3d12ma/NOTICES.txt`, `crates/vg-gpu/src/nis/LICENSE.txt`,
`crates/vg-kerosene/vendor/kerosene/THIRD-PARTY.txt`, `docs/third-party-vise.md`.

## Inter (font)

The F3 performance panel's text (`crates/vg-gpu/assets/fonts/Inter-Regular-ascii.ttf`, `Inter-Medium-ascii.ttf`) is set in
Inter 4.1 by The Inter Project Authors, https://github.com/rsms/inter, under the SIL Open Font License 1.1. The files are
subsets of the regular and medium weights (printable ASCII and a few signs; glyph outlines unchanged). The font is not sold
on its own. Licence text: `crates/vg-gpu/assets/fonts/Inter-LICENSE.txt`, reproduced here in full:

```
Copyright (c) 2016 The Inter Project Authors (https://github.com/rsms/inter)

This Font Software is licensed under the SIL Open Font License, Version 1.1.
This license is copied below, and is also available with a FAQ at:
http://scripts.sil.org/OFL

-----------------------------------------------------------
SIL OPEN FONT LICENSE Version 1.1 - 26 February 2007
-----------------------------------------------------------

PREAMBLE
The goals of the Open Font License (OFL) are to stimulate worldwide
development of collaborative font projects, to support the font creation
efforts of academic and linguistic communities, and to provide a free and
open framework in which fonts may be shared and improved in partnership
with others.

The OFL allows the licensed fonts to be used, studied, modified and
redistributed freely as long as they are not sold by themselves. The
fonts, including any derivative works, can be bundled, embedded,
redistributed and/or sold with any software provided that any reserved
names are not used by derivative works. The fonts and derivatives,
however, cannot be released under any other type of license. The
requirement for fonts to remain under this license does not apply
to any document created using the fonts or their derivatives.

DEFINITIONS
"Font Software" refers to the set of files released by the Copyright
Holder(s) under this license and clearly marked as such. This may
include source files, build scripts and documentation.

"Reserved Font Name" refers to any names specified as such after the
copyright statement(s).

"Original Version" refers to the collection of Font Software components as
distributed by the Copyright Holder(s).

"Modified Version" refers to any derivative made by adding to, deleting,
or substituting -- in part or in whole -- any of the components of the
Original Version, by changing formats or by porting the Font Software to a
new environment.

"Author" refers to any designer, engineer, programmer, technical
writer or other person who contributed to the Font Software.

PERMISSION AND CONDITIONS
Permission is hereby granted, free of charge, to any person obtaining
a copy of the Font Software, to use, study, copy, merge, embed, modify,
redistribute, and sell modified and unmodified copies of the Font
Software, subject to the following conditions:

1) Neither the Font Software nor any of its individual components,
in Original or Modified Versions, may be sold by itself.

2) Original or Modified Versions of the Font Software may be bundled,
redistributed and/or sold with any software, provided that each copy
contains the above copyright notice and this license. These can be
included either as stand-alone text files, human-readable headers or
in the appropriate machine-readable metadata fields within text or
binary files as long as those fields can be easily viewed by the user.

3) No Modified Version of the Font Software may use the Reserved Font
Name(s) unless explicit written permission is granted by the corresponding
Copyright Holder. This restriction only applies to the primary font name as
presented to the users.

4) The name(s) of the Copyright Holder(s) or the Author(s) of the Font
Software shall not be used to promote, endorse or advertise any
Modified Version, except to acknowledge the contribution(s) of the
Copyright Holder(s) and the Author(s) or with their explicit written
permission.

5) The Font Software, modified or unmodified, in part or in whole,
must be distributed entirely under this license, and must not be
distributed under any other license. The requirement for fonts to
remain under this license does not apply to any document created
using the Font Software.

TERMINATION
This license becomes null and void if any of the above conditions are
not met.

DISCLAIMER
THE FONT SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND,
EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO ANY WARRANTIES OF
MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT
OF COPYRIGHT, PATENT, TRADEMARK, OR OTHER RIGHT. IN NO EVENT SHALL THE
COPYRIGHT HOLDER BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY,
INCLUDING ANY GENERAL, SPECIAL, INDIRECT, INCIDENTAL, OR CONSEQUENTIAL
DAMAGES, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING
FROM, OUT OF THE USE OR INABILITY TO USE THE FONT SOFTWARE OR FROM
OTHER DEALINGS IN THE FONT SOFTWARE.
```

## ab_glyph (Rust crate)

Glyph outlines are rasterized with `ab_glyph` 0.2 (Apache-2.0) and its dependencies `ab_glyph_rasterizer` (Apache-2.0) and
`owned_ttf_parser` / `ttf-parser` (MIT or Apache-2.0).

## mimalloc (Rust crate, optional)

A build made with `--features mimalloc` (not the default) carries `mimalloc` 0.1 and `libmimalloc-sys` 0.1 (MIT), which
compile Microsoft's mimalloc allocator (MIT, Copyright (c) Microsoft Corporation, Daan Leijen). They are downloaded from
crates.io by cargo. The allocator is used only when `VIGILANTE_MIMALLOC=1` is set.

## VI-Ultrawide (addresses and structure offsets, MIT)

The opt-in ultrawide options (`VIGILANTE_SAFEZONE_MIN_X`/`_Y`, `VIGILANTE_LOADING_ART`, `VIGILANTE_UW_PROMPT_FIX`, `VIGILANTE_FOV_SCALE`,
`apps/vigilante/src/uwports.rs`) are written in our own code. The retail-build addresses they patch and the offsets of the title's
structures they read were found by VI-Ultrawide (https://github.com/outcome/VI-Ultrawide) and are used as facts about the title, each
byte-checked against the mapped image before anything is written. VI-Ultrawide is MIT licensed:

```
MIT License

Copyright (c) 2026 PicaroDL

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```
