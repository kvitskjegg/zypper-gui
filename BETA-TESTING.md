# Beta 3 acceptance checklist

Use a disposable snapshot-backed openSUSE VM. Keep Beta 2 and its matching helper available.

- Build with cargo test and cargo run --release. Reinstall the exact Beta 3 administrator helper and verify LAB9 / 2.0.0-beta.3.
- Verify Tumbleweed and Slowroll use dup, Leap uses up, and unknown distribution IDs are refused. Test on each distribution; simulation alone is insufficient.
- Exercise preview, Stop before approval, normal cancel, admin expiry and session reuse.
- Install, reinstall and remove a nonessential repository package. Verify package history and RPM state.
- Repeat signed local RPM installation, already-installed case, changed source, and unsigned RPM rejection.
- Test system repair and upgrade with a disposable dependency conflict. Check new plan after solver choice, explicit approval, and grouped downgrade/vendor change.
- Verify Stop is disabled after approval. In a disposable VM only, test GUI disconnect during an approved transaction; inspect the private supervisor log and package history before retrying. Do not terminate RPM.
- Test download failure, explicit Abort/Retry, license rejection and GPG rejection. Unknown prompts must never receive an invented answer.
- Verify search without root and cache readability after operations.
- Check all four themes, small windows and scrolling.

Known limitations: no reconnection to an active transaction, no guaranteed recovery from unrecognized post-approval prompts, no total progress percentage, no log access after the administrator session ends. These are release blockers for broad deployment, not passing tests.

Beta 2 additions:
- Refresh repositories in Konsole; confirm no trust decisions are automated and the previous package search is invalidated.
- Verify reported progress is per operation, never overall; check unknown progress uses the activity indicator.
- Read the completed transaction log before locking administrator; ensure log access is unavailable after session expiry and that no previous transaction log is shown for failed staging.
- Check developer tools are hidden by default and can be expanded.
- Build the draft RPM offline with vendored dependencies, test installation and removal in a snapshot VM, and check the compiled helper path.

Beta 3 additions:
- Compare all four themes and resize the window (including minimum size).
- Search packages, select different architectures and versions quickly, and compare size metadata against LC_ALL=C zypper --no-refresh info. Missing values must not be guessed. Search again during a size lookup; no stale metadata should appear.
- Select repositories, toggle active/all, show/copy metadata, add a repository and edit priority in a disposable VM. Check that the list gets more space.
- Run a simulation with multiple questions; make sure long solver choices can be read and all buttons remain accessible. Check the summary occupies available height during approval and the progress area remains stable when reported percentages disappear.
- Confirm Standard preview labels and verify Stop/approval restrictions still work.
