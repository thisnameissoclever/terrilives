#!/usr/bin/env python3
"""Keeps the docs' own ids allocation-free and unique.

`docs/lessons-learned.md` and `docs/alpha-feel-notes.md` accrete one
entry per branch. Their ids used to be the next free integer, which is
an allocator every branch reads the same way: on 2026-08-01 three PRs
each appended what they believed was `[A-17]`, and the numeric series
had already collided once before that (two different `[L41]`s, main's
renumbered to `[L49]`). New ids are slugs instead, so there is nothing
to race for.

This script fails the build on the three ways that can still go wrong:

1. a NUMBERED id past the closed series - somebody reached for the
   counter again, and the next parallel branch will reach for the same
   number;
2. an id that merely STARTS with a number - `[L74-something]` is the
   same allocation wearing a slug's clothes;
3. the same id twice in one file - two branches picked the same slug,
   which `merge=union` would silently keep both of (see
   `.gitattributes`).

Fenced examples are skipped: both files show the format in a code
block, and reserving the id in an example against the first real entry
to use it would be a duplicate report for something that does not
exist.

Existing numbers never move: 60 files across the repo cite them.

Run with no arguments from the repository root. Exits non-zero and says
what to do on failure, so it reads the same in CI and in a terminal.
"""

from __future__ import annotations

from pathlib import Path
import re
import sys

ROOT = Path(__file__).resolve().parent

# The last number each series ever allocated - where the counter stood
# when the slug rule landed, which is the only thing that makes a close
# point meaningful. Anything above is a new entry reaching for the
# counter.
#
# These are frozen from here. The one legitimate reason to raise them is
# already spent: while this rule was in review, PR #35 merged an [L74]
# and an [A-25] that were authored before it existed, so the close moved
# to cover them rather than rewriting headings somebody had already
# merged and might cite.
CLOSED = {
    "docs/lessons-learned.md": ("L", 74),
    "docs/alpha-feel-notes.md": ("A", 25),
}

HEADING = re.compile(r"^#{2,3} \[([A-Z])-?([^\]]+)\]")
OPEN_FENCE = re.compile(r"^ {0,3}(`{3,}|~{3,})(.*)$")
CLOSE_FENCE = re.compile(r"^ {0,3}(`{3,}|~{3,})[ \t]*$")
ASCII_DIGITS = re.compile(r"[0-9]+")
SLUG = re.compile(r"[A-Za-z][A-Za-z0-9_-]*")


def key_of(letter: str, body: str) -> str:
    """The id, normalised so the two series' formats compare equal.

    The two files disagree, and both are internally consistent: every
    lesson is `[L73]` and every session is `[A-24]`. Because `HEADING`
    strips the optional hyphen after the letter, `[A-24]` and `[A24]`
    share the same `body` and collide as one duplicate. ASCII numeric ids
    also drop leading zeros so `[L01]` collides with `[L1]`. Only the KEY
    is normalised - messages quote the heading as written, or the line
    number they point at would not match what a reader greps for.
    """
    if ASCII_DIGITS.fullmatch(body):
        return f"{letter}{int(body)}"
    return f"{letter}{body}"


def check(path: str, prefix: str, closed: int, *, root: Path = ROOT) -> list[str]:
    problems: list[str] = []
    seen: dict[str, tuple[int, str]] = {}
    try:
        with (root / path).open(encoding="utf-8") as handle:
            lines = handle.readlines()
    except OSError as error:
        return [f"{path}: cannot be read ({error})"]

    # Both files SHOW the id format in a fenced example, and a fenced
    # example is not an id. Track the opening fence marker, length, and
    # line number under CommonMark section 4.5 so inline triple backticks
    # and nested shorter fences cannot throw off heading detection.
    fence: tuple[str, int, int] | None = None
    for number, line in enumerate(lines, start=1):
        if fence is None:
            opened = OPEN_FENCE.match(line)
            if opened is not None:
                marker, info = opened.groups()
                if marker[0] != "`" or "`" not in info:
                    fence = (marker[0], len(marker), number)
                    continue
        else:
            closed_fence = CLOSE_FENCE.match(line)
            if closed_fence is not None:
                marker = closed_fence.group(1)
                if marker[0] == fence[0] and len(marker) >= fence[1]:
                    fence = None
            continue
        match = HEADING.match(line)
        if match is None:
            continue
        letter, body = match.groups()
        if letter != prefix:
            continue
        written = line.strip().split("]", 1)[0].lstrip("# ") + "]"
        key = key_of(letter, body)

        if ASCII_DIGITS.fullmatch(body):
            value = int(body)
            # A historical id. Legal only from 1 up to the close, without leading zeros.
            if value > closed:
                problems.append(
                    f"{path}:{number}: {written} reaches for the counter, and "
                    f"the {prefix} series is closed at {closed}. Give the entry "
                    f"a slug instead - `## [{prefix}-what-it-is-about] ...` - so "
                    f"no other branch can pick the same id. The file's header "
                    f"says why."
                )
            elif value < 1 or body.startswith("0"):
                problems.append(
                    f"{path}:{number}: {written} is not a valid historical "
                    f"number. Only {prefix}1-{prefix}{closed} without leading "
                    f"zeros may use digits."
                )
        elif body and "0" <= body[0] <= "9":
            # Starts with a number but is not one: `[L74-something]`,
            # `[A-25-anything]`. Still an allocation from the counter,
            # wearing a slug's clothes, and the pure-digit test above
            # would wave it through.
            problems.append(
                f"{path}:{number}: {written} starts with a number. A new id is "
                f"a slug and begins with a LETTER; only the closed numeric "
                f"series ({prefix}1-{prefix}{closed}) may start with a digit. "
                f"Anything derived from a count is an allocation, which is what "
                f"the slug scheme exists to remove."
            )
        elif SLUG.fullmatch(body) is None:
            problems.append(
                f"{path}:{number}: {written} is not a valid slug id. Start "
                f"with an ASCII letter and use only ASCII letters, digits, "
                f"hyphens, or underscores."
            )

        if key in seen:
            first_line, first_written = seen[key]
            problems.append(
                f"{path}:{number}: {written} is already used at line "
                f"{first_line} (as {first_written}). Two branches picked the "
                f"same id; rename the newer one. Note that `merge=union` keeps "
                f"both sides of an overlapping append, so this is how a "
                f"duplicate arrives without a merge conflict."
            )
        else:
            seen[key] = (number, written)

    if fence is not None:
        problems.append(
            f"{path}:{fence[2]}: unclosed code fence hides the rest of the file "
            f"from id checks."
        )
    if not seen:
        problems.append(
            f"{path}: no {prefix} ids found at all, so this check is asserting "
            f"nothing. Has the heading format changed?"
        )
    return problems


def main(root: Path = ROOT) -> int:
    problems: list[str] = []
    for path, (prefix, closed) in CLOSED.items():
        problems.extend(check(path, prefix, closed, root=root))

    if problems:
        print("Documentation ids need a fix:\n", file=sys.stderr)
        for problem in problems:
            print(f"  {problem}\n", file=sys.stderr)
        return 1

    print("Documentation ids are unique and allocation-free.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
