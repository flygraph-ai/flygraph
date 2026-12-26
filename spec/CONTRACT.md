# Flygraph contract

The Lean files in `spec/lean/` are the specification. This file is an index. If they disagree, Lean is correct.

Work order: Lean, oracle, tests, source. Timestamps are Unix milliseconds in `i64`. File locks and the clock are not in the model.

## File header

`R7Header.lean`. 32 bytes, little-endian.

| Offset | Bytes | Value |
|---|---|---|
| 0 | 8 | Magic `46 4C 59 47 52 41 50 48` (`FLYGRAPH`) |
| 8 | 4 | `FORMAT_VERSION` = 1 |
| 12 | 4 | Flags = 0 |
| 16 | 8 | First sequence number = 1 |
| 24 | 4 | Reserved = 0 |
| 28 | 4 | CRC32C of bytes 0 to 27 |

The reader checks length, magic, version, then the other fields and the checksum. Errors: `corruptHeader`, `badVersion`. Any version other than 1 is `badVersion`. A file with fewer than 32 bytes is `corruptHeader`. A file with the old magic `FLYG_LOG` is `corruptHeader`. A change to one header byte is always refused.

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
| `0x13` | `createNode` | kind, optional value |
| `0x14` | `labelNode` | node, kind, optional value |
| `0x15` | `retireNode` | node |
| `0x16` | `createEdge` | source, destination, kind |
| `0x17` | `labelEdge` | edge, kind |
| `0x18` | `retireEdge` | edge |
| `0x19` | `acquireClaim` | node, holder, expiry |
| `0x1A` | `retireClaim` | claim |
| `0x1B` | `transferClaim` | old claim, holder, expiry |

A new node, edge or claim has the ID of its event. No kind name is reserved.

## Rejections

`R1Rules.lean`. The first broken rule is the result. All operations check `tooLarge`, `idsExhausted`, `clockRewind` first. The maximum event ID is 2^63 - 1.

| Operation | Then, in this order |
|---|---|
| `addKind` | `kindWasRetired`, `kindExists` |
| `retireKind` | `kindUnknown`, `kindAlreadyRetired` |
| `createNode` | `kindInactive` |
| `labelNode` | `kindInactive`, `nodeUnknown`, `nodeRetired` |
| `retireNode` | `nodeUnknown`, `nodeRetired` |
| `createEdge` | `kindInactive`, `endpointUnknown`, `endpointRetired` |
| `labelEdge` | `kindInactive`, `edgeUnknown`, `edgeRetired`, `endpointRetired` |
| `retireEdge` | `edgeUnknown`, `edgeRetired` |
| `acquireClaim` | `claimNodeUnknown`, `claimNodeRetired`, `expiryNotFuture`, `nodeHeld` |
| `retireClaim` | `claimUnknown`, `claimAlreadyRetired` |
| `transferClaim` | `claimUnknown`, `claimAlreadyRetired`, `transferNodeRetired`, `claimExpired`, `expiryNotFuture` |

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
| `activeNodes` | Live nodes with the latest kind and value | Node ID, ascending |
| `activeEdges` | Live edges with two live endpoints, the latest kind and the fixed endpoints | Edge ID, ascending |
| `activeClaims(ts)` | Leases that are not retired, with `ts < expiresAt` | Claim ID, ascending |

- For the past, use `asOf` first, then the observer.
- `asOf(id)` needs `id` of 1 or more. If `id` is after the last event, the result is the current state.
- Get `ts` for `activeClaims` from `effectiveTime`. Then each node has one active claim or none.
- `activeClaims` does not check the node. A lease on a retired node stays active until it expires or is retired.

## Trace runner

`R8Trace.lean` reads a file argument or stdin. The first line is the number of logs. Each log is an event count, then one line for each event: `<seq> <ts> <payload hex>`. An empty payload is `-`.

Each log prints `empty` or its state, oldest row first, then `ok` or `fault <expected seq> <reason>`.

| Line | Fields |
|---|---|
| `state` | Last ID, last time, counts of events, kinds, nodes, edges, claims |
| `event` | ID, time |
| `kind` | Event ID, kind, `add` or `retire` |
| `node` | Event ID, node, then `labeled` kind value, or `retired` |
| `edge` | Event ID, edge, source, destination, then `linked` kind, or `retired` |
| `claim` | Event ID, claim, node, holder, `leased` or `retired`, expiry |

Text prints as lowercase hex. Empty text prints as `-`. A value prints as `none` or `some:<hex>`.

The runner exits with an error for bad counts, bad numbers, numbers out of range, missing lines, or text after the last log. Blank lines at the end are permitted. The runner accepts payloads of 200,000 bytes or less. It refuses payloads from 200,001 to 16,777,171 bytes. Larger payloads go to replay, which gives `undecodable`.

## Checks

Lean 4.37.1, no Lake, no Mathlib. Compile in this order: `Frame`, `R1Rules`, `R2Facts`, `R3Codec`, `R4Replay`, `R7Header`, `Observers`, `R8Trace`. Lean must print nothing. `leanchecker --fresh` must pass on each module. The only permitted axioms are `propext`, `Classical.choice` and `Quot.sound`.

| File | SHA-256 |
|---|---|
| `lean-toolchain` | `8fb7c58358b1b6d48fcc33c9b1346e0b3e1e0fca517e1e3c0f8d36860b75c205` |
| `lean/Frame.lean` | `5d457f1642c47bed5364d9d4ac659c7f2d4574f0634c4e51acd82a5d4530804c` |
| `lean/R1Rules.lean` | `68d920ad6a696ea6644e7bbdd120634460eede76ae24bf18d663f9cd746eff8f` |
| `lean/R2Facts.lean` | `c167218b01e081f4f76533bb04b42b0ee9d7d8dff05d35411799977e95627112` |
| `lean/R3Codec.lean` | `93bca4e207adea7243d14060c7261fe58168e49385e5dc332c6adff9d32c0cdf` |
| `lean/R4Replay.lean` | `50512c82403b7cec6a6ca46ff7620e835b38e91d66e54f657d42f71325dff5d6` |
| `lean/R7Header.lean` | `2ada15eeb70f7053c2d570b9aee287c6b4a6810feb10729feda8204f68ed42f9` |
| `lean/Observers.lean` | `959b491eb8a18c6a0829ff6574eeed0a33850745188267cc3bef6ee047ca5624` |
| `lean/R8Trace.lean` | `7a3b10e041a638622ea3e51a4ed95f2244761c023d953f2123476ad96858716f` |
