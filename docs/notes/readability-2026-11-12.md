# Readability of the Java output: measurements (2026-11-12)

The tidy passes of `docs/DECOMPILE.md` §8.1 were chosen from these counts, taken on the exports of
commit d7ddcca without plugins (`dexrs export`), by text patterns over the printed Java
(`.orchestration/plugins/tidy-survey/survey.py`, `labels.py`, `tails.py`; heuristic counts, good
for ranking, not exact).

Corpora: hink (`com.hddoc.hink.apk`, 2,651 units), mobywatel (`pl.nask.mobywatel.apk`, 45,379),
`com.mistral.jon` (1,714), `CrackMe_OLLVM.apk` (910), the Gemalto SDK DEX (5,446); 7.4 M lines.

| pattern | hink | mistral | ollvm | gemalto | mobywatel |
|---|---|---|---|---|---|
| label declarations | 4,442 | 2,183 | 2,096 | 5,337 | 29,154 |
| labeled `break`/`continue` | 8,257 | 4,640 | 3,207 | 10,051 | 55,499 |
| `.intValue()` and the like left | 125 | 143 | 43 | 1,307 | 2,792 |
| `Integer.valueOf(` and the like left | 66 | 73 | 12 | 723 | 2,883 |
| `(byte) -12` style | 1,198 | 3,116 | 300 | 7,929 | 22,447 |
| `== true/false` | 1 | 2 | 1 | 55 | 982 |
| `if (c) return true; return false;` | 107 | 39 | 14 | 827 | 23,271 |
| `? true : false` / `? false : true` | 1,336 | 821 | 855 | 518 | 9,761 |
| `while (true) {` | 1,243 | 589 | 461 | 1,455 | 6,118 |
| empty blocks `{ }` | 1,398 | 1,352 | 465 | 3,528 | 38,863 |
| `!(a op b)` | 220 | 81 | 138 | 86 | 597 |
| decimal literal of 6+ digits as a bitwise operand | 400 | 87,344 | 61 | 4,442 | 3,491 |
| `if (!c) { .. } else {` | 1,893 | 990 | 960 | 1,223 | 18,919 |
| trailing `return;` | 1,069 | 965 | 426 | 2,031 | 7,440 |
| `new StringBuilder(` left | 365 | 308 | 210 | 1,923 | 2,057 |
| `this.m(` calls | 4,128 | 465 | 2,224 | 2,683 | 21,795 |
| `+ -k` / `- -k` | 671 | | | | 4,649 |
| adjacent duplicate `x = y;` | 68 | | | | 323 |

Labeled jumps by target (hink / mobywatel): `break` out of a labeled block 7,893 / 52,826; out of
an outer loop or switch 127 / 983; `continue` of an outer loop 57 / 249; a labeled jump whose
target is the innermost loop (label removable) 180 / 1,441. Labels sit on blocks 2,921 / 18,538,
on loops 95 / 596, on switches 6 / 33.

Labeled blocks by the number of statements after their last nested construct (the tail javac's
tail merging shared), hink / mobywatel: 0: 848 / 6,721; 1: 2,418 / 17,733; 2: 706 / 2,638;
3: 184 / 652; 4+: 207 / 658. A typical one (hink `g7/n`, from Kotlin
`if (prop) { ..; if (main is Delay) main else Default } else Default`):

```java
label0: {
    if (l.K("kotlinx.coroutines.main.delay", false)) {
        ..
        if (f02 instanceof o) {
            o2 = (o) f02;
            break label0;
        }
    }
    o2 = m.i;
}
```

Copying the one-statement tail back into the two fall-through paths gives the source's shape.

Other shapes seen: `fileOutputStream = fileOutputStream2;` repeated six times inside a try
region; `str.substring(0, 23 - a + -1)`; `!(num.intValue() <= 0 ? false : true)`;
`stop(); this.invalidateSelf();` in one method (own method unqualified, inherited framework
method qualified).
