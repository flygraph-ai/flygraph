---
name: flygraph
description: Store and query a local append-only graph with the flygraph 1.x CLI. Use when an agent records nodes, typed edges, claims, or event history in $CWD/.flygraph/.
license: MIT
compatibility: Requires the flygraph 1.x CLI on macOS, Linux, or Windows. Keep the store in $CWD/.flygraph/ or in an explicit --dir path on a local disk.
---

# flygraph

Flygraph is a general-purpose append-only graph. The program stores people, tasks, reviews, decisions, documents, and other records as nodes. The program stores relations as typed edges. The program writes an event log under `$CWD/.flygraph/`. Use `--dir PATH` to set a different store directory.

The program is not interactive. The program writes JSON on stdout by default. The program writes a JSON error object on stderr. A record, label, retire, acquire, or transfer write returns a log-assigned integer `id`. Use that integer `id` in later commands. `init` returns a status object. Keep each command as one process. Read the JSON object. Use the exit code to select the next action.

The examples below use `--now 1000` on a fresh store. The integer ids match that fresh-store order. On a live store, read each new `id` from stdout.

## Safe install and setup

Install the `flygraph` binary from a GitHub Release archive. Open `https://github.com/flygraph-ai/flygraph/releases`. Download the archive for the host and `SHA256SUMS.txt` from the same release.

Use these archive names for release `v1.2.0`:

| Host | Archive |
|---|---|
| Linux x86_64 GNU | `flygraph-v1.2.0-x86_64-unknown-linux-gnu.tar.gz` |
| Linux aarch64 GNU | `flygraph-v1.2.0-aarch64-unknown-linux-gnu.tar.gz` |
| Linux x86_64 MUSL | `flygraph-v1.2.0-x86_64-unknown-linux-musl.tar.gz` |
| Linux aarch64 MUSL | `flygraph-v1.2.0-aarch64-unknown-linux-musl.tar.gz` |
| macOS x86_64 | `flygraph-v1.2.0-x86_64-apple-darwin.tar.gz` |
| macOS aarch64 | `flygraph-v1.2.0-aarch64-apple-darwin.tar.gz` |
| Windows x86_64 | `flygraph-v1.2.0-x86_64-pc-windows-msvc.zip` |
| Windows aarch64 | `flygraph-v1.2.0-aarch64-pc-windows-msvc.zip` |

Put the archive and `SHA256SUMS.txt` in one directory. Verify the archive checksum before extract.

On Linux, run:

```
grep '  flygraph-v1.2.0-x86_64-unknown-linux-gnu.tar.gz' SHA256SUMS.txt > SHA256SUMS.local.txt
sha256sum -c SHA256SUMS.local.txt
```

On macOS, run:

```
grep '  flygraph-v1.2.0-aarch64-apple-darwin.tar.gz' SHA256SUMS.txt > SHA256SUMS.local.txt
shasum -a 256 -c SHA256SUMS.local.txt
```

On Windows, run the matching `sha256sum -c` command in a shell that provides `sha256sum`. On Windows PowerShell, run `Get-FileHash -Algorithm SHA256` on the archive and compare the hash to the matching line in `SHA256SUMS.txt`. Stop when the checksum check fails.

Extract a verified `.tar.gz` archive:

```
tar -xzf flygraph-v1.2.0-x86_64-unknown-linux-gnu.tar.gz
```

The unpacked program path is `./flygraph-v1.2.0-x86_64-unknown-linux-gnu/flygraph`.

Extract a verified `.zip` archive with the host unzip tool. The unpacked Windows program path is `.\flygraph-v1.2.0-x86_64-pc-windows-msvc\flygraph.exe`. The archive holds the `flygraph` executable, `LICENSE`, and `README.md`. Put the executable on `PATH`.

Confirm the program version:

```
flygraph --version
```

The program writes:

```
{"ok":true,"name":"flygraph","version":"1.2.0"}
```

Work in the project directory. Keep the store on a local disk. The default store directory is `.flygraph` in the current working directory.

Add this line to the project `.gitignore` file:

```
.flygraph/
```

Keep `.flygraph/` out of version control.

Create the store:

```
flygraph --now 1000 init
```

The program writes a status object. The object includes `dir`, `lastId`, `lastTime`, `now`, `effectiveTime`, and `formatVersion`. `status` and `store` are aliases. They return the same store metadata payload.

`--format text` on `status` and `store` writes `dir`, `lastId`, `lastTime`, `now`, `effectiveTime`, and `formatVersion 1`.

Use `--dir PATH` when the store must live outside `$CWD/.flygraph/`:

```
flygraph --dir ./store --now 1000 init
```

Stay inside the project directory. Use a relative `--dir` path or `$CWD/.flygraph/`. The later examples use the default `$CWD/.flygraph/` store.

## Vocabulary

Add each node kind and each edge kind before use:

```
flygraph --now 1000 vocab add person
flygraph --now 1000 vocab add task
flygraph --now 1000 vocab add depends
flygraph --now 1000 vocab add reviews
```

Each `vocab add` writes `{"ok":true,"id":N}`. On a fresh store after `init`, those ids are `2`, `3`, `4`, and `5`.

List live kinds:

```
flygraph --now 1000 vocab list
```

The program writes:

```
{"ok":true,"kinds":["person","task","depends","reviews"]}
```

## Nodes

Record a node:

```
flygraph --now 1000 node record person --value ada
flygraph --now 1000 node record task --value write-spec
```

On the fresh store above, those ids are `6` and `7`. A new node id is the event id of the record command. A second `node record` appends a new node. The command does not update an earlier node.

## Graph rule

Record a typed edge when one node refers to another node. This rule applies to dependency, review, governance, supersession, and ownership. Write the edge at once with `flygraph edge record` and the `src` id, the `dst` id, and the kind.

Do not hide a related node id in a JSON `--value` field. Do not hide a related node id in a naming convention. Put descriptive text in `--value`. Keep the related integer ids on the edge.

Bad pattern: `flygraph node record task --value {"phase":3}` stores the related id `3` inside `--value`.

Good pattern: record the node, then record `flygraph edge record SRC 3 depends` or another typed kind.

Use this two-command pattern after the referred node exists. Record the new node:

```
flygraph --now 1000 node record task --value review-spec
```

Record the edge from the new node to the referred node:

```
flygraph --now 1000 edge record 8 7 reviews
```

In that pair, node `8` reviews node `7`. Read the live `id` from each write. Use those live ids in the edge command.

## Read and label nodes

Read one live node:

```
flygraph --now 1000 node get 6
```

The program writes:

```
{"ok":true,"node":6,"kind":"person","value":"ada"}
```

List live nodes:

```
flygraph --now 1000 node list
```

Keep one kind. Repeat `--kind` to keep more than one kind. `--exclude-kind KIND` drops that kind. `--exclude-kind` wins over `--kind`. Help marks those flags as `[--kind KIND]...` and `[--exclude-kind KIND]...`:

```
flygraph --now 1000 node list --kind task
flygraph --now 1000 node list --kind task --exclude-kind note
```

`--limit N` keeps the first `N` matches. `--tail N` keeps the last `N` matches. Both keep ascending node-id order. JSON then includes `total` and `truncated`. `--ids-only` writes `ids` in place of `nodes`. `--format text --ids-only` writes one node id per line.

```
flygraph --now 1000 node list --limit 2
flygraph --now 1000 node ready --ids-only --tail 1
```

`node label` writes a new kind on the node. The new kind replaces the prior kind. Pass `--value` to keep or replace the value:

```
flygraph --now 1000 node label 7 task --value write-spec-v2
flygraph --now 1000 node get 7
```

The program writes:

```
{"ok":true,"node":7,"kind":"task","value":"write-spec-v2"}
```

Omit `--value` to set `value` to `null`:

```
flygraph --now 1000 node record person --value bob
flygraph --now 1000 node label 11 person
flygraph --now 1000 node get 11
```

The program writes:

```
{"ok":true,"node":11,"kind":"person","value":null}
```

Read stored rows for one node:

```
flygraph --now 1000 node history 7
```

## Edges

Record a typed edge from `src` to `dst`:

```
flygraph --now 1000 edge record 7 6 depends
```

On the fresh store above, that edge id is `13`. A new edge id is the event id of the record command. The `src` node depends on the `dst` node when the kind marks a blocker. Use the same `src` to `dst` direction when one task depends on another task.

Read one live edge:

```
flygraph --now 1000 edge get 13
```

The program writes:

```
{"ok":true,"edge":13,"src":7,"dst":6,"kind":"depends"}
```

List live edges with two live endpoints:

```
flygraph --now 1000 edge list
flygraph --now 1000 edge list --kind depends
```

Repeat `--kind` on `edge list` to keep more than one kind. Help marks that flag as `[--kind KIND]...`. `--strict` on `edge list` fails when a filter kind is unknown.

`edge label` writes a new kind on the edge. The new kind replaces the prior kind:

```
flygraph --now 1000 edge label 9 reviews
```

Read stored rows for one edge:

```
flygraph --now 1000 edge history 9
```

## Ready work

`node ready` returns live nodes that have no active claim. Bare `node ready` does not inspect edges. `--depends-on KIND` treats an edge of that kind as a blocker. The `src` node depends on the `dst` node. `edge record SRC DST KIND` means `SRC` is blocked while `DST` is active. A node is blocked when an active edge of a `--depends-on` kind has that node as `src` and an active node as `dst`. Help marks `--depends-on`, `--kind`, and `--exclude-kind` with `...` because those flags can repeat.

```
flygraph --now 1000 node ready --depends-on depends
flygraph --now 1000 node ready --depends-on depends --kind task
flygraph --now 1000 node ready --depends-on depends --exclude-kind person
```

Repeat `--depends-on`, `--kind`, or `--exclude-kind` to name more than one kind. `--kind` keeps ready nodes of that kind. `--exclude-kind` drops ready nodes of that kind. `--exclude-kind` wins over `--kind`. If `--dir` or `--format` is repeated, the exit code is 2 and the code is `repeatedFlag`.

A filter kind is known when the vocabulary registered that name. A retired kind stays known. A never-registered kind is unknown. By default an unknown filter kind keeps exit code 0. JSON then appends `unknownKinds`. `--format text` stdout stays unchanged. `--strict` fails with exit code 3 and code `notFound` when `unknownKinds` is not empty.

```
flygraph --now 1000 node ready --depends-on depends --strict
```

`node unclaimed` returns live nodes that have no active claim. `node unclaimed` does not inspect edges. `node unclaimed` accepts `--kind`, `--exclude-kind`, `--limit`, `--tail`, `--ids-only`, and `--strict`.

```
flygraph --now 1000 node unclaimed
flygraph --now 1000 node unclaimed --kind task --limit 5
```

## Claims

Acquire a lease with exactly one of `--expires-at MS` or `--ttl-ms MS`. `--expires-at MS` is Unix milliseconds. `--ttl-ms MS` adds `MS` to the write-lock `effectiveTime`.

```
flygraph --now 1000 claim acquire 7 agent-a --expires-at 5000
```

`--ttl-ms 4000` is the relative form of the same lease length on this fresh store:

```
flygraph --now 1000 claim acquire 7 agent-a --ttl-ms 4000
```

The program writes `{"ok":true,"id":N}`. That `id` is the claim id. On the fresh store above, that claim id is `15`.

List active leases:

```
flygraph --now 1000 claim list
```

Each claim has `eventId`, `claim`, `node`, `holder`, `status`, and `expiresAt`.

Transfer a lease to a new holder:

```
flygraph --now 1000 claim transfer 15 agent-b --expires-at 8000
```

`--ttl-ms` is the relative form of that transfer expiry.

`claim transfer` retires the old claim and writes a new claim. The new claim id is the transfer event id. The command writes that id in the stdout `id` field. On the fresh store above, the new claim id is `16`. Read the new id from stdout. Use the new id in later `claim retire` and `claim get` commands.

```
flygraph --now 1000 claim list
```

## Events and time

List each event id and event time:

```
flygraph --now 1000 event list
```

Use `--as-of ID` to read the state after event `ID`:

```
flygraph --now 1000 --as-of 8 node list
```

Write commands refuse `--as-of`. `--now MS` sets the clock to Unix milliseconds. `--now` has priority over `FLYGRAPH_NOW`. If `--now` is absent, `FLYGRAPH_NOW` sets the clock. If both are absent, the program uses the system clock.

```
FLYGRAPH_NOW=1000 flygraph clock
```

Use `--now` in tests.

## Output format and help

`--format json` is the default. `--format text` writes text on stdout:

```
flygraph --now 1000 --format text node list
flygraph --now 1000 --format text edge list
flygraph --now 1000 --format text status
flygraph --now 1000 --format text store
```

`status --format text` and `store --format text` write `formatVersion 1` with `dir`, `lastId`, `lastTime`, `now`, and `effectiveTime`.

Read the command list:

```
flygraph help --format text
```

Read one group:

```
flygraph node --help --format text
flygraph claim --help --format text
```

`flygraph help GROUP` writes the same group help. `flygraph help GROUP SUBCOMMAND` writes that subcommand.

## Exit codes

| Code | Meaning |
|---|---|
| 0 | The command succeeds. |
| 2 | The command line is not valid. |
| 3 | The store or the id is not found. The error `code` is `notFound`. `--strict` also uses this code when a filter kind is unknown. |
| 4 | A conflict occurs. Codes include `locked`, `nodeHeld`, and `claimExpired`. |
| 5 | An invariant fails. |
| 6 | A storage fault occurs. |

## Typed id diagnostics

On exit code 3, the error `code` is `notFound`. An id lookup writes `kind` as the expected entity type. `kind` is `store`, `node`, `edge`, `claim`, or `event`. `kind` is not a user vocabulary kind such as `person` or `task`. A `--strict` unknown-kind failure writes `unknownKinds` and omits `kind`.

If an id lookup or write fails for a minted id, the error object writes `actualType` beside `kind`. `actualType` is `genesis`, `vocab`, `retiredVocab`, `node`, `retiredNode`, `edge`, `retiredEdge`, `claim`, `retiredClaim`, or `event`.

`node`, `edge`, and `claim` apply to the canonical entity id. The canonical `vocab add` event id is `vocab` or `retiredVocab`. A `node label`, `edge label`, `vocab retire`, or other retire event id is `event`.

```
flygraph --now 1000 node get 2
```

On the fresh store above, id `2` is a vocab event. The program writes exit code 3. The stderr object includes `"actualType":"vocab"`. Use `actualType` to select the next command.

## Complete leased work

Complete leased work in this order:

```
flygraph --now 1000 claim list
flygraph --now 1000 claim retire 16
flygraph --now 1000 node retire 7
```

Read the live claim id from `claim list`. Retire that claim id. Then retire the node id when the node must leave the live set.

## Retire vocabulary, edges, and nodes

Retire a kind that new records must not use:

```
flygraph --now 1000 vocab add spare
flygraph --now 1000 vocab retire spare
flygraph --now 1000 vocab list
```

`vocab list` then omits `spare`.

Retire an edge:

```
flygraph --now 1000 edge retire 9
flygraph --now 1000 edge list
```

`edge list` omits a retired edge. `edge list` also omits an edge when `src` or `dst` is retired.

Retire a node when the node must leave the live set:

```
flygraph --now 1000 node retire 11
flygraph --now 1000 node list
```

`node get` on a retired node returns exit code 3.

## Agent workflow

1. Create the store with `flygraph init`.
2. Add each kind with `vocab add`.
3. Record nodes with `node record`.
4. Record a typed edge at once when a node refers to another node. Keep related ids on that edge.
5. Read work with `node ready --depends-on KIND`. Pass `--strict` to fail on an unknown filter kind.
6. Acquire a claim with `claim acquire NODE HOLDER` and exactly one of `--expires-at MS` or `--ttl-ms MS`.
7. Change node metadata with `node label`. Pass `--value` to keep a value.
8. Read the claim id with `claim list`.
9. Retire the claim with `claim retire CLAIM`.
10. Retire the node with `node retire NODE` when the node must leave the live set.
11. Use `--as-of` to read a prior event.
