# flygraph

flygraph is a command-line graph store.

The program writes an append-only event log.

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
