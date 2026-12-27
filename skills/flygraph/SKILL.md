---
name: flygraph
description: Coordinate agent state through a local event-sourced ledger whose projected view is a typed, leased directed multigraph (flygraph 2.x CLI). Use when an agent records multi-kind nodes, typed edges, expiring claims, or event history in $CWD/.flygraph/.
license: MIT
compatibility: Requires the flygraph 2.x CLI on macOS, Linux, or Windows. Keep the store in $CWD/.flygraph/ or in an explicit --dir path on a local disk.
---

# flygraph

Flygraph is not a mutable graph database. It is an event-sourced coordination ledger whose canonical projection is a typed, leased directed multigraph. The source of truth is an append-only event log under `$CWD/.flygraph/` (or `--dir PATH`). Every node, kind, edge, and claim you read is derived by folding that log — nothing is updated in place.

The program stores people, tasks, reviews, decisions, documents, and other records as nodes. A live node can hold many kinds. Each kind can hold one value. Relations are recorded as typed edges.

The program is not interactive. The program writes JSON on stdout by default. The program writes a JSON error object on stderr. A create, set-kind, unset-kind, retire, acquire, or transfer write returns a log-assigned integer `id`. Use that integer `id` in later commands. `init` returns a status object. Keep each command as one process. Read the JSON object. Use the exit code to select the next action.

The examples below use `--now 1000` on a fresh store. The integer ids match that fresh-store order. On a live store, read each new `id` from stdout.

## Mental model

- **Headless Turing machine — you are the head, the ledger is the tape.** Flygraph has no built-in traversal engine, query language, scheduler, or daemon. Its 12-operation algebra is deliberately not Turing complete; every write and replay terminates deterministically. You provide the traversal, reasoning, and control flow. The ledger provides durable, shared state.
- **Express through the vocabulary, never bend the spine.** The 12 ops (`vocab`, `node`, `edge`, `claim`) are specified and proved in Lean, and the program is tested against that specification. Do not put a node id or an owner in a `--value`. Record a typed edge or a claim instead. `node ready` reads kinds and edges and does not read values, so put state that `node ready` or another agent must act on in a kind. Model your domain with `vocab add`, multi-kind nodes (`node set-kind`), typed edges (`edge record`), and expiring leases (`claim acquire`).
- **History is append-only.** Retiring a node, edge, kind, or claim appends a new event rather than deleting state. Nodes, kinds, and edges stay readable with `--as-of ID` and `event list`. Pass `--now` with `--as-of` to read leases as they were at that time.

## Safe install and setup

Install the `flygraph` binary from a GitHub Release archive. Open `https://github.com/flygraph-ai/flygraph/releases`. Download the archive for the host and `SHA256SUMS.txt` from the same release.

Use these archive names for release `v2.1.1`:

| Host | Archive |
|---|---|
| Linux x86_64 GNU | `flygraph-v2.1.1-x86_64-unknown-linux-gnu.tar.gz` |
| Linux aarch64 GNU | `flygraph-v2.1.1-aarch64-unknown-linux-gnu.tar.gz` |
| Linux x86_64 MUSL | `flygraph-v2.1.1-x86_64-unknown-linux-musl.tar.gz` |
| Linux aarch64 MUSL | `flygraph-v2.1.1-aarch64-unknown-linux-musl.tar.gz` |
| macOS x86_64 | `flygraph-v2.1.1-x86_64-apple-darwin.tar.gz` |
| macOS aarch64 | `flygraph-v2.1.1-aarch64-apple-darwin.tar.gz` |
| Windows x86_64 | `flygraph-v2.1.1-x86_64-pc-windows-msvc.zip` |
| Windows aarch64 | `flygraph-v2.1.1-aarch64-pc-windows-msvc.zip` |

Put the archive and `SHA256SUMS.txt` in one directory. Verify the archive checksum before extract.

On Linux, run:

```
grep '  flygraph-v2.1.1-x86_64-unknown-linux-gnu.tar.gz' SHA256SUMS.txt > SHA256SUMS.local.txt
sha256sum -c SHA256SUMS.local.txt
```

On macOS, run:

```
grep '  flygraph-v2.1.1-aarch64-apple-darwin.tar.gz' SHA256SUMS.txt > SHA256SUMS.local.txt
shasum -a 256 -c SHA256SUMS.local.txt
```

On Windows, run the matching `sha256sum -c` command in a shell that provides `sha256sum`. On Windows PowerShell, run `Get-FileHash -Algorithm SHA256` on the archive and compare the hash to the matching line in `SHA256SUMS.txt`. Stop when the checksum check fails.

Extract a verified `.tar.gz` archive:

```
tar -xzf flygraph-v2.1.1-x86_64-unknown-linux-gnu.tar.gz
```

The unpacked program path is `./flygraph-v2.1.1-x86_64-unknown-linux-gnu/flygraph`.

Extract a verified `.zip` archive with the host unzip tool. The unpacked Windows program path is `.\flygraph-v2.1.1-x86_64-pc-windows-msvc\flygraph.exe`. The archive holds the `flygraph` executable, `LICENSE`, and `README.md`. Put the executable on `PATH`.

Confirm the program version:

```
flygraph --version
```

The program writes:

```
{"ok":true,"name":"flygraph","version":"2.1.1"}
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

`--format text` on `status` and `store` writes `dir`, `lastId`, `lastTime`, `now`, `effectiveTime`, and `formatVersion 2`.

Use `--dir PATH` when the store must live outside `$CWD/.flygraph/`:

```
flygraph --dir ./store --now 1000 init
```

Stay inside the project directory. Use a relative `--dir` path or `$CWD/.flygraph/`. The later examples use the default `$CWD/.flygraph/` store.

A normal version 2 open does not read a version 1 log. The error code is `badVersion`. The hint names `export-v1`. Version 2 does not open a 0.x `flygraph.db` store. `status` then returns `notFound` with a legacy hint that names `docs/guide.md`. `init` refuses that directory with `legacyStore`. `--version` writes JSON.

To migrate a version 1 store, run `flygraph --dir OLD export-v1`. Create the new store with `--now` equal to `genesisTime`. Send `ops` to `batch --replay`. The command does not change the version 1 log. If a version 1 event has no lossless version 2 form, `export-v1` fails with `emptyKind` or `edgeExists` and writes `expectedSeq`.

To migrate a 0.2.0 store, keep the 0.2.0 program and run `event list`. Map each event to one version 2 batch op. Use the old node id as `key` on the first `createNode`. Put `time` equal to `recorded_at` times 1000 on each op. Create the new store with `--now` equal to the first `time`. Send the ops to `batch --replay`. Read the full recipe in `docs/guide.md`.

## Vocabulary

Add each node kind and each edge kind before use:

```
flygraph --now 1000 vocab add person
flygraph --now 1000 vocab add task
flygraph --now 1000 vocab add depends
flygraph --now 1000 vocab add reviews
flygraph --now 1000 vocab add answered
```

Each `vocab add` writes `{"ok":true,"id":N}`. On a fresh store after `init`, those ids are `2`, `3`, `4`, `5`, and `6`.

An empty kind is `emptyKind`.

List live kinds:

```
flygraph --now 1000 vocab list
```

The program writes:

```
{"ok":true,"kinds":["person","task","depends","reviews","answered"]}
```

## Multiple subgraphs in one store

One `.flygraph/` ledger can hold more than one logical subgraph.

These commands use a separate store so the later tutorial ids stay unchanged. Register every node kind and every edge kind before use:

```
flygraph --dir ./subgraphs --now 1000 init
flygraph --dir ./subgraphs --now 1000 vocab add task
flygraph --dir ./subgraphs --now 1000 vocab add scope
flygraph --dir ./subgraphs --now 1000 vocab add alpha:depends
flygraph --dir ./subgraphs --now 1000 vocab add beta:depends
```

Give each node a namespaced key of the form `<scope>:<name>`:

```
flygraph --dir ./subgraphs --now 1000 node create --key alpha:task-1 --kind scope --value alpha --kind task
flygraph --dir ./subgraphs --now 1000 node create --key alpha:task-2 --kind scope --value alpha --kind task
flygraph --dir ./subgraphs --now 1000 node create --key beta:task-1 --kind scope=beta --kind task
flygraph --dir ./subgraphs --now 1000 node create --key beta:task-2 --kind scope=beta --kind task
```

`--kind KIND=VALUE` sets that kind value on create.

A per-subgraph kind also works: `--kind alpha-task`. Register that kind with `vocab add` before use.

Read the nodes of one subgraph with the node list filters:

```
flygraph --dir ./subgraphs --now 1000 node list --kind scope --value alpha
flygraph --dir ./subgraphs --now 1000 node list --value alpha --value-kind scope
```

`edge list --kind KIND` filters by edge kind on the whole store. `edge list --kind depends` returns `depends` edges from every subgraph.

To keep edges inside one subgraph, record a namespaced edge kind and list that kind:

```
flygraph --dir ./subgraphs --now 1000 edge record --src-key alpha:task-1 --dst-key alpha:task-2 alpha:depends
flygraph --dir ./subgraphs --now 1000 edge record --src-key beta:task-1 --dst-key beta:task-2 beta:depends
flygraph --dir ./subgraphs --now 1000 edge list --kind alpha:depends
flygraph --dir ./subgraphs --now 1000 edge list --src-key alpha:task-1
```

`--src-key KEY` and `--dst-key KEY` keep edges whose endpoints have those keys.

`event list`, `node ready`, and `batch --expect-last-id` operate on the whole store.

Use a separate `--dir` store when two subgraphs need independent write contention or history isolation.

## Nodes

Create a node:

```
flygraph --now 1000 node create --kind person --value ada
flygraph --now 1000 node create --kind task --value write-spec
```

On the fresh store above, those ids are `7` and `8`. A new node id is the event id of the create command. A second `node create` appends a new node. Extra `--kind` flags write later event ids.

Pass `--key KEY` when a later command must find the node without the integer id:

```
flygraph --now 1000 node create --key q1 --kind task --kind answered --value write-spec
```

`--kind KIND=VALUE` sets that kind value. Repeat `--kind` to write more than one kind. A live node may later hold zero kinds after `unset-kind`.

A value that starts with `--` needs `--value=--TEXT`. For a large or multiline value, use `--value-file PATH` or `--value-file -`. `--value-file` keeps a trailing newline. `--value TEXT` does not add a newline. To store text without a trailing newline, omit that newline from the file or pass `--value TEXT`.

## Typed edge rule

Record a typed edge when one node refers to another node. This rule applies to dependency, review, governance, supersession, and ownership. Write the edge at once with `flygraph edge record` and the `src` id, the `dst` id, and the kind.

Do not hide a related node id in a JSON `--value` field. Do not hide a related node id in a naming convention. Put descriptive text in `--value`. Keep the related integer ids on the edge.

Bad pattern: `flygraph node create --kind task --value {"phase":3}` stores the related id `3` inside `--value`.

Good pattern: create the node, then record `flygraph edge record SRC 3 depends` or another typed kind.

Use this two-command pattern after the referred node exists. Create the new node:

```
flygraph --now 1000 node create --kind task --value review-spec
```

On the fresh store above, the `--key q1` create writes ids `9` and `10`, and this create writes id `11`.

Record the edge from the new node to the referred node:

```
flygraph --now 1000 edge record 11 8 reviews
```

In that pair, node `11` reviews node `8`. Read the live `id` from each write. Use those live ids in the edge command.

A second live edge with the same `src`, `dst`, and kind is `edgeExists`.

## Read and set node kinds

Read one live node:

```
flygraph --now 1000 node get 7
flygraph --now 1000 node get --key q1
```

The program writes `node`, `key`, and `kinds`. Each kinds item has `kind` and `value`.

A missing `--key` returns exit code 3. The error object writes `"kind":"key"` and the requested key. The error object does not write `"id":0`. A retired key returns the key, the retired node id, and `"actualType":"retiredNode"`.

`--key` is valid on `node create`, `node get`, `node list`, `node set-kind`, `node unset-kind`, `node retire`, and `node history`. `--key KEY` on a write or history command names the node in place of the positional id. `--key` and a positional id together are `exclusiveFlag`. `node history --key KEY` reads a live key or a retired key. A missing key returns exit code 3 without `"id":0`. A retired key on a write returns the retired node id and `"actualType":"retiredNode"`. `--src-key KEY` and `--dst-key KEY` name edge endpoints. `--node-key KEY` names a claim node. `--key` on `edge record` or `claim acquire` returns `unexpectedFlag`.

List live nodes:

```
flygraph --now 1000 node list
```

Keep nodes that have every named kind with `--all-of`. Keep nodes that have one named kind with `--kind`. `--exclude-kind KIND` drops that kind. `--exclude-kind` wins over `--kind`. `--value TEXT` keeps nodes whose value equals that text. `--value-kind KIND` limits that match to one kind. `--key KEY` keeps the live node with that key.

```
flygraph --now 1000 node list --kind task
flygraph --now 1000 node list --all-of task --all-of answered
flygraph --now 1000 node list --value write-spec --value-kind task
```

`--limit N` keeps the first `N` matches. `--tail N` keeps the last `N` matches. Both keep ascending node-id order. JSON then includes `total` and `truncated`. `--ids-only` writes `ids` in place of `nodes`. `--format text --ids-only` writes one node id per line.

`node set-kind` appends one kind event. Other live kinds stay on the node. Pass `--kind KIND[=VALUE]` or `--value` to set that kind value:

```
flygraph --now 1000 node set-kind 8 --kind task --value write-spec-v2
flygraph --now 1000 node set-kind --key q1 --kind answered
flygraph --now 1000 node set-kind 8 --kind answered
flygraph --now 1000 node set-kind 8 --kind task=write-spec-v2
```

`node unset-kind` appends an unset event for one kind. The live projection then omits that kind:

```
flygraph --now 1000 node unset-kind 8 --kind answered
```

If the node does not have that kind, the code is `nodeKindNotPresent`.

Read stored rows for one node:

```
flygraph --now 1000 node history 8
flygraph --now 1000 node history --key q1
```

## Edges

Record a typed edge from `src` to `dst`:

```
flygraph --now 1000 edge record 8 7 depends
flygraph --now 1000 edge record --src-key q1 7 depends
```

A new edge id is the event id of the record command. The `src` node depends on the `dst` node when the kind marks a blocker. Use the same `src` to `dst` direction when one task depends on another task.

Read one live edge:

```
flygraph --now 1000 edge get EDGE
```

List live edges with two live endpoints:

```
flygraph --now 1000 edge list
flygraph --now 1000 edge list --kind depends
flygraph --now 1000 edge list --src 8 --dst 7
flygraph --now 1000 edge list --src-key q1
```

Repeat `--kind` on `edge list` to keep more than one kind. `--src` and `--dst` keep matching endpoints. `--strict` on `edge list` fails when a filter kind is unknown. `--limit N` keeps the first `N` matches. `--tail N` keeps the last `N` matches. Both keep ascending edge-id order. JSON then includes `total` and `truncated`. `--ids-only` writes `ids` in place of `edges`. `--format text --ids-only` writes one edge id per line.

`edge label` appends a new kind event on the edge. The live kind is the new kind. The prior kind stays readable with `edge history`.

Read stored rows for one edge:

```
flygraph --now 1000 edge history EDGE
```

## Ready work

`node ready` returns live nodes that have no active claim. Bare `node ready` treats every active edge kind as a blocker. This rule differs from version 0.2.0 and from version 1.x. In those versions, bare `node ready` did not inspect edges. Pass `--depends-on KIND` to treat only that edge kind as a blocker. The `src` node depends on the `dst` node. An active edge blocks `src` when `--depends-on` is empty or contains that edge kind, `dst` is live, and `dst` has no `--done-kind`.

`--done-kind answered` lets a live node with kind `answered` unblock dependants. The finished node stays readable with `node get`.

```
flygraph --now 1000 node ready --depends-on depends
flygraph --now 1000 node ready --depends-on depends --done-kind answered --kind task
flygraph --now 1000 node ready --all-of task --exclude-kind person
```

Repeat `--depends-on`, `--done-kind`, `--all-of`, `--kind`, or `--exclude-kind` to name more than one kind. `--kind` keeps ready nodes of that kind. `--exclude-kind` drops ready nodes of that kind. `--exclude-kind` wins over `--kind`.

A filter kind is known when the vocabulary registered that name. A retired kind stays known. A never-registered kind is unknown. By default an unknown filter kind keeps exit code 0. JSON then appends `unknownKinds`. `--format text` stdout stays unchanged. When `--format text` is active and `unknownKinds` is not empty, the program writes a warning on stderr. The warning lists the unknown kinds and names `--strict`. `--strict` fails with exit code 3 and code `notFound` when `unknownKinds` is not empty.

`node unclaimed` returns live nodes that have no active claim. `node unclaimed` does not inspect edges. `node unclaimed` accepts `--all-of`, `--kind`, `--exclude-kind`, `--limit`, `--tail`, `--ids-only`, and `--strict`.

## Claims

Acquire a lease with exactly one of `--expires-at MS` or `--ttl-ms MS`. `--expires-at MS` is Unix milliseconds. `--ttl-ms MS` adds `MS` to the write-lock `effectiveTime`.

```
flygraph --now 1000 claim acquire 8 agent-a --expires-at 5000
flygraph --now 1000 claim acquire --node-key q1 agent-a --ttl-ms 1000
```

The program writes `{"ok":true,"id":N}`. That `id` is the claim id.

List active leases:

```
flygraph --now 1000 claim list
flygraph --now 1000 claim list --node 8
flygraph --now 1000 claim list --node-key q1
```

Each claim has `eventId`, `claim`, `node`, `holder`, `status`, and `expiresAt`.

Transfer a lease to a new holder:

```
flygraph --now 1000 claim transfer CLAIM agent-b --expires-at 8000
```

`claim transfer` retires the old claim and writes a new claim. The new claim id is the transfer event id. Read the new id from stdout.

## Events, batch, and time

List each event with the decoded op payload:

```
flygraph --now 1000 event list
flygraph --now 1000 event list --after 1 --limit 10
flygraph --now 1000 event list --tail 10
```

`--limit N` keeps the first `N` events. `--tail N` keeps the last `N` events. Both keep ascending event-id order. When `--limit` or `--tail` is active, JSON includes `total` and `truncated`. `truncated` is `true` when the window omits any matching event. `truncated` is `false` when the page holds every matching event. `--after` and `--as-of` apply before `--limit` or `--tail`. `--limit` and `--tail` together are a usage error. Unbounded `event list` omits `total` and `truncated`.

Write many ops as one frame:

```
flygraph --now 1000 batch
```

Send a JSON array or one JSON object per line on stdin. Each object needs `"op"` and the fields of that op. `batch` rejects an unknown field. `batch` ignores `id`, `time`, and `payload`. `batch --replay` reads each op `time` and writes that time. Create the target store with `--now` equal to the source genesis time before `batch --replay`. `flygraph --dir source event list | jq -c '.events[1:]' | flygraph --dir target batch --replay` copies a version 2 log. `batch` decodes a UTF-16 surrogate-pair escape. A batch op can name a node by integer id, by `nodeKey` / `srcKey` / `dstKey`, or by `nodeOp` / `srcOp` / `dstOp` of an earlier `createNode` in the same batch. Those fields are mutually exclusive. The program resolves those references while it holds the write lock. Pass `--expect-last-id N` to refuse the batch with exit code 4 when the last event id is not `N`. `--replay` accepts the same node references and `--expect-last-id`. A `node create` with `N` kinds is `N` ops and uses `N` ids.

| CLI command | `op` | Fields |
|---|---|---|
| `vocab add` | `addKind` | `kind` |
| `vocab retire` | `retireKind` | `kind` |
| `node create` | `createNode` | `key`, `kind`, `value` |
| `node set-kind` | `setNodeKind` | `node` or `nodeKey` or `nodeOp`, `kind`, `value` |
| `node unset-kind` | `unsetNodeKind` | `node` or `nodeKey` or `nodeOp`, `kind` |
| `node retire` | `retireNode` | `node` or `nodeKey` or `nodeOp` |
| `edge record` | `createEdge` | `src` or `srcKey` or `srcOp`, `dst` or `dstKey` or `dstOp`, `kind` |
| `edge label` | `labelEdge` | `edge`, `kind` |
| `edge retire` | `retireEdge` | `edge` |
| `claim acquire` | `acquireClaim` | `node` or `nodeKey` or `nodeOp`, `holder`, `expiresAt` |
| `claim transfer` | `transferClaim` | `claim`, `holder`, `expiresAt` |
| `claim retire` | `retireClaim` | `claim` |

If a batch op is rejected, the error object writes `opIndex`. If a batch parse fails, the error object writes `reason`. The error object writes `opIndex` and `field` when known. Empty stdin, a JSON syntax error on a whole array, a truncated `[...]` array, and `[]` omit `opIndex` and `field`. A bare non-JSON NDJSON line reports `opIndex` `0` when it is the first parsed op. `reason` is `unknownOp`, `unknownField`, `missingField`, `exclusiveField`, `badType`, `batchOpRange`, `batchOpKind`, `json`, or `empty`. If `reason` is `unknownOp`, or a node reference is missing, exclusive, or invalid, the error object writes `validOps`.

Use `--as-of ID` to read the state after event `ID`:

```
flygraph --now 1000 --as-of 8 node list
```

Write commands refuse `--as-of`. `--now MS` sets the clock to Unix milliseconds. `--now` has priority over `FLYGRAPH_NOW`. If `--now` is absent, `FLYGRAPH_NOW` sets the clock. If both are absent, the program uses the system clock.

Use `--wait MS` when another writer may hold the lock.

```
flygraph --wait 1000 --now 1000 node create --kind task
```

Use `--now` in tests.

## Output format and help

`--format json` is the default. `--format text` writes text on stdout. `--format text` is not line-parseable when a value contains a newline. JSON is the parseable form.

Read the command list:

```
flygraph help --format text
```

## Exit codes

| Code | Meaning |
|---|---|
| 0 | The command succeeds. |
| 2 | The command line is not valid. Codes include `unexpectedArg`, `unexpectedFlag`, and `legacyStore`. |
| 3 | The store or the id is not found. An id lookup writes `code` as `notFound`. A write reject can write `nodeUnknown`, `endpointUnknown`, `claimUnknown`, or `claimNodeUnknown`. Match on `category` or `exit`. `--strict` also uses this code when a filter kind is unknown. |
| 4 | A conflict occurs. Codes include `locked`, `nodeHeld`, `claimExpired`, `keyExists`, `edgeExists`, and `expectLastId`. |
| 5 | An invariant fails. Codes include `emptyKind`, `emptyKey`, `keyWasRetired`, `kindInactive`, and `nodeKindNotPresent`. |
| 6 | A storage fault occurs. Codes include `badVersion`. |

## Typed id diagnostics

On exit code 3, an id lookup writes `code` as `notFound`. A write reject with category `notFound` can write another `code`. Match on `category` or `exit`. An id lookup writes `kind` as the expected entity type. `kind` is `store`, `node`, `edge`, `claim`, or `event`. A key lookup writes `kind` as `key`. `kind` is not a user vocabulary kind such as `person` or `task`. A `--strict` unknown-kind failure writes `unknownKinds` and omits `kind`.

If an id lookup or write fails for a minted id, the error object writes `actualType` beside `kind`. `actualType` is `genesis`, `vocab`, `retiredVocab`, `node`, `retiredNode`, `edge`, `retiredEdge`, `claim`, `retiredClaim`, or `event`.

`flygraph entity ID` writes the entity type of that id.

If a usage error is `unknownFlag`, `unexpectedFlag`, or `missingFlag`, the object writes `validFlags`.

## Complete leased work

Complete leased work in this order:

```
flygraph --now 1000 claim list --node 8
flygraph --now 1000 claim retire CLAIM
flygraph --now 1000 node set-kind 8 --kind answered
```

Read the live claim id from `claim list`. Retire that claim id. Mark the node finished with `answered` when dependants must unblock and the node must stay live. Retire the node only when the node must leave the live set.

## Agent workflow

1. Create the store with `flygraph init`.
2. Add each kind with `vocab add`.
3. Create nodes with `node create`. Pass `--key` for a stable caller key. Repeat `--kind` for more than one kind.
4. Record a typed edge at once when a node refers to another node. Keep related ids on that edge. Pass `--src-key` and `--dst-key` when the caller knows keys.
5. Read work with `node ready --depends-on KIND`. Bare `node ready` treats every active edge kind as a blocker. Pass `--done-kind KIND` when a live finished node must unblock dependants. Pass `--strict` to fail on an unknown filter kind.
6. Acquire a claim with `claim acquire NODE HOLDER` or `claim acquire --node-key KEY HOLDER` and exactly one of `--expires-at MS` or `--ttl-ms MS`. Pass `--wait MS` when another writer may hold the lock.
7. Set one node kind with `node set-kind`. Pass `--key KEY` when the caller knows the key. Unset one kind with `node unset-kind`.
8. Read the claim id with `claim list --node NODE`.
9. Retire the claim with `claim retire CLAIM`.
10. Mark finished work with a done kind, or retire the node with `node retire NODE` when the node must leave the live set.
11. Use `--as-of` to read a prior event.
12. Use `event list` and `batch --replay` to copy ops with the original times. Create the target store with `--now` equal to the source genesis time.
