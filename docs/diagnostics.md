# Diagnostics reference

`harness check` prints one block per diagnostic:

```text
error   E061 cable C1: bend at route point 1 (turn 90°) fits radius 20.0 mm but needs 24.0 mm
        at: C1
        hint: Lengthen the segments on both sides of point 1 or reduce the turn; a 24.0 mm radius needs 24.0 mm of tangent length per side.
0 error(s), 0 warning(s), 0 info
```

- **Errors** block `build` and `render` (exit code 1). Fix all errors first.
- **Warnings** do not block output but should be reviewed.
- **Info** notes optional observations (unused cavities, uncovered bundles).
- `--json` returns `{ok, errors, warnings, infos, diagnostics: [{severity, code, message, entity?, hint?}]}`.

## Errors

| Code | Meaning | How to fix |
|---|---|---|
| `E010` | A connector instance names a part that is not in the library. | Add the part to the library or pick an existing id (`harness parts --kind connectors`). |
| `E011` | A wire names a wire type not in the library. | Use an existing id (`harness parts --kind wires`). |
| `E012` | A cable names a covering not in the library. | Use an existing covering id (`harness parts --kind coverings`). |
| `E013` | A connector part is malformed: cavity labels count differs from `cavities`, or `rows: 0`. | Fix the library entry. |
| `E014` | A default is out of range: allowances/tolerance `< 0`, `bend_radius_factor <= 0`, `fill_factor` outside 0.05–0.95, `round_up_mm <= 0`, `twist_lay_factor <= 0`. | Use sensible positive values. |
| `E015` | `units` is not `mm`. | Set `units: mm`; the library is in millimetres. |
| `E016` | A cable names a `shield` that is not in `library.shields`. | Use an existing shield id (`harness parts --kind shields`) or add it to the library. |
| `E017` | A wire or cable names a `label_part` that is not in `library.labels`. | Use an existing label id (`harness parts --kind labels`) or add it to the library. |
| `E018` | A cable names a `part` that is not in `library.cables`, or the cable part is malformed (e.g. non-positive jacket OD or conductor count). | Use an existing cable part id (`harness parts --kind cables`) or fix the library entry. |
| `E020` | A wire endpoint is not in `CONNECTOR.CAVITY` form or a declared splice id. | Write e.g. `J1.3`, `J1.A1` or a splice id such as `S1`. |
| `E021` | A wire endpoint references a connector that is not defined. | Define it under `connectors:` or correct the id. |
| `E022` | The cavity label does not exist on that connector. | Use one of the listed cavities. |
| `E023` | Two wires use the same connector cavity. | Move one wire to a free cavity. |
| `E030` | A connector names a `mate` that does not exist. | Define the mate or remove `mate`. |
| `E031` | `mate` is not symmetric: A names B but B does not name A. | Make `mate` reciprocal or remove it. |
| `E032` | The two connector parts are not listed as mating parts in the library. | Choose the correct plug/receptacle pair or update `mating` in the library. |
| `E033` | Mated connectors have different cavity counts. | Pair equal-cavity parts. |
| `E040` | A wire's `cable:` is unknown, or its endpoints match no cable. | Add the cable between those connectors/splices or correct `cable:`. |
| `E041` | A wire could belong to several cables. | Set `cable: C1` explicitly on the wire. |
| `E042` | A cable's `from` or `to` is neither a defined connector nor a defined splice. | Define the connector/splice or fix the id. |
| `E043` | A cable has no usable geometry: no route, `length_mm`, or anchors; route has fewer than two distinct points; or zero length. | Give `route: [[x,y], ...]` with distinct points, or `length_mm`, or `at` on both ends. |
| `E044` | A cable route endpoint is more than 0.5 mm from the connector or splice `at` position, or an endpoint with no `at` is used by cables at different positions. | Make the route start/end match `at` (or remove `at` to derive it). |
| `E045` | A wire explicitly assigned to a cable has endpoints not matching that cable's `from`/`to`. | Correct `cable:` or the wire endpoints. |
| `E046` | A cable `end_allowance_mm` is negative. | Use `>= 0`. |
| `E050` | Wire AWG is outside the connector's `wire_range` or its terminal's `wire_range`. | Use a wire in the accepted AWG range or change the connector/terminal. |
| `E051` | The connector seal does not accept the wire's AWG or insulation OD. | Use a compatible seal in the library or a different wire. |
| `E052` | Wire colour is not offered by its wire type. | Pick one of the listed colours. |
| `E053` | Wire current exceeds the wire type's continuous current rating in a bundle. | Use a heavier wire or lower the net/wire current. |
| `E060` | Bundle OD does not fit inside the covering's `id_mm`. | Larger covering, thinner/fewer wires, or lower `fill_factor`. |
| `E061` | A bend in the route is too tight: the largest fitting fillet radius is smaller than `required_bend_radius_mm`. | Lengthen the segments around the bend, reduce the turn angle, or choose a more flexible covering. The hint gives the needed tangent length. |
| `E062` | A twist group names a wire that does not exist or is not in that cable. | List only wire ids belonging to the cable under `twists:`. |
| `E063` | A twist group has fewer than two wires, or its `lay_mm` is `<= 0`. | Give at least two wires, and a positive lay (or omit `lay_mm` to use `twist_lay_factor × group OD`). |
| `E064` | A wire is listed in more than one twist group. | Assign each wire to exactly one group. |
| `E065` | A cable `drain` names a wire that does not exist or is not in that cable. | Point `drain:` at a wire of the same cable (typically the shield drain). |
| `E066` | The drain wire is also in a twist group. | Keep the drain straight; remove it from `twists:`. |
| `E067` | A `core:` assignment is invalid: non-numeric, out of range for the cable part, duplicated, or used on a wire not in a multi-core cable. | Give each wire of a multi-core cable a unique 1-based `core` between 1 and the part conductor count. |
| `E068` | A wire in a multi-core cable is missing `core`, has an AWG that differs from the cable part, or names a colour the core does not offer. | Set `core: N`; omit `wire:` or use a matching wire type; omit `color:` to take the core colour or match one offered by the part. |
| `E071` | A declared cable `length_mm` differs from the route length by more than 0.5 mm. | Remove `length_mm` or fix the route (it is only an auto-route fallback). |
| `E072` | A wire endpoint names an unknown splice id. | Declare the splice under `splices:` or fix the endpoint. |
| `E073` | A splice id conflicts with a connector id, a cable connects a node to itself, or a splice connects fewer than two cables. | Rename one of the ids, join two different nodes, or attach at least two cable segments to the splice. |
| `E090` | The project has no wires. | Add wires under `wires:`. |

## Warnings

| Code | Meaning | Suggested action |
|---|---|---|
| `W004` | Wire cut length is under 50 mm. | Confirm the connectors really sit that close. |
| `W005` | A cable with a route has no wires assigned. | Add wires or remove the cable. |
| `W006` | Bundle OD uses more than 90% of the covering's inner diameter. | Check assembly feasibility or use a larger covering. |
| `W007` | Two or more wires share the same label. | Give each wire a unique label for marking. |
| `W008` | A wire uses a net that is not declared under `nets:` (when `nets:` is non-empty). | Declare the net or fix the name. |
| `W009` | A twist lay is tighter than `2 × group OD`. | Use a longer lay (higher `twist_lay_factor` or explicit `lay_mm`) unless a tight twist is intended. |
| `W010` | A cable has a `drain` but no `shield`. | Add a `shield:` or remove the drain. |
| `W011` | A connector is not used by any wire and has no mate. | Remove it or wire it up. |
| `W012` | A splice has no wire endpoints, or only one wire on a net at that splice. | Terminate at least two wires on the same net at the splice, or remove it. |
| `E054` | Wire current exceeds the connector part's `current_rating_a` (emitted as a warning). | Use a higher-rated connector or lower the current. |

## Info

| Code | Meaning |
|---|---|
| `I001` | A connector has cavities not used by any wire. |
| `I002` | A multi-wire cable has no covering; reports the computed bundle OD. Suppressed for multi-core cable parts (their jacket sets the OD). |
| `I003` | A multi-core cable has cores not assigned to any wire. |
