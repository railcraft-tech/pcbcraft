# KiCad's API messages

Unchanged copies from `api/proto` of KiCad 11.0.0-rc1 (<https://gitlab.com/kicad/code/kicad>): the envelope, the base, editor, and project commands, the board commands, and what they import. Each file names its licence, GPL-3.0-or-later or MIT.

One set serves KiCad 10 and 11. Of what is here, only `PostMachiningProperties` (back-drill settings of a pad) has fields that KiCad 10 encodes in another way.

To update, copy the same files from a newer tag and build. `build.rs` generates the Rust types.
