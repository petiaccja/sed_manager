# Testing plan for loading the ACEs

This plan covers integration tests for `LockingConfigSession::get_access_control`,
which loads the `Aces` in
`sed_manager/src/locking_config/access_control/aces.rs`. The tests go into
`sed_manager/tests/integration/locking_config/access_control.rs`, replacing the
ignored `load_aces` placeholder, and run against the virtual device.

Already covered by unit tests, and not repeated here:

- The pure `*_source` functions, in `aces.rs`.
- Detecting the key tables, in `media_key.rs`.
- Evaluating permissions from ACEs, in `permissions.rs`.

This document is temporary, delete it once the tests are implemented.

## Preparation

1. Move the helpers shared with `locking_config_session.rs` to a common module
   under `tests/integration/locking_config`: `setup`, `login_for_editing`,
   `login_for_erase`, `login_as_user`, `enable_user`, `range_uid`, `user_uid`.
2. Add new helpers:
    - `login_as_anybody(tper)`: log in as `ANYBODY` without a password.
    - `set_device_ace(device, ace, expr)`: overwrite an ACE's `BooleanExpr`
      through `device.modify`.
    - `expected_aces(device, wrap)`: derive the expected `Aces` of an Opal-family
      device from its tables, see below.
3. Update the documentation of `get_access_control`: it promises the initial
   configuration to authorities without read permission, but loading fails for
   `Anybody` on Enterprise.

### Deriving the expected values

`expected_aces` reads the tables of the virtual device's Locking SP through
`device.inspect`. The preconfigurations are independent of `aces.rs`, so the tests
don't verify the code against itself, and there is no need to copy the default
expressions into the tests. Don't use the `*_source` functions for this.

| Needed                                 | Source                                                     |
| -------------------------------------- | ---------------------------------------------------------- |
| Expression                             | `boolean_expr` of the ACE                                  |
| Editable or fixed                      | Editable if `AccessControl` has a `Set` row for the ACE    |
| Whether an ACE applies to an authority | The ACL of `Set` on the authority, or on its `C_PIN`       |
| Locking ranges and authorities         | Keys of the `Locking` and `Authority` tables               |
| `erase_128`, `erase_256`, `mbr`        | Whether the `K_AES_128`, `K_AES_256`, and MBR tables exist |

- Editable slots are wrapped by the `wrap` parameter, which is `AceExpr::Loaded`
  or `AceExpr::Assumed`. Fixed slots are always `AceExpr::Fixed`.
- If none of the slot's ACEs apply to an authority, the slot is `Fixed(empty)`.
- The mapping from slots to ACEs (e.g. `set_read_locked` of `Range{n}` is
  `ACE_Locking_Range{n}_Set_RdLocked`) is written by hand, because this is what E
  verifies. It is the same for the whole Opal family.

The builder reflects the current state of the device, so it matters if it's called
before or after a test modifies the device.

## Preconfigurations of the virtual device

| SSC        | Ranges besides the global | Admins | Users | Key table   | MBR |
| ---------- | ------------------------- | ------ | ----- | ----------- | --- |
| Opal 1     | 4                         | 4      | 4     | `K_AES_256` | yes |
| Opal 2     | 8                         | 4      | 8     | `K_AES_256` | yes |
| Opalite    | 0                         | 1      | 2     | `K_AES_256` | yes |
| Pyrite 1   | 0                         | 1      | 2     | none        | yes |
| Pyrite 2   | 0                         | 4      | 2     | none        | yes |
| Ruby       | 8                         | 4      | 8     | `K_AES_128` | yes |
| Enterprise | 8 (bands)                 | -      | -     | `K_AES_256` | no  |

- On the Opal family, `Next` on the Authority table also returns the `Anybody`,
  `Admins`, and `Users` authorities, so these have entries in `Aces` as well.
- Enterprise has 12 authorities: `Anybody`, the `BandMasters` class,
  `BandMaster0` to `BandMaster8`, and `EraseMaster`.
- Disabled authorities can't log in, so users must be enabled with `enable_user`
  first.

## Test cases

Each test starts with a fresh device via `setup(ssc)`. "Opal family" means a case
for each of Opal 1, Opal 2, Opalite, Pyrite 1, Pyrite 2, and Ruby.

### A. `load_as_admin` (Opal family)

Log in as Admin1, and compare the whole `Aces` against
`expected_aces(device, Loaded)` with a single `eq`. This also verifies that the
hardcoded expressions of the fixed slots match the device.

The details below are for reference, the tests don't have to spell them out:

- **Global**: `read_ace_table`, `read_authority_table`, `read_data_store`,
  `write_data_store` are editable, `Admins` by default. `set_ace_expressions` is
  `Fixed(Admins)`.
- **MBR** (`Some`): `set_enable_to_dor` and `upload` are `Fixed(Admins)`.
  `set_done` is editable, `Admins` by default.
- **Locking ranges**: the global range and the ranges in the table above.
    - `read_start_to_active_key`, `set_read_locked`, `set_write_locked` are
      editable, `Admins` by default.
    - `set_start_to_lor` is `Fixed(Admins)`.
    - `erase_128` (Ruby) or `erase_256` (Opal 1, Opal 2, Opalite) is editable,
      `Admins` by default. The other one is `None`. Both are `None` on Pyrite.
- **Authorities**: see the table below. `Anybody`, `Admins`, and `Users` have
  `Fixed(empty)` in every slot.

| Slot              | Admin1          | Admin2..        | User{n}                                                 |
| ----------------- | --------------- | --------------- | ------------------------------------------------------- |
| `set_enabled`     | `Fixed(empty)`  | `Fixed(Admins)` | `Fixed(Admins)`                                         |
| `set_common_name` | `Fixed(Admins)` | `Fixed(Admins)` | editable, `Admins`                                      |
| `set_pin`         | `Fixed(Admins)` | `Fixed(Admins)` | editable, `Admins OR User{n}` (Opal 1: the same, fixed) |

`set_common_name` as shown applies to Opal 2 and Ruby. It's `Fixed(empty)` for
every authority on the other SSCs.

### B. `load_as_user` (Opal family)

Enable User1, and log in as User1. The structure is the same as in A, but every
editable slot is `Assumed`, because `ACE_ACE_Get_All` is Admins-only. Comparing
against `expected_aces(device, Assumed)` verifies that the hardcoded defaults match
the device.

The MBR and the key tables are still detected, which shows that the probes don't
depend on the authority.

### C. `load_as_anybody` (Opal family)

Same expectation as B, but logged in as `Anybody`. A, B, and C can share a
parametrized test body.

### D. `load_as_user_with_ace_read_access` (Opal family)

Change `ACE_ACE_Get_All` to `Admins OR Users`, then load as User1. All editable
slots are `Loaded`, and `read_ace_table` is `Loaded(Admins OR Users)`. Derive the
expected value after the change. This verifies that loading depends on what the
device returns, not on who is logged in.

### E. `load_maps_every_editable_ace_to_its_slot` (Opal family)

Give every editable ACE on the device a unique expression, e.g. `USER.get(k)`
with a distinct `k` for each ACE. The virtual device doesn't validate the
operands. Load as Admin1, and compare against the expected value derived after the
change. This catches wrong index arithmetic (e.g. `Range{n}` vs.
`Range{n}_GenKey`), swapped fields, and mixups between the global range and the
other ranges.

`ACE_ACE_Get_All` must keep granting access to `Admins` (e.g.
`Admins OR USER.get(k)`), otherwise Admin1 can't read the ACEs, and every slot
becomes `Assumed`.

### F. `load_ignores_device_values_of_fixed_aces` (Opal family)

Change the non-editable ACEs on the device, then load as Admin1. The result
matches the expected value derived before the change, documenting that fixed slots
are never read. The ACEs to change,
where the device has them:

- `ACE_ACE_Set_BooleanExpression`
- `ACE_MBRControl_Admins_Set`
- `ACE_Locking_GlblRng_Admins_Set`
- `ACE_Locking_Admins_RangeStartToLOR` (Opal 2, Ruby), called
  `…RangeStartToLocked` on Opal 1
- `ACE_Authority_Set_Enabled`
- `ACE_C_PIN_Admins_Set_PIN`
- `ACE_Admins_Set_CommonName` (Opal 2, Ruby)
- `ACE_C_PIN_User{n}_Set_PIN` (Opal 1 only)

### G. `load_without_mbr` (Pyrite 1, Pyrite 2, Ruby)

Shadow MBR is optional for these SSCs, but the virtual devices have it. Set both
`mbr` and `mbr_control` of the Locking SP to `None`, then load as Admin1. `mbr` is
`None`, everything else matches the expected value derived before the change.

The virtual device reports the removed table as `InvalidParameter`. The
`NotAuthorized` response is covered by H, because Enterprise has no
`AccessControl` row for the MBR.

### H. `load_enterprise` (Enterprise)

Load as BandMaster1 and as EraseMaster. The result is the same for both. Enterprise
uses different ACEs than the Opal family, but every slot is `Fixed` and there are
only a few patterns, so the expected values are written by hand:

- **Global**: `read_ace_table` and `set_ace_expressions` are empty,
  `read_authority_table` is `BandMasters OR EraseMaster`, `read_data_store` is
  `Anybody`, `write_data_store` is `BandMasters`.
- **MBR**: `None`.
- **Locking ranges**: the global range belongs to `BandMaster0`, `Band{n}` belongs
  to `BandMaster{n}`. `read_start_to_active_key` is `Anybody`. `set_read_locked`,
  `set_write_locked`, and `set_start_to_lor` are the owner. `erase_128` is `None`,
  `erase_256` is `EraseMaster`.
- **Authorities**: `set_pin` of each `BandMaster{n}` and `EraseMaster` is the
  authority itself. Everything else is empty.

### I. `load_enterprise_as_anybody_fails` (Enterprise)

Logging in as `Anybody` succeeds, but `get_access_control` returns
`NotAuthorized`, because only the BandMasters and EraseMaster can call
`Next` on the `Locking` table. (`Next` on the `Authority` table is allowed for
`Anybody`.) This is intended: launching the locking configuration as `Anybody`
is not a use case.

### J. `permissions_from_loaded_aces` (optional)

A short end-to-end check of `Permissions::effective_of` on loaded ACEs:

- **Opal family, Admin1**: all global, MBR, and locking range permissions are
  granted. `erase` is `None` on Pyrite. `set_enabled` is denied for Admin1, but
  granted for the users.
- **Opal family, User1**: the only thing granted is User1's own `set_pin`. `erase`
  is `Some(false)`, or `None` on Pyrite.
- **Enterprise, BandMaster1**: can modify `Band1`, but not the other ranges, and
  can't erase any of them.
- **Enterprise, EraseMaster**: can erase all ranges, but can't modify any of them.

## Not covered

- **Devices with both key tables**: allowed by the specification, but unlikely to
  exist. Combining the two erase ACEs is covered by the unit tests in
  `permissions.rs`.
- **Both key sizes for each SSC**: Ruby covers `K_AES_128`, the others cover
  `K_AES_256`.
- **Missing editable ACEs**: the ACEs are mandatory, so this would test a
  non-compliant device.
- **Key Per I/O**: logging in to the locking configuration is already rejected.

## Order

Implement A, B, and E first. A and B lock in the two main loading modes, and E is
the test most likely to catch a real wiring bug.
