# 0004: moving the cache into the packed archive (`vigilante shaders migrate`)

Status: tool built, runtime unchanged (nothing reads or writes an archive yet). Date: 2026-12-12.

## Context

The cache keeps one file per translated shader (`<cache>/shaders/00..ff/<62 hex>`) and one per pipeline blob
(`<cache>/pipelines/blobs*/00..ff/<30 hex>`): about 800,000 files. The experiment branch `perf/shader-archive` (cut from
release 2.2.8) packed both into `<cache>/archive/<name>.vad` + `.vai` (design: the hub's
`benchmark/reports/cache-archive-design-2026-12-12.md`). The project will move to that format in later builds. A first start
of a new version translates every shader again (the version is in the loose key) and recompiles pipelines, so a way to carry
the existing cache over is worth more than the format alone.

## Decision

- The archive module (`vg-pipeline::archive`) is ported to this line as it was on the experiment branch, plus: a read-only
  `Reader` (open, list, verify, never writes, never cuts a torn tail) and `Archive::put_tagged / tag_with / contains /
  version_mask` so an import keeps the tags of its source. The runtime read path is untouched: no game code opens an archive.
- `vigilante shaders migrate create | import | verify | list`. Dry run is the default; `--apply` does it.
  - The source is only read. A new archive is built in `<out>/.migrate/`, checked, then renamed in (data file, then index).
    An archive already in place is appended to: earlier records are never rewritten, a key already there is skipped.
  - Every entry is checked on the way in (blob header and hash, a shader's whole decode, an archive record's key, length and
    payload hash). What fails is skipped and counted with its reason.
  - Loose files carry no version (it is hashed into their name), so `create` tags what it makes with `--tag` (this build's
    version). `--modified-since DATE` is the only handle on files of older builds. `import` takes only entries tagged with an
    accepted version (`--from-version`, default this build's) and says why it refuses the rest.
- The launcher's SETUP page proposes the move (a row with counts and an estimate, a Migrate button, Cancel). It scans read-only;
  nothing starts without the click; the work is a child `vigilante.exe` so Cancel is a kill and the next run resumes.

## Consequences and open questions (the user decides)

1. **Shader keys.** A loose shader's key includes the package version; the experiment's archive mode removed it and tags
   entries with versions instead. Migrated shaders keep their loose key, so a runtime that drops the version from the key
   cannot find them (blobs are unaffected: their names hash translated code, not the version). Either the archive runtime keeps
   the version in the shader key for one release, or shaders are migrated only for the same version.
2. Loose files cannot be told apart by version; `create` tags all with one version.
3. The format has no compression and keeps 128-bit keys; changing either changes the format number.
4. Two renames publish a new pair (data, then index): a reader that opens between them sees an empty index (everything rebuilt),
   never wrong data. The tool refuses to apply while another `vigilante.exe` runs unless told.
5. Rebuild-time figures in the launcher are assumed rates, not measurements.
