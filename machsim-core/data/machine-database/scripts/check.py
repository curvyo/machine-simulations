#!/usr/bin/env python3
"""Checks every entry in data/machines/ against SCHEMA.md (schema 1). Standard library only.

Usage: python3 -I scripts/check.py [files...]   (default: all of data/machines/*.toml)
Exit 0 when every entry is valid; otherwise prints one line per problem as `file: field: why`.
The Curvyo app checks the same rules and is the authority; this script helps contributors.
"""
import pathlib
import re
import sys
import tomllib

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
import machines  # noqa: E402  (scripts/machines.py: variant combinations)

ROOT = pathlib.Path(__file__).resolve().parent.parent
ID = re.compile(r"^[a-z0-9-]{3,48}$")
CONTROLLER = re.compile(r"^[a-z0-9][a-z0-9-]{1,31}$")
SLUG = re.compile(r"^[a-z0-9][a-z0-9-]{0,31}$")
TOP = {"schema", "id", "name", "vendor", "status", "note", "sources", "variants", "machine", "laser", "cnc", "connection", "tool_change", "settings"}
SOURCE_KEYS = {"id", "title", "url"}


def number(v):
    return isinstance(v, (int, float)) and not isinstance(v, bool) and v >= 0


def pair(v):
    return isinstance(v, list) and len(v) == 2 and all(number(x) for x in v)


def triple(v):
    return isinstance(v, list) and len(v) == 3 and all(isinstance(x, (int, float)) and not isinstance(x, bool) for x in v)


def one_of(*names):
    return lambda v: v in names


TABLES = {
    "machine": {
        "kind": one_of("laser", "cnc"),
        "controller": lambda v: isinstance(v, str) and CONTROLLER.match(v) is not None,
        "work_area": lambda v: pair(v) and all(x > 0 for x in v),
        "max_speed": lambda v: number(v) and v > 0,
        "homing": lambda v: isinstance(v, bool),
    },
    "laser": {
        "optical_power_w": lambda v: number(v) and v > 0,
        "wavelength_nm": lambda v: number(v) and v > 0,
        "s_max": lambda v: number(v) and v > 0,
        "air_assist": lambda v: isinstance(v, bool),
    },
    "cnc": {
        "z_travel": lambda v: number(v) and v > 0,
        "spindle_rpm": lambda v: pair(v) and v[0] <= v[1],
        "table": lambda v: pair(v) and all(x > 0 for x in v),
    },
    "connection": {
        "transport": one_of("usb-serial", "tcp", "wifi"),
        "baud": lambda v: isinstance(v, int) and not isinstance(v, bool) and v > 0,
    },
    "tool_change": {
        "scenario": one_of("manual", "sensor", "plate", "changer"),
        "sensor": triple,
    },
}
SETTING = re.compile(r"^\$[0-9]{1,3}$")


def check(path):
    bad = []

    def say(field, why):
        bad.append(f"{path.name}: {field}: {why}")

    try:
        data = tomllib.loads(path.read_text(encoding="utf-8"))
    except (tomllib.TOMLDecodeError, UnicodeDecodeError) as err:
        return [f"{path.name}: -: not TOML ({err})"]

    for key in data.keys() - TOP:
        say(key, "unknown key")
    if data.get("schema") != 1:
        say("schema", "must be 1")
    if data.get("id") != path.stem or not ID.match(str(data.get("id", ""))):
        say("id", f"must equal the file name and match {ID.pattern}")
    for key in ("name", "vendor"):
        if not isinstance(data.get(key), str) or not data.get(key).strip():
            say(key, "required text")
    placeholder = data.get("status") == "placeholder"
    if "status" in data and not placeholder:
        say("status", "only \"placeholder\" is allowed; leave it out for a complete entry")
    if "note" in data and (not isinstance(data["note"], str) or not data["note"].strip()):
        say("note", "must be text")
    if placeholder and "note" not in data:
        say("note", "a placeholder says what is missing and why")

    sources = data.get("sources")
    ids = set()
    if not isinstance(sources, list) or not sources:
        say("sources", "at least one [[sources]] entry")
        sources = []
    for i, src in enumerate(sources):
        where = f"sources[{i}]"
        if not isinstance(src, dict):
            say(where, "must be a table")
            continue
        for key in src.keys() - SOURCE_KEYS:
            say(f"{where}.{key}", "unknown key")
        if not isinstance(src.get("id"), str) or not src["id"]:
            say(f"{where}.id", "required")
        elif src["id"] in ids:
            say(f"{where}.id", "duplicate")
        else:
            ids.add(src["id"])
        if not isinstance(src.get("title"), str) or not src.get("title"):
            say(f"{where}.title", "required")
        url = src.get("url")
        if src.get("id") != "own" and not (isinstance(url, str) and url.startswith("https://")):
            say(f"{where}.url", "required https URL")

    def sourced(field, value, valid):
        if not isinstance(value, dict) or set(value) != {"v", "src", "at"}:
            say(field, "must be { v, src, at }")
            return None
        if value["src"] not in ids:
            say(field, f"src '{value['src']}' names no source")
        if not isinstance(value["at"], str) or not value["at"].strip():
            say(field, "at must say where in the source")
        if valid is not None and not valid(value["v"]):
            say(field, f"value {value['v']!r} is not allowed")
        return value["v"]

    def tables(owner, prefix):
        found = None
        for table, keys in TABLES.items():
            body = owner.get(table)
            if body is None:
                continue
            if not isinstance(body, dict):
                say(prefix + table, "must be a table")
                continue
            for key, value in body.items():
                if key not in keys:
                    say(f"{prefix}{table}.{key}", "unknown key")
                    continue
                v = sourced(f"{prefix}{table}.{key}", value, keys[key])
                if table == "machine" and key == "kind":
                    found = v
        settings = owner.get("settings", {})
        if not isinstance(settings, dict):
            say(prefix + "settings", "must be a table")
            settings = {}
        for key, value in settings.items():
            if not SETTING.match(key):
                say(f"{prefix}settings.{key}", "must look like $110")
            sourced(f"{prefix}settings.{key}", value, number)
        return found

    kind = tables(data, "")

    variants = data.get("variants", [])
    if not isinstance(variants, list):
        say("variants", "must be [[variants]]")
        variants = []
    variant_ids = set()
    for i, variant in enumerate(variants):
        where = f"variants[{i}]"
        if not isinstance(variant, dict):
            say(where, "must be a table")
            continue
        for key in variant.keys() - machines.VARIANT_KEYS:
            say(f"{where}.{key}", "unknown key")
        for key in ("axis", "id"):
            if not isinstance(variant.get(key), str) or not SLUG.match(variant[key]):
                say(f"{where}.{key}", "required, lower case a-z 0-9 -")
        if variant.get("id") in variant_ids:
            say(f"{where}.id", "duplicate")
        variant_ids.add(variant.get("id"))
        if not isinstance(variant.get("name"), str) or not variant["name"].strip():
            say(f"{where}.name", "required text")
        if "kind" in variant.get("machine", {}):
            say(f"{where}.machine.kind", "the kind is the same for every variant")
        tables(variant, where + ".")
    if any(len(group) < 2 for _, group in machines.axes(data)):
        say("variants", "every axis needs at least two variants (name the plain one too, e.g. no extension)")

    machine = data.get("machine")
    if not isinstance(machine, dict):
        say("machine", "required table")
    else:
        if "kind" not in machine:
            say("machine.kind", "required")
        if not placeholder and not bad:
            combos = machines.combinations(data)
            for combo_id, _, combo in combos:
                if "controller" not in combo.get("machine", {}):
                    say("machine.controller", "required" if combo_id == data["id"] else f"unknown for combination {combo_id}")
            if not any("work_area" in combo.get("machine", {}) for _, _, combo in combos):
                say("machine.work_area", "required (in the base or in a variant)")
    if "laser" in data and kind != "laser":
        say("laser", "only for kind = laser")
    if ("cnc" in data or "tool_change" in data) and kind != "cnc":
        say("cnc", "[cnc] and [tool_change] only for kind = cnc")
    return bad


def main(argv):
    files = [pathlib.Path(a) for a in argv] or sorted((ROOT / "data" / "machines").glob("*.toml"))
    bad = [line for path in files for line in check(path)]
    for line in bad:
        print(line)
    print(f"{len(files)} entries, {len(bad)} problems")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
