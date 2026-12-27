#!/usr/bin/env python3
"""Checks the tap's reader of the firmware's wire (spec zr2q part A-iii, `sim_tap_wire_byte` in the tap patch) against bytes a real
firmware does not write on demand: a message cut off by a soft reset, control bytes, bytes that are not UTF-8, texts at and over the
limit. It takes the reader's own source out of the patched `firmware/grblhal-sim/src/driver.c` (between `#define MSG_TEXT_MAX` and
`static on_state_change_ptr`), compiles it with a stand-in for the event file that prints the lines it would write, feeds it the
bytes of each case and compares the lines. Needs the built tree (`scripts/build_grblhal.sh`) and `cc`; exit status 0 when all cases hold.

    python3 tests/support/tap_wire_check.py"""
import os
import subprocess
import sys
import tempfile

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
SOURCE = f"{ROOT}/firmware/grblhal-sim/src/driver.c"
FFFD = "�"

PRE = r'''
#include <stdio.h>
#include <stdint.h>
#include <stdbool.h>
#include <string.h>
#include <stdlib.h>
#include <pthread.h>
typedef struct { void *event_out_file; } A; A args = { (void *)1 };
static pthread_mutex_t event_lock = PTHREAD_MUTEX_INITIALIZER;
static uint64_t event_last_tick = 7, event_flushed_tick;
static int mode_on = 1;
static bool tool_touch_off_mode (void) { return mode_on; }
typedef struct { int (*atc_get_state)(void); } T;
struct { T tool; } hal = { { 0 } };
#define ATC_None 0
static void event_put (const char *l, size_t n) { fwrite(l, 1, n, stdout); }
#define fflush(x) 0
'''

POST = r'''
static void feed (const char *s, size_t n) { for(size_t i = 0; i < n; i++) sim_tap_wire_byte((uint8_t)s[i]); }
/* A case is read from stdin: "<hex bytes>" per line, "mode 0|1" switches the mode; each case ends with a line "--". */
int main (void) {
    char line[16384];
    while(fgets(line, sizeof line, stdin)) {
        if(strncmp(line, "mode ", 5) == 0) { mode_on = atoi(line + 5); continue; }
        if(strncmp(line, "--", 2) == 0) { puts("--"); continue; }
        uint8_t bytes[8192]; size_t n = 0;
        for(char *p = line; p[0] && p[1] && p[0] != '\n'; p += 2) { char h[3] = { p[0], p[1], 0 }; bytes[n++] = (uint8_t)strtol(h, NULL, 16); }
        feed((const char *)bytes, n);
    }
    return 0;
}
'''


def case(*chunks, mode=1):
    """The input of one case: the wire in chunks (each chunk is what one write brought)."""
    out = [f"mode {mode}"] + [c.hex() for c in chunks] + ["--"]
    return "\n".join(out) + "\n"


def texts(output):
    """The W lines of a case's output as bytes after `7 W `."""
    return [line[4:] for line in output if line.startswith(b"7 W")]


def main():
    source = open(SOURCE).read()
    begin, end = source.index("#define MSG_TEXT_MAX"), source.index("static on_state_change_ptr on_state_change;")
    with tempfile.TemporaryDirectory() as work:
        c_file = f"{work}/wire.c"
        open(c_file, "w").write(PRE + source[begin:end] + POST)
        subprocess.run(["cc", "-Wall", "-Werror", "-Wno-unused-function", "-Wno-unused-value", "-o", f"{work}/wire", c_file, "-lpthread"],
                       check=True)
        run = lambda data: texts(subprocess.run([f"{work}/wire"], input=data.encode(), capture_output=True, check=True).stdout.split(b"\n"))
        bad = []

        def check(name, data, want):
            got = run(data)
            want = [w.encode() if isinstance(w, str) else w for w in want]
            if got != want:
                bad.append(f"{name}: wanted {want!r}, got {got!r}")

        check("one message", case(b"[MSG:a]\r\n"), ["a"])
        check("two in one write, then an ok", case(b"[MSG:a]\r\n[MSG:b c ]\r\nok\r\n"), ["a", "b c "])
        check("an empty message is an empty text", case(b"[MSG:]\r\n"), [""])
        check("one message in pieces of every size", case(*[bytes([b]) for b in b"[MSG:in many pieces]\r\n"]), ["in many pieces"])
        check("a message cut by a reset is none, the next is whole",
              case(b"[MSG:partial text", b"\r\nGrblHAL 1.1f ['$' or '$HELP' for help]\r\n[MSG:after]\r\n"), ["after"])
        check("a cut message glued to the next is one wire line", case(b"[MSG:par", b"[MSG:whole]\r\n"), ["par[MSG:whole"])
        check("lines that are no message", case(b"<Idle|MPos:0>\r\n[PRB:1,2,3:1]\r\n[MSG:no end\r\nok\r\n"), [])
        check("a message cut between its CR and LF, then the banner's CRLF, is the whole text",
              case(b"[MSG:abc]\r", b"\r\nGrblHAL 1.1f ['$' or '$HELP' for help]\r\n"), ["abc"])
        check("a message cut between its CR and LF, then an LF, is the whole text", case(b"[MSG:abc]\r", b"\n"), ["abc"])
        check("a message needs its line end", case(b"[MSG:x]"), [])
        check("mode 0 writes none", case(b"[MSG:hidden]\r\n", mode=0), [])
        check("a lone carriage return is a character, not a line end", case(b"[MSG:a\rb]\r\n"), ["a" + FFFD + "b"])
        check("control bytes become one replacement character each", case(b"[MSG:a\x01\x09\x1b\x7fz]\r\n"), ["a" + FFFD * 4 + "z"])
        check("bytes that are not UTF-8", case(b"[MSG:\xff\xfe a \xc3 b]\r\n"), [FFFD * 2 + " a " + FFFD + " b"])
        check("valid UTF-8 stays", case("[MSG:grün € \U0001f600]\r\n".encode()), ["grün € \U0001f600"])
        check("C1 controls, U+2028, U+2029, surrogates, overlongs and too large code points are not text",
              case(b"[MSG:\xc2\x85\xe2\x80\xa8\xe2\x80\xa9\xed\xa0\x80\xc0\x80\xf4\x90\x80\x80]\r\n"),
              [FFFD * (2 + 3 + 3 + 3 + 2 + 4)])
        check("a text of 200 bytes is whole, 201 is cut at 200", case(b"[MSG:" + b"a" * 200 + b"]\r\n[MSG:" + b"b" * 201 + b"]\r\n"),
              ["a" * 200, "b" * 200])
        check("a wire line far over the limit keeps its start and is one line", case(b"[MSG:" + b"c" * 3000 + b"]\r\n"), ["c" * 200])
        check("a character is never cut by the limit", case(b"[MSG:" + "€".encode() * 70 + b"]\r\n"), ["€" * 66])
        check("a replacement character counts its three bytes", case(b"[MSG:" + b"\xff" * 70 + b"]\r\n"), [FFFD * 66])
    if bad:
        print("\n".join(bad))
        sys.exit(1)
    print("tap_wire_check: all cases hold")


main()
