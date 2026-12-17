"""Expands an entry with [[variants]] into its combinations (one variant per axis). Standard library only.

Used by check.py, lightburn.py and the Curvyo website. A combination is the base entry with the chosen variants'
values laid over it. When two chosen variants state different values for the same key, that key is unknown for the
combination and is left out: nothing is guessed.
"""
import copy
import itertools

VALUE_TABLES = ("machine", "laser", "cnc", "connection", "tool_change", "settings")
VARIANT_KEYS = {"axis", "id", "name", *VALUE_TABLES}


def axes(entry):
    """[(axis name, [variant, ...])] in the order the axes first appear in the file."""
    order = {}
    for variant in entry.get("variants", []):
        order.setdefault(variant.get("axis"), []).append(variant)
    return list(order.items())


def combinations(entry):
    """[(combination id, combination name, entry dict without variants)]; one item for an entry without variants."""
    return [(i, n, c) for i, n, c, _ in expand(entry)]


def unknown(entry):
    """{combination id: {(table, key), ...}} of values left out because two chosen variants disagree."""
    return {i: u for i, _, _, u in expand(entry)}


def expand(entry):
    """[(combination id, name, entry dict, {(table, key) left out because variants disagree})]."""
    base = {k: v for k, v in entry.items() if k != "variants"}
    groups = axes(entry)
    if not groups:
        return [(entry["id"], entry["name"], base, set())]
    result = []
    for chosen in itertools.product(*(variants for _, variants in groups)):
        combo = copy.deepcopy(base)
        seen = {}
        for variant in chosen:
            for table in VALUE_TABLES:
                for key, value in variant.get(table, {}).items():
                    place = (table, key)
                    if place in seen and seen[place] is not None and seen[place]["v"] != value["v"]:
                        seen[place] = None   # two variants disagree: unknown for this combination
                    elif place not in seen:
                        seen[place] = value
        conflicts = {place for place, value in seen.items() if value is None}
        for (table, key), value in seen.items():
            if value is None:
                combo.get(table, {}).pop(key, None)
            else:
                combo.setdefault(table, {})[key] = value
        combo["id"] = "--".join([entry["id"], *(v["id"] for v in chosen)])
        combo["name"] = f"{entry['name']} ({', '.join(v['name'] for v in chosen)})"
        result.append((combo["id"], combo["name"], combo, conflicts))
    return result
