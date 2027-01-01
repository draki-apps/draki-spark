# BDD Testing Guidelines

Rules for writing and maintaining Behave BDD tests under `tests/bdd/`.

## Status Tracking

- `tests/bdd/BDD_STATUS.md` MUST be updated after every BDD run, whether the run
  is the full suite or a targeted scenario.
- The status file MUST list every scenario. The stable key MUST be the feature
  path plus the scenario name; line numbers are FORBIDDEN because they drift
  whenever a feature is edited.
- Every scenario row MUST carry a sequence number in the `#` column, numbered
  continuously across the platform-tagged and platform-neutral tables.
- Platform-tagged scenarios (`@linux`, `@macos`, `@windows`) and
  platform-neutral scenarios MUST stay in separate tables. A platform column
  MUST carry `-` when the scenario has no tag for that platform or carries
  `skip-<platform>`.
- Use `[x]` for a pass, `[ ]` for a failure or error, `[?]` for a tagged
  scenario the latest round did not run, and `-` for a platform the scenario is
  not tagged for.
- A full platform run MUST refresh every row for that platform. A targeted
  scenario run MUST update the rows it executed and leave every other row
  unchanged.
- The `Last updated` date MUST be the date of the latest run. Adding, removing,
  or renaming a scenario MUST update the status table in the same change.

## Assertions and Verification

- Assertions MUST observe specific signals: trigger badge kind, accent, opened
  URL, calculator title, clipboard `recorded` flag, plugin action payload, toast
  text, or a DevTools node `data-testid` plus its visible text.
- Tautological assertions are FORBIDDEN.
- Asserting raw internal ids that the product never returns on the CLI or never
  renders in the window is FORBIDDEN. Ids that the engine JSON contract returns,
  such as `web:google:` or `clipboard:`, MAY be asserted.
- Readiness MUST be proven by a real probe: the `spark_bdd` process exit status
  and JSON payload, or DevTools `GET /api/health` plus a mapped window. Probing
  readiness by grepping logs for `"started"` is FORBIDDEN.

## State Mutation and Product Surfaces

- Tests MUST exercise the compiled product: `spark_bdd` subcommands over
  `spark_core`, `spark_plugin_host`, and `spark_plugins_builtin`, or the
  `draki-spark` GPUI window.
- Mocks, fake plugin hosts, and in-memory substitutes for the engine are
  FORBIDDEN.
- Modifying SQLite, `plugins_state.json`, `hotkey.json`, or plugin KV files
  directly to simulate a business action is FORBIDDEN. A browse fixture
  directory, or a database the product itself creates, is allowed.
- GUI scenarios MUST drive the real window. They MUST NOT inject result rows.

## Screen Recording

- `@bdd_gui_launcher` scenarios MUST record the Spark window. Passing scenarios
  land in `<artifacts>/videos/success/<slug>.mp4` and failing ones in
  `<artifacts>/videos/failed/<slug>.mp4`.
- Recording starts when the app process starts and is exported before the
  process is stopped. DevTools MP4 export is primary. On Linux, `ffmpeg` x11grab
  is the fallback when DevTools does not produce a file.
- Linux GUI runs without `DISPLAY` MUST go through
  `tests/bdd/docker/xvfb-run-bdd.sh` (Xvfb, Openbox, Lavapipe).
- Each GUI scenario also keeps a DevTools trace, an app log, and a failure PNG
  when the scenario fails. `results.json` and `review.html` MUST be regenerated
  at the end of the run.

## Resource Isolation and Cleanup

- Every scenario MUST get its own temporary `--config-dir` and `--data-dir`.
  Scenarios MUST NOT share clipboard rows, plugin toggles, hotkeys, activation
  history, or WASM KV.
- Steps MUST NOT depend on order produced by another scenario.
- The workspace, the GUI process, and any ffmpeg recorder MUST be released on
  completion, failure, or `SIGINT`/`SIGTERM`.

## Step Definitions and Driver Architecture

- Python drivers MUST be object-oriented classes under
  `tests/bdd/src/spark_bdd/drivers/`. `SparkCliDriver` owns the CLI.
  `GuiLauncherDriver` owns the window. Procedural helper functions inside
  `features/steps/*.py` are FORBIDDEN.
- Step functions MUST be thin: parse arguments, then delegate to
  `context.cli_driver` or `context.gui_driver`.
- Step patterns MUST be quoted and scoped so one parameter cannot swallow the
  next argument.

## Shards

Every scenario MUST carry exactly one of `@bdd_core_search`,
`@bdd_files_and_clipboard`, `@bdd_plugins_and_wasm`, `@bdd_context_and_hotkeys`,
or `@bdd_gui_launcher`. GUI scenarios also carry `@linux @macos @windows`.
`scripts/run_bdd.py --shard <name>` selects `--tags=@bdd_<name>`.
