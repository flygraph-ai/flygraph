# flygraph guide

This guide describes the `flygraph` command for version 2.

Install the `flygraph` agent skill from `https://github.com/flygraph-ai/skills`.

`flygraph` is a local event-sourced coordination ledger, not a mutable graph database.

The program writes an append-only event log and folds that log into a typed, leased directed multigraph view.

`--as-of ID` reads leases at the checkpoint time of event `ID`. Pass `--now MS` with `--as-of` to evaluate expiry at that clock.

The program is not interactive.

The program writes JSON on stdout by default.

The program writes a JSON error object on stderr.

Interactive agent hosts often ask before each shell command.

Allow the `flygraph` command prefix in that host.

In Claude Code, allow `Bash(flygraph:*)`.

Run `flygraph` as its own process.

A pipe such as `flygraph node list | jq` does not match a `flygraph` command-prefix allow rule.

The store format version is 2.

A version 1 log is `badVersion` on a normal open.

`export-v1` reads a version 1 log and writes `batch --replay` ops.

## Store directory

The default store directory is `.flygraph` in the current working directory.

`--dir PATH` sets the store directory.

`--dir=PATH` is the same as `--dir PATH`.

If `--dir` is empty, the exit code is 2.

The code is `emptyDir`.

The command does not create files.

One store can hold more than one logical subgraph.

Use namespaced keys such as `alpha:task-1`. Mark a subgraph with `--kind scope --value alpha`, or with a per-subgraph kind. Register each kind with `vocab add` before `node create`.

Read the nodes of one subgraph with `node list --kind scope --value alpha`. `edge list --kind KIND` filters by edge kind on the whole store. Use a namespaced edge kind such as `alpha:depends`, or `--src-key` and `--dst-key`, to keep edges inside one subgraph.

`event list`, `node ready`, and `--expect-last-id` operate on the whole store. Use a separate `--dir` store when two subgraphs need independent write contention or history isolation.

If a path component is not a directory, every command returns exit code 6.

The code is `io`.

If `log` is a directory or a dangling symlink, every command returns exit code 6.

The code is `io`.

`flygraph init` creates the store.

Other commands do not create the store.

If the store is absent, the exit code is 3.

The code is `notFound`.

The program reports an input error with exit code 2 before it opens the store.

That exit code 2 wins even when no store exists.

If `log` holds a valid version 2 header, no complete frame, a clean tail, and `lock` is present, a command other than `init` returns exit code 3.

The code is `notFound`.

The error object writes `detail` as `headerOnly`.

If a version 2 log holds a header, no complete frame, and a torn tail, a read command and a write command return exit code 6.

The code is `torn`.

If a version 2 log holds one or more complete frames and a torn tail, a read command returns exit code 6.

The code is `torn`.

If a version 2 log holds one or more complete frames and a torn tail, an accepted write command truncates the torn tail and returns exit code 0.

If a store rule rejects that write, the command truncates the torn tail first, then returns exit code 5 and reports `truncatedTorn`.

If the input is invalid, the write command returns exit code 2 and leaves the disk unchanged.

A write command on a halted log or a bad header returns exit code 6.

If a version 2 `log` exists and `lock` is absent, a read command returns exit code 6.

The code is `lockMissing`.

`export-v1` returns exit code 6 when `log` is a version 2 header-only log, a version 2 torn first frame, or any other version 2 log.

`export-v1` returns exit code 3 when the directory holds `lock` and no `log`.

A version 1 log without `lock` still exports with exit code 0.

`init` writes genesis on a header-only version 2 log and returns exit code 0.

If the directory holds `flygraph.db`, every command returns exit code 2.

The code is `legacyStore`.

This rule also applies when the directory holds both `flygraph.db` and `log`.

The error object includes a hint that the directory holds a legacy `flygraph.db` store.

The hint names `docs/guide.md` and the 0.2.0 migration recipe.

The command does not modify or delete `flygraph.db`.

If the store directory is not accessible, the exit code is 6.

The code is `io`.

## Global flags

| Flag | Function |
|---|---|
| `--dir PATH` or `--dir=PATH` | Set the store directory. An empty path is a usage error. |
| `--format json` or `--format=json` | Write JSON on stdout. This is the default. |
| `--format text` or `--format=text` | Write text on stdout. |
| `--now MS` or `--now=MS` | Set the clock to Unix milliseconds. |
| `--as-of ID` or `--as-of=ID` | Read the state after event `ID`. |
| `--wait MS` or `--wait=MS` | Wait up to `MS` milliseconds for the store lock. |
| `--help` or `-h` | Write help. |
| `--version` or `-V` | Write the program version. |

A flag can use `--flag VALUE` or `--flag=VALUE`.

If `--dir` or `--format` is repeated, the exit code is 2.

The code is `repeatedFlag`.

`--depends-on`, `--done-kind`, `--all-of`, `--kind`, and `--exclude-kind` can repeat. Help marks those flags with `...`.

If `--now`, `--as-of`, `--value`, `--value-file`, `--key`, `--src-key`, `--dst-key`, `--node-key`, `--expect-last-id`, `--expires-at`, `--ttl-ms`, `--limit`, `--tail`, `--wait`, `--after`, `--src`, `--dst`, or `--node` is repeated, the program uses the last value.

`--help`, `-h`, `help`, `--version`, and `-V` return at once.

These commands do not read the current working directory.

`--now` has priority over the `FLYGRAPH_NOW` environment variable.

If `--now` is absent, `FLYGRAPH_NOW` sets the clock.

If both are absent, the program uses the system clock.

`--now` and `FLYGRAPH_NOW` accept a negative integer.

The program keeps that clock value.

`effectiveTime` is the larger of the clock and the last event time.

If `FLYGRAPH_NOW` is not an integer, the exit code is 2.

If `FLYGRAPH_NOW` is not valid UTF-8, the exit code is 2.

The code is `now`.

`--as-of` needs an event id of 1 or more.

`--as-of 0` is a usage error.

If the event id is after the last event, the result is the current state.

Write commands refuse `--as-of`.

`--wait MS` is optional.

`MS` is an integer of 0 or more.

Without `--wait`, a write command does not wait for the lock.

Without `--wait`, a read command waits until the exclusive lock is free.

With `--wait`, a write uses `open_wait` and a read uses `open_shared_wait`.

If the wait expires, the exit code is 4.

The code is `locked`.

## Help

`flygraph help` writes the command list.

`flygraph help GROUP` writes the commands in that group.

`flygraph help GROUP SUBCOMMAND` writes that subcommand.

`flygraph GROUP --help` and `flygraph GROUP SUBCOMMAND --help` write the same help.

`-h` is the same as `--help`.

Help writes required flags.

Help marks a repeatable flag with `...`.

`--dir` and `--format` return `repeatedFlag` when they repeat.

Help writes that `status` and `store` are aliases.

Help writes that `--depends-on` follows the edge direction. The `src` node depends on the `dst` node.

Help writes that an empty `--depends-on` uses every active edge kind.

Help writes that a live `dst` with a `--done-kind` does not block.

A value that starts with `--` needs `--value=--TEXT`.

`--value-file PATH` reads the value from a file.

`--value-file -` reads the value from stdin.

`--value-file` keeps a trailing newline when the file or stdin ends with a newline.

`--value TEXT` does not add a newline.

To store text without a trailing newline, write the file without that newline, or pass `--value TEXT`.

`--format text` is not line-parseable when a value contains a newline.

JSON is the parseable form.

`claim acquire` and `claim transfer` need exactly one of `--expires-at MS` or `--ttl-ms MS`.

Help writes the exit-code summary.

Help writes that `unexpectedArg` names a surplus positional argument.

## Commands

### Store

```
flygraph init
flygraph status
flygraph store
flygraph clock
```

`init` creates the store when the log file is absent.

`init` writes the header and the genesis event in one atomic write.

When `init` creates a store, JSON writes `created` as `true`.

When `init` opens a complete store, JSON writes `created` as `false`.

Every result of a write command, including `init`, writes `repairs`.

A repair is `recreatedLock`, `truncatedTorn` with `bytes`, or `completedGenesis`.

The `repairs` list is empty exactly when the open made no repair.

A successful `init` that creates a new store changes the disk and reports `created: true`.

A header-only `init` returns `created: true`.

`completedGenesis` is always the last repair. `recreatedLock` and `truncatedTorn` come before it, in that order.

`created` appears only on a successful `init`.

A refused state or an input error writes `repairs` as `[]` and does not write `created`.

A write error after a successful open writes the repairs that open made.

The CLI reads `--value-file` and parses `batch` input before it opens the store.

`--format text` writes `created` and `repairs` with the same content as JSON.

`status` and `store` are aliases. They write the same store metadata payload.

The payload includes the store directory, the last event id, the last event time, the clock, the effective time, and the format version.

`--format text` on `status` and `store` writes these lines:

```
dir PATH
lastId N
lastTime MS
now MS
effectiveTime MS
formatVersion 2
```

`clock` writes the clock, the effective time, and the last event time.

### Vocabulary

```
flygraph vocab add KIND
flygraph vocab retire KIND
flygraph vocab list
```

An empty kind is `emptyKind`.

The exit code is 5.

### Nodes

```
flygraph node create [--key KEY] --kind KIND[=VALUE]... [--value TEXT] [--value-file PATH]
flygraph node set-kind NODE|--key KEY --kind KIND[=VALUE] [--value TEXT] [--value-file PATH]
flygraph node unset-kind NODE|--key KEY --kind KIND
flygraph node retire NODE|--key KEY
flygraph node get NODE
flygraph node get --key KEY
flygraph node list [--all-of KIND]... [--kind KIND]... [--exclude-kind KIND]... [--value TEXT] [--value-kind KIND] [--key KEY] [--limit N] [--tail N] [--ids-only] [--strict]
flygraph node ready [--depends-on KIND]... [--done-kind KIND]... [--all-of KIND]... [--kind KIND]... [--exclude-kind KIND]... [--limit N] [--tail N] [--ids-only] [--strict]
flygraph node unclaimed [--all-of KIND]... [--kind KIND]... [--exclude-kind KIND]... [--limit N] [--tail N] [--ids-only] [--strict]
flygraph node history NODE|--key KEY
```

A new node id is the event id of the create command.

`node create` needs at least one `--kind`.

`--kind KIND=VALUE` sets that kind and value.

`--value TEXT` applies to the first `--kind` that has no `=VALUE`.

Repeat `--kind` to write more than one kind on the new node.

The create and the extra kinds write as one batch.

`--key KEY` sets a caller key.

An empty key is `emptyKey`.

A live key is `keyExists`.

The exit code is 4.

A retired key stays reserved.

Reuse of a retired key is `keyWasRetired`.

The exit code is 5.

`node get` returns a live node.

`node get --key KEY` returns the live node with that key.

A missing key returns exit code 3.

The error object writes `"kind":"key"` and the requested key.

The error object does not write `"id":0`.

A retired key returns exit code 3.

The error object writes the key, the retired node id, and `"actualType":"retiredNode"`.

A retired node is not found.

`--key` is valid on `node create`, `node get`, `node list`, `node set-kind`, `node unset-kind`, `node retire`, and `node history`.

`--key KEY` on those write and history commands names the node in place of the positional id.

`--key` and a positional node id together are `exclusiveFlag`.

`node history --key KEY` returns history for a live key or a retired key.

A missing key on those commands returns exit code 3.

The error object writes `"kind":"key"` and the requested key.

The error object does not write `"id":0`.

A retired key on a write command returns exit code 3.

The error object writes the key, the retired node id, and `"actualType":"retiredNode"`.

If `--key` is present on `edge record` or `claim acquire`, the exit code is 2.

The code is `unexpectedFlag`.

The error object writes `validFlags`.

`node list` returns live nodes in node-id order.

`--all-of KIND` keeps nodes that have every named kind.

`--kind KIND` on `node list`, `node ready`, and `node unclaimed` keeps nodes that have that kind.

`--exclude-kind KIND` on those commands drops nodes that have that kind.

`--exclude-kind` wins over `--kind`.

`--value TEXT` on `node list` keeps nodes whose kind value equals that text.

`--value-kind KIND` limits that match to one kind.

Without `--value-kind`, any active kind whose value equals the text matches.

`--key KEY` on `node list` keeps the live node with that key.

Repeat `--kind`, `--all-of`, or `--exclude-kind` to name more than one node kind.

Bare `node list` returns every live node.

A live node may have zero kinds after `unset-kind`.

`node ready` and `node unclaimed` return live nodes that have no active claim.

Bare `node ready` inspects every active edge kind.

This rule differs from version 0.2.0 and from version 1.x.

In those versions, bare `node ready` did not inspect edges.

An empty `--depends-on` uses every active edge kind.

On a graph with more than one edge kind, always pass `--depends-on KIND`.

Pass `--depends-on KIND` to treat only that edge kind as a blocker.

`--done-kind KIND` lets a live `dst` with that kind unblock dependants.

`--done-kind KIND` drops a node that has that kind from the ready list.

`--exclude-kind KIND` also drops that kind. `--done-kind KIND` already excludes finished nodes.

`--depends-on KIND` on `node ready` treats an edge of that kind as a blocker.

The `src` node depends on the `dst` node.

An active edge `(src, dst, k)` blocks `src` in `node ready` when `--depends-on` is empty or contains `k`, `dst` is live, and `dst` has no active kind in `--done-kind`.

A retired edge does not block.

An edge whose `dst` node is retired does not block.

A self-loop on an active node blocks that node unless the node has a `--done-kind`.

Repeat `--depends-on` or `--done-kind` to use more than one kind.

`--done-kind` lets a finished node stay live and still unblock dependants.

`node unclaimed` does not inspect edges.

An empty `--depends-on`, `--done-kind`, `--all-of`, `--kind`, or `--exclude-kind` value is a usage error.

The exit code is 2.

A filter kind is known when the vocabulary registered that name at or before the read snapshot.

A retired kind stays known.

A never-registered kind is unknown.

When a read filter names an unknown kind, `node list`, `node ready`, `node unclaimed`, `edge list`, and `claim list` keep exit code 0.

The JSON object then appends `"unknownKinds"` with the sorted unique unknown names.

The program omits `unknownKinds` when every filter kind is known.

`--format text` stdout stays unchanged.

When `--format text` is active and `unknownKinds` is not empty, the program writes a warning on stderr.

The warning lists the unknown kinds and names `--strict`.

The exit code stays 0.

`--strict` on those commands fails when `unknownKinds` is not empty.

The exit code is 3.

The code is `notFound`.

The error object includes `unknownKinds`.

`--limit N` keeps the first `N` matches.

`--tail N` keeps the last `N` matches.

`N` is an integer of 1 or more.

`--limit` and `--tail` together are a usage error.

The window keeps canonical ascending node-id order.

When `--limit` or `--tail` is active, JSON includes `"total"` and `"truncated"`.

The program omits those fields when the result is unbounded.

`--ids-only` writes `"ids"` in place of `"nodes"`.

`--format text` with `--ids-only` writes one node id per line.

`node history` returns the stored node rows and node-kind rows for one node.

`node history --key KEY` uses the node id of that key.

If the kind is unknown or retired, `node create` and `node set-kind` return exit code 5.

The code is `kindInactive`.

`node set-kind` writes one kind on the node.

`node set-kind` does not remove other kinds.

`node set-kind NODE --kind KIND=VALUE` sets that kind value.

If `--value`, `--value-file`, and `KIND=VALUE` are absent, `node set-kind` sets that kind value to `null`.

`--value-kind KIND` on `node list` needs `--value TEXT`.

`node unset-kind` removes one kind.

If the node does not have that kind, the code is `nodeKindNotPresent`.

The log keeps each prior kind row.

### Edges

```
flygraph edge record SRC|--src-key KEY DST|--dst-key KEY KIND
flygraph edge label EDGE KIND
flygraph edge retire EDGE
flygraph edge get EDGE
flygraph edge list [--kind KIND]... [--src ID] [--src-key KEY] [--dst ID] [--dst-key KEY] [--limit N] [--tail N] [--ids-only] [--strict]
flygraph edge history EDGE
```

A new edge id is the event id of the record command.

`edge get` and `edge list` return live edges with two live endpoints.

`edge get` and `edge list` write `srcKey` and `dstKey`. A missing key is `null`.

`--kind KIND` on `edge list` keeps edges of that kind.

Repeat `--kind` to keep more than one kind.

`--src ID` keeps edges with that source.

`--dst ID` keeps edges with that destination.

`--src-key KEY` keeps edges whose source has that key.

`--dst-key KEY` keeps edges whose destination has that key.

`--src` and `--src-key` together are `exclusiveFlag`.

`--dst` and `--dst-key` together are `exclusiveFlag`.

`edge record --src-key KEY` names the source in place of `SRC`.

`edge record --dst-key KEY` names the destination in place of `DST`.

Bare `edge list` returns every live edge with two live endpoints.

An unknown `--kind` on `edge list` follows the same `unknownKinds` and `--strict` rules as `node list`.

`--limit N`, `--tail N`, and `--ids-only` on `edge list` follow the same window rules as `node list`.

The window keeps canonical ascending edge-id order.

When `--limit` or `--tail` is active on `edge list`, JSON includes `"total"` and `"truncated"`.

`--ids-only` on `edge list` writes `"ids"` in place of `"edges"`.

`--format text` with `--ids-only` on `edge list` writes one edge id per line.

An empty `--kind` value is a usage error.

The exit code is 2.

A second live edge with the same source, destination, and kind is `edgeExists`.

The exit code is 4.

`edge history` returns the stored rows for one edge.

`edge label` writes a new kind on the edge.

The new kind replaces the prior kind.

### Claims

```
flygraph claim acquire NODE|--node-key KEY HOLDER --expires-at MS
flygraph claim acquire NODE|--node-key KEY HOLDER --ttl-ms MS
flygraph claim transfer CLAIM HOLDER --expires-at MS
flygraph claim transfer CLAIM HOLDER --ttl-ms MS
flygraph claim retire CLAIM
flygraph claim get CLAIM
flygraph claim list [--node ID] [--node-key KEY] [--kind KIND]... [--strict]
flygraph claim history CLAIM
```

`claim acquire` and `claim transfer` need exactly one of `--expires-at` or `--ttl-ms`.

`--ttl-ms MS` is a positive integer.

The program sets `expiresAt` to the write-lock `effectiveTime` plus `MS`.

If that sum overflows, the exit code is 2.

The code is `ttlMs`.

If both flags are absent or both flags are present, the exit code is 2.

`claim retire` uses the claim id.

`claim list` returns leases on live nodes that are not retired and that satisfy the observer time `< expiresAt`.

`--node ID` keeps leases on that node.

`--node-key KEY` keeps leases on the node with that key.

`--node` and `--node-key` together are `exclusiveFlag`.

`claim acquire --node-key KEY` names the node in place of `NODE`.

`--kind KIND` keeps leases whose live node has that kind.

`claim get` returns the stored claim row.

If the lease is expired and not retired, `claim get` writes `"status":"expired"`.

`claim list` omits that expired lease.

If the claim node is retired, `claim get` still returns the stored row.

`claim transfer` retires the old claim and writes a new claim.

The new claim id is the transfer event id.

The command writes that id in the stdout `id` field.

`claim history` on the old claim id writes `leased`, then `retired`.

`claim history` on the old claim id does not write the new holder.

`node retire` drops that node's leases from `claim list`.

`--as-of ID` before the retire event still lists those leases.

To complete leased work, run `claim list`, then `claim retire CLAIM`, then `node retire NODE` if the node must leave the live set.

An active lease on a live node stays in `claim list` until expiry or claim retirement.

### Events

```
flygraph event list [--after ID] [--limit N] [--tail N]
```

`event list` writes each event id, event time, payload hex, and decoded op fields.

`--after ID` keeps events with id greater than `ID`.

`--limit N` keeps the first `N` events after that filter.

`--tail N` keeps the last `N` events after that filter.

`N` is an integer of 1 or more.

`--limit` and `--tail` together are a usage error.

The window keeps canonical ascending event-id order.

When `--limit` or `--tail` is active, JSON includes `"total"` and `"truncated"`.

The program omits those fields when the result is unbounded.

`"truncated"` is `true` when the window omits any matching event.

`"truncated"` is `false` when the page holds every matching event.

`--after ID` and `--as-of ID` apply before `--limit` or `--tail`.

### Batch

```
flygraph batch [--expect-last-id N] [--replay]
```

`batch` reads stdin.

The input is a JSON array of op objects, or one JSON object per line.

Each object needs `"op"` and the fields of that op.

`batch` rejects an unknown field.

`batch` ignores `id`, `time`, and `payload`.

`batch --replay` reads `time` on each op.

`time` is an integer in Unix milliseconds.

If `time` is absent or is not a JSON number, the exit code is 2.

The error object writes `opIndex` and `"field":"time"`.

A fractional `time` is a JSON syntax error.

Each replay `time` must be greater than or equal to the last event time.

The first comparison uses the genesis time, or the last event time on a store that already has writes.

If a replay `time` is less than that last time, the exit code is 5.

The code is `clockRewind`.

The error object writes `opIndex`.

The store stays unchanged.

`batch --replay` still accepts `nodeKey`, `srcKey`, `dstKey`, `nodeOp`, `srcOp`, `dstOp`, and `--expect-last-id`.

To copy a version 2 store, create the target with `--now` equal to the source genesis time.

Then send `event list` output after the genesis event to `batch --replay`.

```
flygraph --dir source event list
flygraph --dir target --now GENESIS init
flygraph --dir source event list | jq -c '.events[1:]' | flygraph --dir target batch --replay
```

A wall-clock `init` writes a genesis time later than historical ops.

`batch --replay` then returns `clockRewind`.

A batch op can name a node by integer id, by key, or by an earlier `createNode` index in the same batch.

`setNodeKind`, `unsetNodeKind`, `retireNode`, and `acquireClaim` take `node`, `nodeKey`, or `nodeOp`.

Those three fields are mutually exclusive.

`createEdge` takes `src`, `srcKey`, or `srcOp`, and `dst`, `dstKey`, or `dstOp`.

`nodeOp`, `srcOp`, and `dstOp` are zero-based indexes of an earlier op.

The earlier op must be `createNode`.

The program resolves keys and batch indexes while it holds the write lock.

`--expect-last-id N` refuses the batch when the last event id is not `N`.

The exit code is 4.

The code is `expectLastId`.

The error object writes `expectedLastId` and `lastId`.

A `node create` with `N` kinds is `N` ops and uses `N` ids.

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

`key` and `value` on `createNode` may be `null` or absent.

`value` on `setNodeKind` may be `null` or absent.

If a batch op is rejected, the error object writes `opIndex`.

`opIndex` is the zero-based index of the rejected op.

If a batch parse fails, the error object writes `reason`.

The error object writes `opIndex` when the program knows the op index.

The error object writes `field` when the program knows the field name.

Empty stdin writes `reason` `empty` and omits `opIndex` and `field`.

A JSON syntax error on a whole array writes `reason` `json` and omits `opIndex` and `field`.

A truncated `[...]` JSON array omits `opIndex`.

A bare non-JSON NDJSON line reports `opIndex` `0` when it is the first parsed op.

An empty array `[]` is a usage error. That error omits `opIndex` and `field`.

`reason` is `unknownOp`, `unknownField`, `missingField`, `exclusiveField`, `badType`, `batchOpRange`, `batchOpKind`, `json`, or `empty`.

If a batch node reference is missing, exclusive, or invalid, the error object writes `opIndex`, `field`, `reason`, and `validOps`.

If `reason` is `unknownOp`, the error object writes `validOps`.

`batch` writes one frame.

If any op is rejected, the store stays unchanged.

The success object writes `"ids"`.

An empty batch is a usage error.

### Export a version 1 log

```
flygraph export-v1 [DIR]
```

`export-v1` reads a version 1 log.

The command does not change that log.

`DIR` is optional. Without `DIR`, the command uses `--dir`.

If `DIR` and `--dir` are both present, `DIR` selects the version 1 store.

If a version 1 event has no lossless version 2 form, `export-v1` fails.

An empty kind is `emptyKind`.

A second live edge with the same source, destination, and kind is `edgeExists`.

The error object writes `expectedSeq` as the version 1 event id.

The success object writes `genesisTime` and `ops`.

Each op has `time` and the version 2 op fields.

A version 1 `createNode` becomes `createNode` with `key` `null`.

A version 1 `labelNode` with the same kind becomes `setNodeKind`.

A version 1 `labelNode` that changes kind becomes `unsetNodeKind` of the old kind, then `setNodeKind` of the new kind.

Later ids can then differ from the version 1 ids.

Create a new version 2 store with `--now` equal to `genesisTime`.

Send `ops` to `batch --replay`.

```
flygraph --dir old export-v1
flygraph --dir new --now GENESIS init
flygraph --dir old export-v1 | jq -c '.ops' | flygraph --dir new batch --replay
```

`--format text` writes `genesisTime MS` and then one JSON op per line.

If the log is a version 2 log, the exit code is 6.

The code is `badVersion`.

If the directory is absent, the exit code is 3.

### Entity and unknown kinds

```
flygraph entity ID
flygraph unknown-kinds [--kind KIND]... [--strict]
```

`entity` writes the entity type of `ID`.

The type is `genesis`, `vocab`, `retiredVocab`, `node`, `retiredNode`, `edge`, `retiredEdge`, `claim`, `retiredClaim`, `event`, or `unknown`.

`unknown-kinds` writes names that the vocabulary never registered.

## Observer time

Observers use `effectiveTime`.

`effectiveTime` is the larger of the clock and the last event time.

`--as-of` selects the state first.

Then the observer runs on that state.

Without `--now`, claim observers use the checkpoint `lastTime` of that state.

With `--now MS`, claim observers use `effectiveTime` of that clock.

## JSON success objects

A write command writes:

```
{"ok":true,"id":2,"repairs":[]}
```

`init` writes:

```
{"ok":true,"dir":"...","lastId":1,"lastTime":10,"now":10,"effectiveTime":10,"formatVersion":2,"created":true,"repairs":[]}
```

`status` and `store` write:

```
{"ok":true,"dir":"...","lastId":1,"lastTime":10,"now":10,"effectiveTime":10,"formatVersion":2}
```

`clock` writes:

```
{"ok":true,"now":10,"effectiveTime":10,"lastTime":10}
```

`vocab list` writes `kinds`.

`node list`, `node ready`, and `node unclaimed` write `nodes`.

Each node has `node`, `key`, and `kinds`.

`key` is a string or `null`.

Each kinds item has `kind` and `value`.

`value` is a string or `null`.

`--ids-only` writes `ids` in place of `nodes`.

When `--limit` or `--tail` is active, the object also writes `total` and `truncated`.

When a filter kind is unknown, the object also writes `unknownKinds`.

`edge list` writes `edges`.

Each edge has `edge`, `src`, `dst`, `kind`, `srcKey`, and `dstKey`.

`srcKey` and `dstKey` are strings or `null`.

`--ids-only` on `edge list` writes `ids` in place of `edges`.

When `--limit` or `--tail` is active on `edge list`, the object also writes `total` and `truncated`.

`claim list` writes `claims`.

Each claim has `eventId`, `claim`, `node`, `holder`, `status`, and `expiresAt`.

`event list` writes `events`.

Each event has `id`, `time`, `payload`, and decoded op fields.

When `--limit` or `--tail` is active, the object also writes `total` and `truncated`.

`batch` writes `ids`.

`entity` writes `id` and `type`.

## JSON error objects

An error object has this form:

```
{"ok":false,"category":"notFound","code":"notFound","exit":3,"message":"notFound store 0","kind":"store","id":0}
```

`category` is `invalidInput`, `notFound`, `conflict`, `invariant`, or `storage`.

On exit code 3, an id lookup writes `code` as `notFound`.

A write reject with category `notFound` can write another `code`.

Those codes include `nodeUnknown`, `endpointUnknown`, `claimUnknown`, and `claimNodeUnknown`.

Match on `category` or `exit`.

An id lookup writes `kind` as the expected entity type.

A key lookup writes `kind` as `key` and writes the requested `key`.

`kind` is `store`, `node`, `edge`, `claim`, or `event`.

`kind` is an entity type. `kind` is not a vocabulary kind name.

A write reject writes `kindName` when the reject names a vocabulary kind.

A write reject writes `key` when the reject names a caller key.

When `kindName` is present, `message` writes the reject code and the vocabulary kind name.

When `key` is present on a write reject, `message` writes the reject code and the caller key.

If the object also writes `actualType`, `message` then writes `actualType` and that type.

When a write reject has no `kindName` and no `key`, `message` writes the reject code.

When a `batch` reject has no `kindName` and no `key`, `message` writes `batch`, the op index, and the reject code.

A `--strict` unknown-kind failure writes `unknownKinds` and omits `kind`.

If an id lookup or write fails for an id, and that id is minted, the object also writes `actualType` beside `kind`.

`actualType` is `genesis`, `vocab`, `retiredVocab`, `node`, `retiredNode`, `edge`, `retiredEdge`, `claim`, `retiredClaim`, or `event`.

`node`, `edge`, and `claim` apply only to the canonical entity id.

The canonical `vocab add` event id is `vocab` or `retiredVocab`.

A `node set-kind`, `node unset-kind`, `edge label`, `vocab retire`, or other mutation event id is `event`.

If a usage error is `unknownFlag`, `unexpectedFlag`, or `missingFlag`, the object also writes `validFlags`.

If a usage error is `unknownCommand`, the object also writes `hint`.

If a store error is `badVersion` or `legacyStore`, the object also writes `hint`.

If the id was never minted, the object omits `actualType`.

A surplus positional argument is `unexpectedArg`.

A missing positional argument stays `missingArg`.

Exit codes stay the same.

A replay halt also writes `expectedSeq` and `reason`.

If the reason is `rejected`, the object also writes `reject`.

A frame-level corrupt halt also writes `offset` and `damage`.

`corruptHeader`, `badVersion`, and `torn` do not write `offset` or `damage`.

The error object does not contain raw operating-system error text.

v2 reject codes include `emptyKind`, `emptyKey`, `keyWasRetired`, `keyExists`, `nodeKindNotPresent`, and `edgeExists`.

## Exit codes

| Code | Category | Examples |
|---|---|---|
| 0 | ok | The command succeeds. |
| 2 | invalidInput | A flag is absent. A subcommand is unknown. `--as-of` is 0. An argument is not UTF-8. `--dir` is empty. A surplus positional argument. A legacy `flygraph.db` store. |
| 3 | notFound | The store is absent. The log holds a header, no complete frame, a clean tail, and `lock` is present. A `*Unknown` reject occurs. A live node is absent. `--strict` finds an unknown filter kind. |
| 4 | conflict | `nodeHeld`. `claimExpired`. `keyExists`. `edgeExists`. `expectLastId`. The store is locked. |
| 5 | invariant | Other rejects, including `emptyKind`, `emptyKey`, `keyWasRetired`, and `nodeKindNotPresent`. A replay halt. |
| 6 | storage | Corrupt frames. Unsupported format version. I/O. A poisoned store. A torn tail on a read. A 0-byte or damaged header. The store directory is not accessible. The `lock` file is absent on a read. |

The store directory holds a `lock` file.

Read commands need the `lock` file.

If the log file exists and the `lock` file is absent, a read command returns exit code 6.

The code is `lockMissing`.

When `init` would succeed on that store, the error object includes a hint that `init` repairs the store.

When the command used `--dir`, the hint keeps `--dir` and quotes the path.

When `init` would fail, the error object does not suggest `init`.

The read command does not create the `lock` file.

A write command recreates the `lock` file only when the log is complete.

`init` recreates the `lock` file when the store is complete or when the log holds a header and no complete frame.

Write commands use a non-blocking exclusive lock unless `--wait MS` is present.

If another process holds the exclusive lock, a write command returns exit code 4.

The code is `locked`.

Read commands use a shared lock.

If another process holds the exclusive lock, a read command waits until that process releases the lock, or until `--wait MS` expires.

## Crash recovery

The log file is append-only.

A write can stop in the middle of a frame.

The last frame is then incomplete.

A read command does not change the log.

If a read command finds a valid header and an incomplete last frame, the exit code is 6.

The code is `torn`.

When `init` would succeed on that store, the error object includes a hint that `init` repairs the store.

When the command used `--dir`, the hint keeps `--dir` and quotes the path.

The log stays unchanged.

A write command opens the log for write.

If that write open finds a complete log and an incomplete last frame, the program truncates the incomplete frame.

The write command reports `truncatedTorn`.

Then the write command continues.

If the log holds a header and a torn first frame, a read command and a write command return exit code 6.

The code is `torn`.

`init` truncates that tail, writes genesis, and reports the repairs.

A complete frame with invalid bytes is not a torn tail.

Every command stops.

The exit code is 6.

The program does not skip the frame.

If `.flygraph/log` exists and the file has 0 bytes, the header is damaged.

Every command, including `init`, returns exit code 6.

The code is `corruptHeader`.

The command does not write a new header.

The 0-byte file stays unchanged.

If the header bytes are damaged, the result is the same.

## Version 1 and 0.x stores

A normal version 2 open does not read a version 1 log.

The code is `badVersion`.

The exit code is 6.

The error object includes a hint.

The hint names `export-v1`.

A 0.x store uses `flygraph.db`.

Version 2 does not read `flygraph.db`.

`--version` writes JSON.

## Migration from version 1.x

Keep the version 1 directory unchanged.

Run `flygraph --dir OLD export-v1`.

Read `genesisTime` from the success object.

Create a new store:

```
flygraph --dir NEW --now GENESIS init
```

Send the `ops` array to `flygraph --dir NEW batch --replay`.

The replay writes each original timestamp.

Lease expiry uses that timestamp.

## Migration from version 0.2.0

Version 2 does not convert a 0.2.0 `flygraph.db` store.

Keep the 0.2.0 program.

Run `event list` with the 0.2.0 program.

Each 0.2.0 event maps to one version 2 batch op.

| 0.2.0 event | Version 2 batch op |
|---|---|
| vocab add | `addKind` |
| first node event for a node id | `createNode` with `key` equal to the old node id |
| later node event with a kind and value | `setNodeKind` |
| node kind `flygraph:retired` | `retireNode` |
| edge | `createEdge` |
| edge kind `flygraph:retired` | `retireEdge` |
| claim `flygraph:lease` | `acquireClaim` with `expiresAt` equal to the old time times 1000 |
| claim `flygraph:retired` | `retireClaim` |

Skip a second record of a live edge id.

A second live record is `edgeExists`.

Put `time` on each op.

`time` is `recorded_at` times 1000.

Create a new version 2 store with `--now` equal to the first `time`.

Send the ops to `flygraph batch --replay`.

## Tape topology

These examples are optional.

They show legal tape moves.

A head chooses which moves to use.

A head can mint its own kinds.

A later head can read those kinds from the tape.

### Self-describing vocabulary

Vocabulary entries are names only.

Store the meaning of a kind on a node.

```
flygraph vocab add vocab
flygraph vocab add depends
flygraph node create --key vocab/depends --kind vocab --value "src depends on dst"
flygraph node get --key vocab/depends
flygraph vocab list
```

A later head reads `node get --key vocab/depends` and `vocab list`.

The tape then holds both the kind name and the convention.

### Summary nodes

A live `edge list` keeps an edge only while both endpoints are live.

If a head retires a working node, live `edge list` omits every edge that used that node.

The events stay on the tape.

`--as-of ID` still reads the earlier live view.

A summary node is a new write that records what a settled subgraph means.

The program does not derive that node from the log.

Write the summary node before those retires.

```
flygraph vocab add item
flygraph vocab add summary
flygraph vocab add summary-seq
flygraph vocab add from
flygraph node create --key n1 --kind item --value alpha
flygraph node create --key n2 --kind item --value beta
flygraph node create --key summary-1 --kind summary --value "n1 and n2 settled"
flygraph edge record --src-key summary-1 --dst-key n1 from
flygraph edge record --src-key summary-1 --dst-key n2 from
flygraph status
```

Read `lastId` from `status`.

That value is `SEQ`.

Store `SEQ` on the summary node as a separate kind so the text stays on `summary`.

```
flygraph node set-kind --key summary-1 --kind summary-seq --value SEQ
flygraph node retire --key n1
flygraph node retire --key n2
flygraph edge list --src-key summary-1
```

Live `edge list` then writes an empty `edges` array.

Walk the provenance in one call.

```
flygraph node get --key summary-1
flygraph edge list --src-key summary-1 --as-of SEQ
flygraph --as-of SEQ node list --kind item
```

`--src ID` is the same filter when the summary node id is known.

`--as-of` needs an event id.

Map a timestamp to an event id with `event list`.

Pass `--now MS` with `--as-of` to evaluate lease expiry at that clock.

If live edges must stay visible, keep the settled nodes live.

Use this path in place of the retires.

Run it on live nodes.

Use a fresh store when `n1` or `n2` is already retired.

Tag each settled node with a kind such as `settled`.

```
flygraph vocab add settled
flygraph node set-kind --key n1 --kind settled
flygraph node set-kind --key n2 --kind settled
flygraph node list --exclude-kind settled
flygraph node ready --depends-on from --done-kind settled
flygraph edge list --src-key summary-1
```

`--exclude-kind settled` drops those nodes from `node list`.

`--done-kind settled` drops those nodes from `node ready` and lets a live `dst` with that kind unblock dependants.

Live `edge list` still returns the provenance edges.

### Lease a non-task node

`claim acquire` leases any live node.

Use that lease to coordinate concurrent heads on a shared resource.

```
flygraph vocab add lock
flygraph node create --key gate --kind lock --value shared
flygraph claim acquire --node-key gate head-a --ttl-ms 60000
flygraph claim list --node-key gate
flygraph claim acquire --node-key gate head-b --ttl-ms 60000
```

The second `claim acquire` returns exit code 4.

The code is `nodeHeld`.

Retire the claim with `claim retire` when the head releases the resource.

## Agent pattern

1. Run `flygraph init`.
2. Add each kind with `vocab add`.
3. Create nodes with `node create`. Pass `--key` when a stable caller key is needed. Repeat `--kind` for more than one kind.
4. Record relations with `edge record`.
5. Read work with `node ready --depends-on KIND`. Empty `--depends-on` uses every edge kind. This rule differs from version 0.2.0 and from version 1.x. On a graph with more than one edge kind, always pass `--depends-on KIND`. Pass `--done-kind KIND` when a live finished node must unblock dependants and must leave the ready set. Use `--strict` to fail on an unknown filter kind.
6. Acquire a claim with `claim acquire`. Pass `--expires-at` or `--ttl-ms`.
7. Change one node kind with `node set-kind`. Remove one kind with `node unset-kind`.
8. Read the claim id with `claim list`.
9. Retire the claim with `claim retire`.
10. Retire the node with `node retire` if the node must leave the live set.
11. Use `--as-of` to read a prior event.
12. Use `--wait MS` when another writer may hold the lock.
13. Use `batch` or `--value-file` for large writes.

Use `--now` in tests.

Keep each command as one process.

Read the JSON object.

Use the exit code to select the next action.

## Formal model note: headless Turing machine

Flygraph is a headless Turing machine: a tape with graph topology and integrity rules, and no built-in controller. An agent is a head, and more than one head can share the tape. The 12-op algebra (`0x11`–`0x1C`) is deliberately non-Turing-complete (total and terminating), while the pair of one agent and Flygraph is Turing-equivalent.

The event log is a permanent, non-deleting tape. Each event is written once. The program never erases a written event. Hao Wang (1957), "A Variant to Turing's Theory of Computing Machines" (*Journal of the ACM*, 4(1):63–92), shows that a machine that writes on blank squares and never erases remains Turing-equivalent.

A write command holds an exclusive lock, so the writes of all heads form one sequence. That sequence is one that a single head could have written. Which sequence results depends on timing. Pass `--expect-last-id N` to `batch` to refuse a write when another head wrote after event `N`.

All standard sequential tape and memory models are Turing-equivalent in computability; richer topology changes time complexity, not what is computable.

References:
- **Wang (1957):** non-erasing machines (write once on blank squares, never erase) are Turing-equivalent; the basis for an append-only event log as the tape.
- **Herlihy & Wing (1990):** linearizability (operations of concurrent processes on a shared object behave as one sequential order); the correctness condition to compare with many heads on one tape.
- **Kolmogorov & Uspensky (1958):** graph-tape machines (dynamic bounded-degree labeled graph with an active node).
- **Knuth (1968):** linking automata (*The Art of Computer Programming*, Vol. 1).
- **Schönhage (1980):** Storage Modification Machines (SMMs — directed labeled pointer graphs with a finite-state controller and no arithmetic).
- **Multi-tape, multi-dimensional, and RAM equivalence:** Hartmanis & Stearns (1965) / Hennie & Stearns (1966) ($O(T^2)$ on 1 tape, $O(T \log T)$ on 2 tapes); Loui (1981) (tight polynomial simulation bounds between $e$- and $d$-dimensional TMs); Cook & Reckhow (1973) (RAM polynomial Turing equivalence).
