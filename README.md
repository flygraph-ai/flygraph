# flygraph

flygraph is a local event-sourced coordination ledger.

The program writes an append-only event log.

The program folds that log into a typed, leased directed multigraph view.

The format version is 2.

The default store directory is `.flygraph` in the current working directory.

Use `--dir` to set a different store directory.

## Build

Build the program with Cargo.

```
cargo build --release --locked
```

The executable name is `flygraph`.

## Start

Create a store.

```
flygraph init
```

Add a kind.

```
flygraph vocab add person
```

Create a node.

```
flygraph node create --kind person --value ada
```

Read the node list.

```
flygraph node list
```

Bare `node ready` treats every active edge kind as a blocker.

This rule differs from version 0.2.0 and from version 1.x.

Pass `--depends-on KIND` to treat only that edge kind as a blocker.

The program writes JSON on stdout.

Use `--format text` for text output.

Use `--now` to set the clock in Unix milliseconds.

Use `--as-of` to read a past event id.

Use `--key KEY` to name a node on `node get`, `node set-kind`, `node unset-kind`, `node retire`, and `node history`.

`node history --key KEY` can read a live key or a retired key.

Use `--src-key KEY` and `--dst-key KEY` on `edge record` and `edge list`.

Use `--node-key KEY` on `claim acquire` and `claim list`.

A batch op can name a node with `nodeKey`, `srcKey`, or `dstKey`.

A batch op can name a node created earlier in the same batch with `nodeOp`, `srcOp`, or `dstOp`.

Use `batch --expect-last-id N` to refuse the batch when the last event id is not `N`.

Use `batch --replay` to write each op at the `time` in that op.

Create the target store with `--now` equal to the source genesis time before `batch --replay`.

Use `export-v1` to read a version 1 log and write `batch --replay` ops.

Use `--limit N`, `--tail N`, and `--ids-only` on `edge list`.

When `--limit` or `--tail` is active on `edge list`, JSON includes `total` and `truncated`.

Use `--limit N` and `--tail N` on `event list`.

When `--limit` or `--tail` is active on `event list`, JSON includes `total` and `truncated`.

## Exit codes

| Code | Meaning |
|---|---|
| 0 | The command succeeds. |
| 2 | The command line is not valid. |
| 3 | The store or the id is not found. |
| 4 | A conflict occurs. |
| 5 | An invariant fails. |
| 6 | A storage fault occurs. |

Read `docs/guide.md` for the command list.

## Agent skills

Install the `flygraph` agent skill from `https://github.com/flygraph-ai/skills`.

Claude Code:

```
/plugin marketplace add flygraph-ai/skills
/plugin install flygraph@flygraph
```

Pi:

```
pi install git:github.com/flygraph-ai/skills
```

Codex and other Agent Skills hosts:

```
npx skills add flygraph-ai/skills --skill flygraph
```
