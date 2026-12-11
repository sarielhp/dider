# Plan: re-key a paper's bibliography and citations in one command

> **Status: implemented** (`src/commands/fix_keys.rs`). The user chose different names than the
> `--rekey` flag proposed below: `dider latex fix-keys <paper.tex>` re-keys the bibliography and
> rewrites the `\cite` keys, and the former cite-only behavior is `dider latex fix-keys-one`. The
> dry run is `-c/--dry-run`; backups follow `bibfile format -i` (`<file>.bak`, `--no-backup`).
> Discovery never picks the globally configured main bibliography (pass it with `-b`), and the old
> `<stem>.bib` fallback is not used for re-keying.

## Problem

Standardizing citation keys for a paper takes two commands today:

```
dider bibfile format keys -i references.bib
dider latex fix-keys paper.tex
```

These should happen in one command, with dider finding the paper's bibliography on its own.

## Current state

`latex fix-keys` already finds the bibliography without help: if `-b` is not given, it reads
`\bibliography{...}` / `\addbibresource{...}` and follows `\input` (see `resolve_fixes_source` in
`src/commands/fix_keys.rs`). The only missing step is re-keying those `.bib` files before the
`\cite` commands are rewritten.

## Proposal: `latex fix-keys --rekey`

```
dider latex fix-keys --rekey paper.tex
```

1. Find the `.bib` files from the `.tex` file, or use `-b`.
2. Re-key each one with the same code as `bibfile format keys -i`, which writes the former-key
   comments. Accept `-s/--key-style` and pass it through.
3. Rewrite the `\cite` keys in the `.tex` file and its `\input` files, as `fix-keys` does now.

### Why a flag rather than a new default or a new command

- **Shared `.bib` files:** a `.bib` file used by several papers should be re-keyed only on purpose.
  Without `--rekey`, `fix-keys` keeps its current job of applying renames already recorded in the
  `.bib`, which is also how the other papers that use the same file get updated later.
- **One canonical command:** a separate `latex rekey` command would largely repeat `fix-keys`,
  and `AGENTS.md` asks for a minimal command set.

## Requirements

- **Atomicity:** write the new `.bib` and `.tex` files to temporary files and swap them in only
  once both succeed. A failure halfway through must not leave the bibliography re-keyed while the
  paper still cites old keys.
- **Several `.bib` files:** re-key each one, and stop with an error if two of them would end up
  with the same new key. Reuse the mapping-conflict check `fix-keys` already has.
- **Dry run:** add a preview mode that prints the old → new key mapping and writes nothing.
- **Macros:** re-keying must keep `@string` definitions and macro references intact.

## Alternative considered

A `-t/--tex <FILE>` option on `bibfile format keys` that updates the paper after re-keying.
Rejected: a bibliography command would then be editing `.tex` files, which belongs under `latex`.

## Tests

- End-to-end: a `.tex` file with `\bibliography{refs}` and non-standard keys; after `--rekey`,
  the `.bib` keys are standardized, former-key comments are present, and every `\cite` uses the
  new keys, including in `\input` files.
- Running `--rekey` twice in a row changes nothing the second time.
- Conflicting new keys across two `.bib` files cause an error, and no file is changed.
- A simulated failure partway through leaves both files unchanged.
- Dry run writes nothing.
- Help, the `-E` examples and the `-h` line limit are updated for the new flag.
