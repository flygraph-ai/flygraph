# flygraph guide

This guide describes the `flygraph` command.

The program is not interactive.

The program writes JSON on stdout by default.

The program writes a JSON error object on stderr.

## Store directory

The default store directory is `.flygraph` in the current working directory.

`--dir PATH` sets the store directory.

`--dir=PATH` is the same as `--dir PATH`.

If `--dir` is empty, the exit code is 2.

The code is `emptyDir`.

The command does not create files.

If a path component is not a directory, a read command and `vocab add` return exit code 3.

The code is `notFound`.

If a path component is not a directory, `init` returns exit code 6.

The code is `io`.

`flygraph init` creates the store.

Other commands do not create the store.

If the store is absent, the exit code is 3.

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
| `--help` or `-h` | Write help. |
| `--version` or `-V` | Write the program version. |

A flag can use `--flag VALUE` or `--flag=VALUE`.

If `--dir` or `--format` is repeated, the exit code is 2.

The code is `repeatedFlag`.

`--depends-on`, `--kind`, and `--exclude-kind` can repeat. Help marks those flags with `...`.

If `--now`, `--as-of`, `--value`, `--expires-at`, `--ttl-ms`, `--limit`, or `--tail` is repeated, the program uses the last value.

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

## Help

`flygraph help` writes the command list.

`flygraph help GROUP` writes the commands in that group.

`flygraph help GROUP SUBCOMMAND` writes that subcommand.

`flygraph GROUP --help` and `flygraph GROUP SUBCOMMAND --help` write the same help.

`-h` is the same as `--help`.

Help writes required flags.

Help marks a repeatable flag with `...`.

`[--depends-on KIND]...`, `[--kind KIND]...`, and `[--exclude-kind KIND]...` can repeat.

`--dir` and `--format` return `repeatedFlag` when they repeat.

Help writes that `status` and `store` are aliases.

Help writes that `--depends-on` follows the edge direction. The `src` node depends on the `dst` node.

`claim acquire` and `claim transfer` need exactly one of `--expires-at MS` or `--ttl-ms MS`.

Help writes the exit-code summary.

## Commands

### Store

```
flygraph init
flygraph status
flygraph store
flygraph clock
```

`init` creates the store when the log file is absent.

`init` writes the genesis header only for a new log file.

`status` and `store` are aliases. They write the same store metadata payload.

The payload includes the store directory, the last event id, the last event time, the clock, the effective time, and the format version.

`--format text` on `status` and `store` writes these lines:

```
dir PATH
lastId N
lastTime MS
now MS
effectiveTime MS
formatVersion 1
```

`clock` writes the clock, the effective time, and the last event time.

### Vocabulary

```
flygraph vocab add KIND
flygraph vocab retire KIND
flygraph vocab list
```

### Nodes

```
flygraph node record KIND [--value TEXT]
flygraph node label NODE KIND [--value TEXT]
flygraph node retire NODE
flygraph node get NODE
flygraph node list [--kind KIND]... [--exclude-kind KIND]... [--limit N] [--tail N] [--ids-only] [--strict]
flygraph node ready [--depends-on KIND]... [--kind KIND]... [--exclude-kind KIND]... [--limit N] [--tail N] [--ids-only] [--strict]
flygraph node unclaimed [--kind KIND]... [--exclude-kind KIND]... [--limit N] [--tail N] [--ids-only] [--strict]
flygraph node history NODE
```

A new node id is the event id of the record command.

`node get` returns a live node.

A retired node is not found.

`node list` returns live nodes in node-id order.

`--kind KIND` on `node list`, `node ready`, and `node unclaimed` keeps nodes of that kind.

`--exclude-kind KIND` on those commands drops nodes of that kind.

`--exclude-kind` wins over `--kind`.

Repeat `--kind` or `--exclude-kind` to name more than one node kind.

Bare `node list` returns every live node.

`node ready` and `node unclaimed` return live nodes that have no active claim.

Bare `node ready` does not inspect edges.

`--depends-on KIND` on `node ready` treats an edge of that kind as a blocker.

The `src` node depends on the `dst` node.

A node is blocked when an active edge of a `--depends-on` kind has that node as `src` and an active node as `dst`.

A retired edge does not block.

An edge whose `dst` node is retired does not block.

A self-loop on an active node blocks that node.

Repeat `--depends-on` to use more than one edge kind.

An empty `--depends-on`, `--kind`, or `--exclude-kind` value is a usage error.

The exit code is 2.

A filter kind is known when the vocabulary registered that name at or before the read snapshot.

A retired kind stays known.

A never-registered kind is unknown.

When a read filter names an unknown kind, `node list`, `node ready`, `node unclaimed`, and `edge list` keep exit code 0.

The JSON object then appends `"unknownKinds"` with the sorted unique unknown names.

The program omits `unknownKinds` when every filter kind is known.

`--format text` stdout stays unchanged.

`--strict` on those four commands fails when `unknownKinds` is not empty.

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

`node history` returns the stored rows for one node.

If the kind is unknown or retired, `node record` returns exit code 5.

The code is `kindInactive`.

`node label` writes a new kind on the node.

The new kind replaces the prior kind.

If `--value` is absent, `node label` sets `value` to `null`.

The log keeps each prior label.

To keep a prior value, pass `--value` again.

To keep a prior state as a separate node, record a new node and link it with an edge.

Use `node label` to change an existing node.

### Edges

```
flygraph edge record SRC DST KIND
flygraph edge label EDGE KIND
flygraph edge retire EDGE
flygraph edge get EDGE
flygraph edge list [--kind KIND]... [--strict]
flygraph edge history EDGE
```

A new edge id is the event id of the record command.

`edge get` and `edge list` return live edges with two live endpoints.

`--kind KIND` on `edge list` keeps edges of that kind.

Repeat `--kind` to keep more than one kind.

Bare `edge list` returns every live edge with two live endpoints.

An unknown `--kind` on `edge list` follows the same `unknownKinds` and `--strict` rules as `node list`.

An empty `--kind` value is a usage error.

The exit code is 2.

`edge history` returns the stored rows for one edge.

`edge label` writes a new kind on the edge.

The new kind replaces the prior kind.

### Claims

```
flygraph claim acquire NODE HOLDER --expires-at MS
flygraph claim acquire NODE HOLDER --ttl-ms MS
flygraph claim transfer CLAIM HOLDER --expires-at MS
flygraph claim transfer CLAIM HOLDER --ttl-ms MS
flygraph claim retire CLAIM
flygraph claim get CLAIM
flygraph claim list
flygraph claim history CLAIM
```

`claim acquire` and `claim transfer` need exactly one of `--expires-at` or `--ttl-ms`.

`--ttl-ms MS` is a positive integer.

The program sets `expiresAt` to the write-lock `effectiveTime` plus `MS`.

If that sum overflows, the exit code is 2.

The code is `ttlMs`.

If both flags are absent or both flags are present, the exit code is 2.

`claim retire` uses the claim id.

`claim list` returns leases that are not retired and that satisfy `effectiveTime < expiresAt`.

`claim get` returns the stored claim row.

If the lease is expired and not retired, `claim get` still writes `"status":"leased"`.

`claim list` omits that expired lease.

`claim transfer` retires the old claim and writes a new claim.

The new claim id is the transfer event id.

The command writes that id in the stdout `id` field.

`claim history` on the old claim id writes `leased`, then `retired`.

`claim history` on the old claim id does not write the new holder.

A lease on a retired node stays in `claim list` until the lease expires or the claim retires.

To complete leased work, run `claim list`, then `claim retire CLAIM`, then `node retire NODE` if the node must leave the live set.

An active lease stays in `claim list` until expiry or claim retirement.

### Events

```
flygraph event list
```

`event list` writes each event id and event time.

## Observer time

Observers use `effectiveTime`.

`effectiveTime` is the larger of the clock and the last event time.

`--as-of` selects the state first.

Then the observer runs on that state.

## JSON success objects

A write command writes:

```
{"ok":true,"id":2}
```

`init`, `status`, and `store` write:

```
{"ok":true,"dir":"...","lastId":1,"lastTime":10,"now":10,"effectiveTime":10,"formatVersion":1}
```

`clock` writes:

```
{"ok":true,"now":10,"effectiveTime":10,"lastTime":10}
```

`vocab list` writes `kinds`.

`node list`, `node ready`, and `node unclaimed` write `nodes`.

Each node has `node`, `kind`, and `value`.

`value` is a string or `null`.

`--ids-only` writes `ids` in place of `nodes`.

When `--limit` or `--tail` is active, the object also writes `total` and `truncated`.

When a filter kind is unknown, the object also writes `unknownKinds`.

`edge list` writes `edges`.

Each edge has `edge`, `src`, `dst`, and `kind`.

`claim list` writes `claims`.

Each claim has `eventId`, `claim`, `node`, `holder`, `status`, and `expiresAt`.

`event list` writes `events`.

Each event has `id` and `time`.

## JSON error objects

An error object has this form:

```
{"ok":false,"category":"notFound","code":"notFound","exit":3,"message":"notFound store 0","kind":"store","id":0}
```

`category` is `invalidInput`, `notFound`, `conflict`, `invariant`, or `storage`.

On exit code 3, a `notFound` object writes `code` as `notFound`.

An id lookup writes `kind` as the expected entity type.

`kind` is `store`, `node`, `edge`, `claim`, or `event`.

`kind` is not a user vocabulary kind.

A `--strict` unknown-kind failure writes `unknownKinds` and omits `kind`.

If an id lookup or write fails for an id, and that id is minted, the object also writes `actualType` beside `kind`.

`actualType` is `genesis`, `vocab`, `retiredVocab`, `node`, `retiredNode`, `edge`, `retiredEdge`, `claim`, `retiredClaim`, or `event`.

`node`, `edge`, and `claim` apply only to the canonical entity id.

The canonical `vocab add` event id is `vocab` or `retiredVocab`.

A `node label`, `edge label`, `vocab retire`, or other retire event id is `event`.

If a usage error is `unknownFlag` or `missingFlag`, the object also writes `validFlags`.

If a usage error is `unknownCommand`, the object also writes `hint`.

If the id was never minted, the object omits `actualType`.

Exit codes and error codes stay the same.

A replay halt also writes `expectedSeq` and `reason`.

If the reason is `rejected`, the object also writes `reject`.

A frame-level corrupt halt also writes `offset` and `damage`.

`corruptHeader`, `badVersion`, and `torn` do not write `offset` or `damage`.

The error object does not contain raw operating-system error text.

## Exit codes

| Code | Category | Examples |
|---|---|---|
| 0 | ok | The command succeeds. |
| 2 | invalidInput | A flag is absent. A subcommand is unknown. `--as-of` is 0. An argument is not UTF-8. `--dir` is empty. |
| 3 | notFound | The store is absent. A `*Unknown` reject occurs. A live node is absent. `--strict` finds an unknown filter kind. |
| 4 | conflict | `nodeHeld`. `claimExpired`. The store is locked. |
| 5 | invariant | Other rejects. A replay halt. |
| 6 | storage | Corrupt frames. Unsupported format version. I/O. A poisoned store. A torn tail on a read. A 0-byte or damaged header. The store directory is not accessible. The `lock` file is absent on a read. |

The store directory holds a `lock` file.

Read commands need the `lock` file.

If the log file exists and the `lock` file is absent, a read command returns exit code 6.

The code is `io`.

The read command does not create the `lock` file.

A write command, including `init`, creates the `lock` file when the file is absent.

Write commands use a non-blocking exclusive lock.

If another process holds the exclusive lock, a write command returns exit code 4.

The code is `locked`.

The write command does not wait.

Read commands use a shared lock.

If another process holds the exclusive lock, a read command waits until that process releases the lock.

## Crash recovery

The log file is append-only.

A write can stop in the middle of a frame.

The last frame is then incomplete.

A read command does not change the log.

If a read command finds a valid header and an incomplete last frame, the exit code is 6.

The code is `torn`.

The log stays unchanged.

A write command, including `init`, opens the log for write.

If that write open finds a valid header and an incomplete last frame, the program truncates the incomplete frame.

Then the write command continues.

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

## Agent pattern

1. Run `flygraph init`.
2. Add each kind with `vocab add`.
3. Record nodes with `node record`.
4. Record relations with `edge record`.
5. Read work with `node ready`. Use `--depends-on` when an edge kind marks a blocker. Use `--strict` to fail on an unknown filter kind.
6. Acquire a claim with `claim acquire`. Pass `--expires-at` or `--ttl-ms`.
7. Change node metadata with `node label`. Pass `--value` to keep a value.
8. Read the claim id with `claim list`.
9. Retire the claim with `claim retire`.
10. Retire the node with `node retire` if the node must leave the live set.
11. Use `--as-of` to read a prior event.

Use `--now` in tests.

Keep each command as one process.

Read the JSON object.

Use the exit code to select the next action.
