# Fonts

All of them are cut out of DejaVu 2.37, which may be passed on and changed (`DejaVuSans-LICENSE.txt`).

| File | For |
| --- | --- |
| `DejaVuSans-Latin.ttf` | Text in pictures and charts |
| `DejaVuSans-Report.ttf`, `DejaVuSans-Bold-Report.ttf`, `DejaVuSansMono-Report.ttf` | The PDF of `export report` |

There is no oblique face for reports: the oblique faces of DejaVu are the upright ones, slanted by 11 degrees, and `export report` does the same.

The three for reports have Latin, Greek, Cyrillic, punctuation, currencies, arrows, the signs of mathematics and technology, lines and boxes, and check marks. They were cut by hand with `pyftsubset` of fonttools, which nobody needs for a build:

```sh
for font in DejaVuSans DejaVuSans-Bold DejaVuSansMono; do
  pyftsubset /usr/share/fonts/TTF/$font.ttf \
    --unicodes=U+0020-007E,U+00A0-024F,U+0300-030C,U+0327,U+0328,U+0370-03FF,U+0400-045F,U+0490,U+0491,U+1E80-1E85,U+1E9E,U+1EF2,U+1EF3,U+2000-200A,U+2010-205F,U+2070-209C,U+20A0-20BF,U+2100-218F,U+2190-22FF,U+2300-23FF,U+2500-26FF,U+2701-27BF,U+27E6-27EB,U+27F0-27FF,U+FFFD \
    --no-hinting --layout-features= --drop-tables+=GDEF,GPOS,GSUB,MATH,FFTM,gasp \
    --notdef-outline --name-IDs=0,1,2,4,5,6 \
    --output-file=$font-Report.ttf
done
```
