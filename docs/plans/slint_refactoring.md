# Slint refactoring plan

Status: in progress:
- Step 1: done
- Step 2: done
- Step 3: done
- Step 4: done
- Step 5: pending
- Step 6: pending
- Step 7: pending
- Step 8: pending

## Goals

- Split the single Slint "library" in `sed_manager_gui/sed_manager_gui_slint/ui` into multiple Slint libraries,
  each with its own `slint-project.json`.
- Fix the grouping of files and the circular dependencies between folders.
- Give the data types and callbacks clear names that match the backend.
- Remove duplicated and dead code.

The refactoring should not change the behavior of the application. Bugs found along the way are listed under
[Known bugs](#known-bugs) and are fixed separately.

## Decisions

1. The device callbacks move from the components into globals.
2. The access control tab stays as it is. It has no backend yet, but it is the next major feature.
3. The renames listed under [Renames](#renames) are accepted.

## Current problems

### Structure

- **Folder cycles:** `resources/colors.slint` imports from `widgets`, while `widgets` imports from `resources`.
  Views also import `main_window_geometry.slint` from the root.
- **Incomplete `lib.slint` files:** `data/lib.slint` does not export `Ssc`, `DeviceFeatures`, `AccessControl` and others,
  and `widgets/lib.slint` does not export `PasswordForm` and `PasswordPopup`. Views import the inner files directly.
- **Misplaced code:**
  - `SscLib.accent-color`, `RevertScopeLib` and `RevertAuthorityLib` are presentation, but live in `data`.
  - `algorithm` contains the functions of the data model that are implemented by the backend.
  - `Colors` contains the colors of the activities, not general resources.
- **Callback forwarding:** 18 device callbacks are declared in each of `MainWindow`, `DeviceSwitchView`, and `DeviceView`.
  The locking callbacks are forwarded through two more layers.

### Duplication

- The Apply/Discard/Logout bar appears in three locking tabs, and Logout alone in the fourth. The "Could not discard
  changes" toast is repeated three times.
- The scrolling table with sticky headers appears three times.
- `ConfirmPopup` and `PasswordPopup` have nearly the same frame.
- `DeviceActivityBar` has eight nearly identical buttons.
- The `!command-status.session-busy && !command-status.tper-busy` check is repeated throughout the views.
- `stack_status_view.slint` defines its own `Cell`, which has the same name as the `Cell` widget.

### Dead code

- 19 files have unused imports.
- `eject.svg`, `lock_reset.svg` and `rocket_launch.svg` are not referenced, and some `Icons` and `Colors` entries are
  not used.
- `RevertDeviceView.config` is never set or read.

## Slint project files

The behavior below was tested with a prototype on Slint 1.19.1, the version used by the project:

| Case                                                                | Result                               |
| ------------------------------------------------------------------- | ------------------------------------ |
| A library imports another library, each having its own project file  | Works                                |
| Importing an inner file of a library, e.g. `@model/device.slint`    | Compile error                        |
| Two libraries whose main files import each other                    | Compile error                        |
| Importing an inner file by relative path, e.g. `../model/uid.slint` | **Compiles**, bypassing the library  |
| Rebuild tracking by `slint-build`                                   | Covers project files, code and images |

Consequences:

- Relative imports that leave the library must be rejected by a check of our own on the CI.
- `rerun_if_slint_changed` in `build.rs` becomes unnecessary.
- Globals that Rust accesses must be re-exported from `app/main_window.slint`.

## Target layout

| Library      | Contents                                                                             | Depends on                             |
| ------------ | ------------------------------------------------------------------------------------ | -------------------------------------- |
| `theme`      | Palette, cyclic colors, icons, logo, and their image files                           | -                                      |
| `model`      | Data types, functions implemented by the backend, command globals, preview data      | -                                      |
| `widgets`    | Generic widgets: islands, buttons, forms, popups, tables, toasts                      | `theme`                                |
| `activities` | Discovery, take ownership, activate, change password, revert, stack state            | `theme`, `model`, `widgets`            |
| `locking`    | Login, locking ranges, authorities, access control, shadow MBR                       | `theme`, `model`, `widgets`            |
| `app`        | Main window, side bar, scan button, device view, activity bar                        | All of the above                       |

Each library is a folder in `ui` with a `slint-project.json`. The main file is `lib.slint`, except for `app`, where it is
`main_window.slint`. The top-level `slint-project.json` moves to `ui/app`, and `build.rs` compiles that folder.

Everything stays in the `sed_manager_gui_slint` crate. Rust code sees the same flat list of types as before, e.g.
`ui::Device`.

### File mapping

| Current (in `ui`)                                                                 | New (in `ui`)                                        |
| --------------------------------------------------------------------------------- | ---------------------------------------------------- |
| `widgets/{palette_extra,cyclic_color}.slint`                                      | `theme/`                                             |
| `resources/{icons,logo}.slint`                                                    | `theme/`                                             |
| `../resources/{icons,logo}/`                                                      | `theme/resources/{icons,logo}/`                      |
| `resources/colors.slint`                                                          | `app/activity_colors.slint`                          |
| `data/{device,status,sector,uid}.slint`                                           | `model/`                                             |
| `data/test_data.slint`                                                            | `model/preview_data.slint`                           |
| `data/activity.slint`: `RevertScope`, `RevertAuthority`                           | `model/revert.slint`                                 |
| `data/activity.slint`: `RevertScopeLib`, `RevertAuthorityLib`                     | `activities/revert_device_view.slint`                |
| `data/device.slint`: `SscLib`                                                     | `app/device_side_bar.slint`                          |
| `algorithm/*.slint`                                                               | `model/`, with `_lib` appended to the file names     |
| `main_window_geometry.slint`                                                      | `widgets/`                                           |
| All other files in `widgets/`                                                     | `widgets/`                                           |
| `views/activities/configure_locking_view.slint`                                   | `locking/`                                           |
| `views/activities/locking/*.slint`                                                | `locking/`                                           |
| All other files in `views/activities/`                                            | `activities/`                                        |
| `views/*.slint`                                                                   | `app/`                                               |
| `main_window.slint`                                                               | `app/`                                               |

The `lib.slint` files are recreated for each library.

## Renames

### Data types

| Current                                             | New                                                   | Reason                                           |
| --------------------------------------------------- | ----------------------------------------------------- | ------------------------------------------------ |
| `DiscoveryFeature`                                  | `FeatureDescriptor`                                   | Matches `sed_packet`                             |
| `DiscoveryProperty`                                 | `FeatureProperty`                                     | Follows from the above                           |
| `Discovery.common-features`, `.ssc-features`        | `.common-descriptors`, `.ssc-descriptors`             | They contain descriptors                         |
| `DeviceFeatures`                                    | `FeatureSupport`                                      | Mostly made up of `*-supported` flags            |
| `DeviceConfig`                                      | `SetupState`                                          | State read from the discovery, not settings      |
| `Device.features`, `.config`                        | `.feature-support`, `.setup-state`                    | Follows from the above                           |
| `Device.locking-sp`                                 | `.secondary-sp`                                       | It may also be the Key Per I/O SP                |
| `StackStatus`, `Device.stack-status`                | `StackState`, `.stack-state`                          | Matches the backend                              |
| `ComIdStatus`                                       | `ComIdState`                                          | Matches `sed_packet`                             |
| `Ssc.opal-1`, `.opal-2`, `.pyrite-1`, `.pyrite-2`   | `.opal-v1`, `.opal-v2`, `.pyrite-v1`, `.pyrite-v2`    | Matches `sed_spec`                               |
| `Mbr.upload-progress`, `.writing-in-progress`       | `.write-progress`, `.is-writing`                      | Uses the same verb for the same operation        |
| `TestData`                                          | `PreviewData`                                         | Used by the preview, not by tests                |
| `Colors`                                            | `ActivityColors`                                      | Matches the file name                            |

All fields use kebab-case, e.g. `common_name` becomes `common-name`. This does not affect the generated Rust names.

Related components are renamed too: `StackStatusView` to `StackStateView`, `ActivateLockingView` to
`ActivateSecondarySpView`, and the matching values of `DeviceActivity`. The `accessible-id`s keep their current values
until step 7, see [Accessible IDs](#accessible-ids).

### Callbacks

The callbacks move into four globals in `model/commands.slint`. The globals match the `register_*` functions in
`sed_manager_gui/src/application/mod.rs`. All callbacks take the device path as the first argument, except for
`scan-devices`.

| Current (on `MainWindow`)      | New                                              |
| ------------------------------ | ------------------------------------------------ |
| `scan`                         | `DeviceListCommands.scan-devices`                |
| `close-device`                 | `DeviceListCommands.close-device`                |
| `query-stack-status`           | `TperCommands.get-stack-state`                   |
| `reset-stack`                  | `TperCommands.reset-stack`                       |
| `take-owneship`                | `SetupCommands.take-ownership`                   |
| `activate-locking`             | `SetupCommands.activate-secondary-sp`            |
| `change-password`              | `SetupCommands.change-password`                  |
| `list-admin-authorities`       | `SetupCommands.list-admin-authorities`           |
| `list-locking-authorities`     | `SetupCommands.list-secondary-sp-authorities`    |
| `revert-device`                | `SetupCommands.revert-device`                    |
| `login`                        | `LockingCommands.login`                          |
| `logout`                       | `LockingCommands.logout`                         |
| `commit-locking-ranges`        | `LockingCommands.commit-locking-ranges`          |
| `erase-locking-range`          | `LockingCommands.erase-locking-range`            |
| `commit-authorities`           | `LockingCommands.commit-authorities`             |
| `change-locking-password`      | `LockingCommands.change-locking-password`        |
| `commit-mbr-control`           | `LockingCommands.commit-mbr-control`             |
| `write-mbr`                    | `LockingCommands.write-mbr`                      |
| `pick-and-write-mbr`           | `LockingCommands.pick-and-write-mbr`             |
| `cancel-mbr-write`             | `LockingCommands.cancel-mbr-write`               |
| - (stops at `DeviceView`)      | `LockingCommands.commit-access-control`          |

- Views receive the device path as a property and call the globals directly.
- `commit-access-control` has no handler in Rust until the access control feature is implemented.
- Previews keep working, because callbacks without a handler do nothing.
- `SetupSession::take_owneship` in `sed_manager` is renamed to `take_ownership`, along with its tests and the mention in
  `sed_manager/docs/privilege_separation.md`.

### Accessible IDs

These `accessible-id`s are aligned in step 7. Most no longer match the new names, and the last two were already
inconsistent with the other tabs before the refactoring:

| Current                       | New                                 |
| ----------------------------- | ----------------------------------- |
| `activity-activate`           | `activity-activate-secondary-sp`    |
| `activity-stack-status`       | `activity-stack-state`              |
| `activate-locking-password`   | `activate-secondary-sp-password`    |
| `activate-locking-submit`     | `activate-secondary-sp-submit`      |
| `stack-status-refresh`        | `stack-state-refresh`               |
| `save-ranges-submit`          | `save-locking-ranges-submit`        |
| - (Discard has no ID)         | `discard-locking-ranges-submit`     |

## Steps

Each step is a separate commit (or a few) that builds and passes the tests.

1. **Remove dead code.** Unused imports, `RevertDeviceView.config`, unreferenced SVGs, and unused `Icons` and `Colors`
   entries. Keep what the access control feature will need.
2. **Break the cycles in the current layout.** Move the palette, the main window geometry, and the presentation helpers.
   Complete the exports of the `lib.slint` files.
3. **Split into libraries.** Only file moves and import changes. Add the project files, simplify `build.rs`, and add a
   check to `.github/ci.py` that rejects relative imports leaving a library.
4. **Rename the data types** in Slint, `ui_conv`, and `application`.
5. **Move the callbacks into globals**, using the new names. This includes the Rust registration, the tracing span names,
   and `take_ownership` in `sed_manager`.
6. **Remove duplication.** Add a bar for Apply/Discard/Logout, a table frame, a popup frame, an activity button, and a
   shared busy check.
7. **Align the `accessible-id`s** with the new names, in the Slint code and the smoke tests. Only strings change.
8. **Update `AGENTS.md`** with the library layout and the import rule.

### Verification

- After each step: `cargo fmt --check`, `licensesnip check`, `cargo clippy`, and `cargo nextest run`.
- After steps 3 and 6: open the main window in the Slint preview and compare it with the current version, as the smoke
  tests do not check the appearance.
- Until step 7, the `accessible-id`s must not change, so that the smoke tests verify steps 1-6 without being modified
  themselves (apart from the API renames).
- After step 7: search the repository for the old `accessible-id`s, and expect no matches outside of this plan.

### Risks

- **Step 5 touches destructive operations**: reverting the device, erasing locking ranges, and writing the MBR. Some
  callbacks have neighboring arguments of the same type (e.g. the SP and authority UIDs, or the current and new
  passwords), so the compiler does not catch it when they are swapped. The argument order needs careful review.
- **Passwords must stay out of the traces.** The callback handlers are rewritten in step 5, and must continue to exclude
  the passwords from the tracing spans.
- **Step 6 can change the layout or the `accessible-id`s** by accident, which the smoke tests depend on.
- **Step 7 can silently disable assertions.** Most smoke tests fail on an outdated `accessible-id`, but those that expect
  an element to be missing pass, e.g. the check for `activity-activate` in `cycle_ownership.rs`.

## Known bugs

These are not part of the refactoring:

- The Apply button of the access control tab does nothing. This is resolved by the access control feature.
- The Apply button of the locking ranges tab checks `session-busy` twice. One of them was probably meant to be
  `tper-busy`.
- The refresh button of the change password view is disabled while the two new passwords differ.
- Typos on the UI: "Take owneship" and "Featues".
- `duration()` in `ui_conv/discovery.rs` displays milliseconds with the unit of seconds.
- `max_methods` is listed twice in `ui_conv/properties.rs`.
