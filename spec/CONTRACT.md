# Flygraph contract

The Lean files in `spec/lean/` are the specification. This file is an index. If they disagree, Lean is correct.

Work order: Lean, oracle, tests, source. Timestamps are Unix milliseconds in `i64`. The clock is not in the model. `R5Store.lean` models durable bytes, pending bytes, poison, torn-tail recovery, the reader-writer lock, and store lifecycle.

## File header

`R7Header.lean`. 32 bytes, little-endian.

| Offset | Bytes | Value |
|---|---|---|
| 0 | 8 | Magic `46 4C 59 47 52 41 50 48` (`FLYGRAPH`) |
| 8 | 4 | `FORMAT_VERSION` = 2 |
| 12 | 4 | Flags = 0 |
| 16 | 8 | First sequence number = 1 |
| 24 | 4 | Reserved = 0 |
| 28 | 4 | CRC32C of bytes 0 to 27 |

The reader checks length, magic, version, then the other fields and the checksum. Errors: `corruptHeader`, `badVersion`. Any version other than 2 is `badVersion`. A version 1 header is `badVersion`. A file with fewer than 32 bytes is `corruptHeader`. A file with the old magic `FLYG_LOG` is `corruptHeader`. A change to one header byte is always refused.

## Frames

`Frame.lean`. Frames follow the header.

| Part | Bytes | Value |
|---|---|---|
| `len` | 4 | Body length, 4 to 16,777,216 |
| `len_crc` | 4 | CRC32C of the 4 `len` bytes |
| `body` | `len` | Event count `u32`, then the events |
| `body_crc` | 4 | CRC32C of the body |

A frame is `len` + 12 bytes. All integers are little-endian.

Event: sequence `u64`, timestamp `i64`, payload length `u32`, payload. A frame has one or more events. The frame is the atomic write.

`MAX_PAYLOAD` = 16,777,171 bytes. A frame that holds genesis and one maximum event has a body of exactly 16,777,216 bytes.

### Open

Do these steps at each frame, in this order:

1. No more bytes: the log is clean.
2. Fewer than 8 bytes remain: the tail is torn. Remove it.
3. `len_crc` is wrong: stop with `badLengthChecksum`.
4. `len` is less than 4 or more than 16,777,216: stop with `badLength`.
5. Fewer than `len` + 4 bytes remain: the tail is torn. Remove it.
6. `body_crc` is wrong: stop with `badChecksum`.
7. The body has zero events, a bad event, or extra bytes: stop with `badBody`.

"Remove" keeps all frames before the tail. "Stop" gives the frames before the damage and the offset of the damaged frame. It does not change the file. Do not skip a frame.

A change to one byte of a complete frame always stops open at that frame. A change in `len` or `len_crc` gives `badLengthChecksum`, even if the file ends after those 8 bytes. A change in `body` or `body_crc` gives `badChecksum`.

**Limits:** open cannot tell a file that was cut short from a torn write. It keeps the whole frames. A tail of 8 or more zero bytes is damage, not a torn tail.

Append: the store writes one frame only if the expected sequence number is the last sequence number plus 1.

## Payloads

`R3Codec.lean`. Text is a `u32` byte length and UTF-8 bytes. Optional text is `00`, or `01` and text. IDs are `u64`. All bytes must be used.

| Tag | Record | Fields |
|---|---|---|
| `0x10` | genesis | none |
| `0x11` | `addKind` | kind |
| `0x12` | `retireKind` | kind |
| `0x13` | `createNode` | optional key, kind, optional value |
| `0x14` | `setNodeKind` | node, kind, optional value |
| `0x15` | `unsetNodeKind` | node, kind |
| `0x16` | `retireNode` | node |
| `0x17` | `createEdge` | source, destination, kind |
| `0x18` | `labelEdge` | edge, kind |
| `0x19` | `retireEdge` | edge |
| `0x1A` | `acquireClaim` | node, holder, expiry |
| `0x1B` | `retireClaim` | claim |
| `0x1C` | `transferClaim` | old claim, holder, expiry |

A new node, edge or claim has the ID of its event. No kind name is reserved. An empty kind name is not valid. An empty key is not valid.

## Rejections

`R1Rules.lean`. The first broken rule is the result. All operations check `tooLarge`, `idsExhausted`, `clockRewind` first. The maximum event ID is 2^63 - 1.

| Operation | Then, in this order |
|---|---|
| `addKind` | `emptyKind`, `kindWasRetired`, `kindExists` |
| `retireKind` | `emptyKind`, `kindUnknown`, `kindAlreadyRetired` |
| `createNode` | `emptyKey`, `keyWasRetired`, `keyExists`, `kindInactive` |
| `setNodeKind` | `kindInactive`, `nodeUnknown`, `nodeRetired` |
| `unsetNodeKind` | `nodeUnknown`, `nodeRetired`, `nodeKindNotPresent` |
| `retireNode` | `nodeUnknown`, `nodeRetired` |
| `createEdge` | `kindInactive`, `endpointUnknown`, `endpointRetired`, `edgeExists` |
| `labelEdge` | `kindInactive`, `edgeUnknown`, `edgeRetired`, `endpointRetired`, `edgeExists` |
| `retireEdge` | `edgeUnknown`, `edgeRetired` |
| `acquireClaim` | `claimNodeUnknown`, `claimNodeRetired`, `expiryNotFuture`, `nodeHeld` |
| `retireClaim` | `claimUnknown`, `claimAlreadyRetired` |
| `transferClaim` | `claimUnknown`, `claimAlreadyRetired`, `transferNodeRetired`, `claimExpired`, `expiryNotFuture` |

A key stays reserved after the node is retired. A live node may have zero kinds. `createNode` writes one node row and one node-kind row at the same event ID.

`R2Facts.lean` proves that a check with facts gives the same result as a check with rows.

## Replay

`R4Replay.lean`. Replay stops at the first bad event. It returns the state before that event and `(expected sequence, fault)`.

Faults, in check order: `wrongSeq`, `undecodable`, then `missingGenesis` or `repeatedGenesis`, then `rejected` and the rejection name.

If open also found frame damage, a replay fault is earlier in the log. Report the replay fault first.

The writer uses `effectiveTime`: the larger of the clock and the last event time.

## Observers

`Observers.lean`. The results are functions of the state only.

| Observer | Result | Order |
|---|---|---|
| `asOf(id)` | The state after event `id`. Same as a replay of the first `id` events. | Row order |
| `kindsOf` | Kinds that are listed and not retired | Oldest first |
| `unknownKinds(kinds)` | Names that are not listed. A retired kind is listed. | Name, ascending |
| `entityType(id)` | One of 10 types, or `unknown` | none |
| `nodeView(n)` | Live node, key, and kinds | Kind name, ascending |
| `nodeByKey(key)` | The live node with that key, if one exists | none |
| `activeNodes` | Live nodes | Node ID, ascending |
| `nodesFiltered` | Live nodes that match kind filters and an optional value | Node ID, ascending |
| `ready(ts)` | Live nodes that are not held | Node ID, ascending |
| `readyFiltered` | Ready nodes that match kind filters, carry no `doneKinds` kind, and are not blocked | Node ID, ascending |
| `unclaimedFiltered` | Ready nodes that match kind filters | Node ID, ascending |
| `activeEdges` | Live edges with two live endpoints, the latest kind and the fixed endpoints | Edge ID, ascending |
| `edgesFiltered` | Active edges that match optional kind, source and destination | Edge ID, ascending |
| `activeClaims(ts)` | Leases on live nodes that are not retired, with `ts < expiresAt` | Claim ID, ascending |
| `claimsFiltered(ts, node)` | Active claims, optionally for one node | Claim ID, ascending |

- For the past, use `asOf` first, then the observer.
- `asOf(id)` needs `id` of 1 or more. If `id` is after the last event, the result is the current state.
- Get `ts` for `activeClaims` from `effectiveTime`. Then each node has one active claim or none.
- `activeClaims` keeps a lease only while its node is live.
- `nodesFiltered` with no value kind matches any active kind whose value equals the given text.
- An active edge `(src, dst, k)` blocks `src` in `readyFiltered` when `dependsOn` is empty or contains `k`, `dst` is live, and `dst` has no active kind in `doneKinds`.
- `readyFiltered` omits a ready node that has any active kind in `doneKinds`. Empty `dependsOn` still treats every active edge kind as a blocker.

## Trace runner

`R8Trace.lean` reads a file argument or stdin. The first line is the number of logs. Each log is an event count, then one line for each event: `<seq> <ts> <payload hex>`. An empty payload is `-`.

Each log prints `empty` or its state, oldest row first, then `ok` or `fault <expected seq> <reason>`.

| Line | Fields |
|---|---|
| `state` | Last ID, last time, counts of events, kinds, nodes, node kinds, edges, claims |
| `event` | ID, time |
| `kind` | Event ID, kind, `add` or `retire` |
| `node` | Event ID, node, then `create` key, or `retire` |
| `nodekind` | Event ID, node, kind, then `set` value, or `unset` |
| `edge` | Event ID, edge, source, destination, then `linked` kind, or `retired` |
| `claim` | Event ID, claim, node, holder, `leased` or `retired`, expiry |

Text prints as lowercase hex. Empty text prints as `-`. A value prints as `none` or `some:<hex>`. A missing key prints as `-`.

The runner exits with an error for bad counts, bad numbers, numbers out of range, missing lines, or text after the last log. Blank lines at the end are permitted. The runner accepts payloads of 200,000 bytes or less. It refuses payloads from 200,001 to 16,777,171 bytes. Larger payloads go to replay, which gives `undecodable`.

## Store

`R5Store.lean`. Disk state is durable bytes, pending bytes, and a poison flag. The same module models store lifecycle. `beginWrite` appends to pending. `syncAll` moves pending to durable. `failWrite` sets poison. After poison, `beginWrite` is refused and a torn tail stays recoverable to the durable prefix. `crash(k)` keeps durable plus the first `k` pending bytes and clears pending.

An exclusive writer truncates a torn tail. A shared reader refuses `Torn` and does not change the file. Mid-log damage stays in the file and sets the store halted. A halted store refuses `beginWrite` and does not change the file. The lock is `unlocked`, `shared n`, or `exclusive`. `beginWrite`, `syncAll`, and exclusive `recoverTorn` run only while the lock is `exclusive`. A shared reader may read only while the lock is `shared n`. A writer and a reader do not hold the lock at the same time. Two writers do not hold the lock at the same time.

This module does not model POSIX calls, inodes, or page-cache reordering.

## Store lifecycle

`R5Store.lean`. A store directory holds `lock` and `log`. Uncommitted `log.tmp` is ignored by classification and open.

States: `absent`, `lockOnly` (`lock` without `log`), `headerOnly` (valid v2 header, zero frames, clean or torn), `complete` (valid v2 header, one or more frames, clean or torn, with or without `lock`), `halted`, `badHeader`, `badPath`, `legacy`.

Only `create` (`init`) creates directories, `lock`, `log`, the header, or genesis. `create` writes header and genesis atomically via `log.tmp`, `sync_all`, `rename`, and directory sync. On `headerOnly`, `create` truncates any torn tail, appends genesis, and reports `completedGenesis`. On `complete`, `create` behaves as `openWrite` with `created = false` and appends no events.

`openWrite` and `openRead` refuse `absent`, `lockOnly`, and `headerOnly` without changing disk. `openRead` never changes disk and refuses a missing `lock` with `lockMissing`. `create` and `openWrite` classify `log` before they create `lock`. They refuse `halted`, `badHeader`, `badPath`, and `legacy` without creating `lock`. After they take the lock they classify again and act on that second result. `openWrite` recreates a missing `lock` and truncates a torn tail only on `complete`, reporting `recreatedLock` and `truncatedTorn`. A process reports `recreatedLock` only when that process created the `lock` file. Every disk change by `openWrite` produces a non-empty `repairs` list; every disk change by `create` sets `created = true` or produces a non-empty `repairs` list.

Every result of a write command, including `init`, carries `repairs`. On a write open, the list is empty exactly when the disk did not change. On `init`, the list is empty and `created` is `true` when `init` creates the store. Otherwise the list is empty exactly when the disk did not change. `created` appears only on a successful `init`. A refused state or an input error gives an error result with `repairs: []` and no `created`. A write error after a successful open reports the repairs that open made. The CLI reads `--value-file` and parses `batch` input before it opens the store.

## Checks

Lean 4.37.1, no Lake, no Mathlib. Compile in this order: `Frame`, `R1Rules`, `R2Facts`, `R3Codec`, `R4Replay`, `R7Header`, `R5Store`, `Observers`, `R8Trace`. Lean must print nothing. `leanchecker --fresh` checks the three root modules `R7Header`, `R8Trace` and `R5Store`. That check transitively kernel-checks every imported Lean spec module. The only permitted axioms are `propext`, `Classical.choice` and `Quot.sound`.

| File | SHA-256 |
|---|---|
| `lean-toolchain` | `8fb7c58358b1b6d48fcc33c9b1346e0b3e1e0fca517e1e3c0f8d36860b75c205` |
| `lean/Frame.lean` | `5d457f1642c47bed5364d9d4ac659c7f2d4574f0634c4e51acd82a5d4530804c` |
| `lean/R1Rules.lean` | `96029a386e8e0b48cf5ebb8bc79e4134b5642eb2e623459375e5de4707674df0` |
| `lean/R2Facts.lean` | `ea95cc5d3c83bfc27c8ed5b654aba4d1b3677fbcf727f6056f82ce57175e9e2c` |
| `lean/R3Codec.lean` | `e45d71f8f3270370f336d7fb5f4ce0bab60fe072f17c85828cecf21c462b7b71` |
| `lean/R4Replay.lean` | `9901d6e61a65cdba3df99254bd730669c9a04853d12881e7c305beb2c1333c6a` |
| `lean/R5Store.lean` | `45ddc245bab144bd066c871541b38bbb278fd12ab20bba845e7cc7fc9f22c26b` |
| `lean/R7Header.lean` | `ac3c9303cd216e86ed9c0eaef279d5974864b7aa45330da832c2d0d75d381a33` |
| `lean/Observers.lean` | `de1d8ab1f997666bbb3859d3f46d74007d9e55fd6152b417b8df42b02bd2da6d` |
| `lean/R8Trace.lean` | `4918fa3c82e6a56494a2e55ddcc3a1165bb418c978cf3c6a323253b97485c1cb` |
