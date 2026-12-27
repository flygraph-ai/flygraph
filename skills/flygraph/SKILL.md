---
name: flygraph
description: Coordinate agent state through a local event-sourced ledger whose projected view is a typed, leased directed multigraph (flygraph 2.x CLI). Use when an agent records multi-kind nodes, typed edges, expiring claims, or event history in $CWD/.flygraph/.
license: MIT
compatibility: Requires the flygraph 2.x CLI on macOS, Linux, or Windows. Keep the store in $CWD/.flygraph/ or in an explicit --dir path on a local disk.
---

# flygraph

Preflight, before the first write: run `flygraph --version` and `flygraph status`.
Version 0.2.0 prints plain text. Version 2.x prints JSON. Stop when the binary is not 2.x, or when `status` reports `badVersion` or a legacy `flygraph.db` hint. When `status` reports a missing store and no legacy hint, run `flygraph init`.

Flygraph is an append-only event log. The live view is a typed, leased directed multigraph folded from that log. The agent is the controller. The program has no daemon, query language, or built-in traversal.

## Mental model

- **Headless Turing machine.** The agent is the head. The ledger is the tape. Flygraph has no traversal engine, query language, scheduler, or daemon. The 12 ops terminate. The agent supplies traversal, reasoning, and control flow.
- **Express through the vocabulary.** Use `vocab add`, multi-kind nodes, typed edges, and expiring claims. Put a related id on an edge or a claim. Keep descriptive text in `--value`. `node ready` reads kinds and edges. Put state that `node ready` must act on in a kind.
- **History is append-only.** Retire appends an event. Nodes, kinds, and edges stay readable with `--as-of ID` and `event list`. `--as-of ID` reads leases at that checkpoint time. Pass `--now MS` with `--as-of` to evaluate expiry at that clock.

The default store is `$CWD/.flygraph/`. `--dir PATH` selects another store. JSON is the default stdout. Errors are JSON on stderr. Keep each command as one process. Read the JSON object. Use the exit code for the next action.

Read `flygraph --help` and `flygraph GROUP SUBCOMMAND --help` for flags. Read `docs/guide.md` in the repository for migration, crash recovery, and the full command reference.

## Permissions

Interactive agent hosts often ask before each shell command. Allow the `flygraph` command prefix in that host. In Claude Code, allow `Bash(flygraph:*)`. Run `flygraph` as its own process. A pipe such as `flygraph node list | jq` does not match a `flygraph` command-prefix allow rule.

## Store

Install the `flygraph` 2.x binary from `https://github.com/flygraph-ai/flygraph/releases`. Put it on `PATH`. Keep `.flygraph/` out of version control.

```
flygraph --version
flygraph status
flygraph init
flygraph --dir ./store init
```

`--version` on 2.x writes `{"ok":true,"name":"flygraph","version":"2.1.1"}`. `status` and `store` return the same metadata, including `formatVersion`. A missing store is exit 3. A version 1 log is `badVersion`. A directory with `flygraph.db` and no `log` is a legacy 0.x store: every command returns exit 2 `legacyStore`. Version 2 does not convert that store. The 0.2.0 and 1.x recipes are in `docs/guide.md`.

`--now MS` sets Unix milliseconds. Use `--now` in tests. `--wait MS` waits for the store lock. `--as-of ID` reads state after event `ID`. Without `--now`, claim observers use that checkpoint time. Write commands refuse `--as-of`.

## Vocabulary and nodes

Register every node kind and every edge kind before use.

```
flygraph vocab add task
flygraph vocab add depends
flygraph vocab add done
flygraph vocab list
flygraph node create --key t1 --kind task --value write-spec
flygraph node create --key t2 --kind task --value review-spec
flygraph node get --key t1
flygraph node list --kind task
flygraph node list --all-of task --value write-spec --value-kind task
flygraph node set-kind --key t1 --kind task --value write-spec-v2
flygraph node set-kind --key t2 --kind done
flygraph node unset-kind --key t2 --kind done
flygraph node history --key t1
```

A create, set-kind, unset-kind, retire, acquire, or transfer write returns a log-assigned integer `id`. Use that `id` later. `--key KEY` names a node on `node create`, `node get`, `node list`, `node set-kind`, `node unset-kind`, `node retire`, and `node history`. `--kind KIND=VALUE` sets that kind value. Repeat `--kind` to write more than one kind. A value that starts with `--` needs `--value=--TEXT`. `--value-file PATH` and `--value-file -` keep a trailing newline. `--value TEXT` does not add a newline.

`node list --kind` keeps nodes that have that kind. Repeat `--kind` to keep nodes that have any named kind. `--all-of` keeps nodes that have every named kind. `--exclude-kind` drops that kind and wins over `--kind`. `--value TEXT` matches exact kind text. `--value-kind KIND` limits that match to one kind.

Put related node ids on typed edges. Keep descriptive text in `--value`.

## Edges

```
flygraph edge record --src-key t1 --dst-key t2 depends
flygraph edge list --kind depends
flygraph edge list --src-key t1
```

`edge record SRC DST KIND` records a typed edge. The `src` node depends on the `dst` node when that kind is a blocker. `--src-key KEY` and `--dst-key KEY` name endpoints. `--key` on `edge record` is `unexpectedFlag`. A second live edge with the same `src`, `dst`, and kind is `edgeExists`. `edge list` and `edge get` write integer `src`/`dst` and `srcKey`/`dstKey`.

## Ready work

Bare `node ready` treats every active edge kind as a blocker. That default is the specified rule. On a graph with more than one edge kind, always pass `--depends-on KIND`.

`--done-kind KIND` lets a live `dst` with that kind unblock dependants and drops nodes that carry that kind from the ready list.

```
flygraph node ready --depends-on depends
flygraph node ready --depends-on depends --done-kind done --kind task
flygraph node unclaimed --kind task
```

An active edge blocks `src` when `--depends-on` is empty or contains that edge kind, `dst` is live, and `dst` has no `--done-kind`. `node unclaimed` returns live nodes with no active claim and does not inspect edges. `--strict` fails when a filter kind is unknown. Without `--strict`, an unknown filter kind keeps exit 0 and JSON appends `unknownKinds`.

## Claims

```
flygraph claim acquire --node-key t1 agent-a --ttl-ms 60000
flygraph claim list --node-key t1
flygraph claim acquire --node-key t2 agent-a --ttl-ms 60000
```

`claim acquire` and `claim transfer` need exactly one of `--expires-at MS` or `--ttl-ms MS`. `--node-key KEY` names the node. `--key` on `claim acquire` is `unexpectedFlag`. `claim transfer` retires the old claim and writes a new claim id. `claim get` writes `leased`, `expired`, or `retired`. `node retire` drops that node's leases from `claim list`. `--as-of` before the retire still lists them. `claim get` still returns the stored row.

Complete leased work in this order: `claim list`, `claim retire CLAIM`, then `node set-kind` with the done kind, or `node retire` when the node must leave the live set.

## Batch and history

```
flygraph event list --tail 10
flygraph --as-of 2 node list
flygraph batch < ops.json
```

`batch` reads a JSON array or one JSON object per line on stdin. `ops.json` holds that payload. Each object needs `"op"` and that op's fields. A batch op can name a node with `node`, `nodeKey`, or `nodeOp`, and an edge endpoint with `src` / `srcKey` / `srcOp` and `dst` / `dstKey` / `dstOp`. `--expect-last-id N` refuses the batch when the last event id is not `N`. `batch --replay` writes each op at that op's `time`. Create the target store with `--now` equal to the source genesis time before `batch --replay`.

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

## Exit codes

| Code | Meaning |
|---|---|
| 0 | The command succeeds. |
| 2 | The command line is not valid. |
| 3 | The store or the id is not found. |
| 4 | A conflict occurs. |
| 5 | An invariant fails. |
| 6 | A storage fault occurs. |

On exit 3, match `category` or `exit`. An id lookup writes `kind` as `store`, `node`, `edge`, `claim`, `event`, or `key`. `flygraph entity ID` writes the entity type of that id.

## Agent workflow

1. Run the preflight. Create the store with `flygraph init` when `status` reports a missing version 2 store.
2. Add each kind with `vocab add`.
3. Create nodes with `node create`. Pass `--key` for a stable caller key.
4. Record a typed edge when a node refers to another node.
5. Read work with `node ready --depends-on KIND`. Add `--done-kind KIND` when finished nodes must leave the ready set.
6. Acquire a claim with `claim acquire` and exactly one of `--expires-at MS` or `--ttl-ms MS`. Pass `--wait MS` when another writer may hold the lock.
7. Change kinds with `node set-kind` and `node unset-kind`.
8. Retire the claim. Mark finished work with a done kind, or retire the node.
9. Use `--as-of`, `event list`, and `batch --replay` to read or copy history.
