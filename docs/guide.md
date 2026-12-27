# flygraph guide

This guide describes the `flygraph` command.

The program is not interactive.

The program writes JSON on stdout by default.

The program writes a JSON error object on stderr.

## Store directory

The default store directory is `.flygraph` in the current working directory.

`--dir PATH` sets the store directory.

If `--dir` is empty, the exit code is 2.

The code is `emptyDir`.

The command does not create files.

`flygraph init` creates the store.

Other commands do not create the store.

If the store is absent, the exit code is 3.

If the store directory is not accessible, the exit code is 6.

The code is `io`.

## Global flags

| Flag | Function |
|---|---|
| `--dir PATH` | Set the store directory. An empty path is a usage error. |
| `--format json` | Write JSON on stdout. This is the default. |
| `--format text` | Write text on stdout. |
| `--now MS` | Set the clock to Unix milliseconds. |
| `--as-of ID` | Read the state after event `ID`. |
| `--help` or `-h` | Write the command list. |
| `--version` or `-V` | Write the program version. |

`--now` has priority over the `FLYGRAPH_NOW` environment variable.

If `--now` is absent, `FLYGRAPH_NOW` sets the clock.

If both are absent, the program uses the system clock.

`--now` and `FLYGRAPH_NOW` accept a negative integer.

The program keeps that clock value.

`effectiveTime` is the larger of the clock and the last event time.

If `FLYGRAPH_NOW` is not an integer, the exit code is 2.

`--as-of` needs an event id of 1 or more.

`--as-of 0` is a usage error.

If the event id is after the last event, the result is the current state.

Write commands refuse `--as-of`.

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

`status` and `store` write the last event id, the last event time, the clock, and the format version.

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
flygraph node list [--kind KIND]
flygraph node ready [--depends-on KIND] [--kind KIND] [--exclude-kind KIND]
flygraph node unclaimed
flygraph node history NODE
```

A new node id is the event id of the record command.

`node get` returns a live node.

A retired node is not found.

`node list` returns live nodes in node-id order.

`--kind KIND` on `node list` keeps nodes of that kind.

Repeat `--kind` to keep more than one kind.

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

`--kind KIND` on `node ready` keeps ready nodes of that kind.

`--exclude-kind KIND` on `node ready` drops ready nodes of that kind.

Repeat `--kind` or `--exclude-kind` to name more than one node kind.

An empty `--depends-on`, `--kind`, or `--exclude-kind` value is a usage error.

The exit code is 2.

`node history` returns the stored rows for one node.

To change node metadata, use `node label`.

The log keeps each prior label.

### Edges

```
flygraph edge record SRC DST KIND
flygraph edge label EDGE KIND
flygraph edge retire EDGE
flygraph edge get EDGE
flygraph edge list [--kind KIND]
```

A new edge id is the event id of the record command.

`edge get` and `edge list` return live edges with two live endpoints.

`--kind KIND` on `edge list` keeps edges of that kind.

Repeat `--kind` to keep more than one kind.

Bare `edge list` returns every live edge with two live endpoints.

An empty `--kind` value is a usage error.

The exit code is 2.

### Claims

```
flygraph claim acquire NODE HOLDER --expires-at MS
flygraph claim transfer CLAIM HOLDER --expires-at MS
flygraph claim retire CLAIM
flygraph claim get CLAIM
flygraph claim list
flygraph claim history CLAIM
```

`claim retire` uses the claim id.

`claim list` returns leases that are not retired and that satisfy `effectiveTime < expiresAt`.

A lease on a retired node stays in `claim list` until the lease expires or the claim retires.

To complete leased work, retire the claim, then retire the node if the node must leave the live set.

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

If an id lookup or write fails for an id, and that id is minted, the object also writes `actualType`.

`actualType` is `genesis`, `vocab`, `retiredVocab`, `node`, `retiredNode`, `edge`, `retiredEdge`, `claim`, `retiredClaim`, or `event`.

`node`, `edge`, and `claim` apply only to the canonical entity id.

A `node label`, `edge label`, or retire event id is `event`.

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
| 3 | notFound | The store is absent. A `*Unknown` reject occurs. A live node is absent. |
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
5. Read work with `node ready`. Use `--depends-on` when an edge kind marks a blocker.
6. Acquire a claim with `claim acquire`.
7. Change node metadata with `node label`.
8. Retire the claim with `claim retire`.
9. Use `--as-of` to read a prior event.

Use `--now` in tests.

Keep each command as one process.

Read the JSON object.

Use the exit code to select the next action.
