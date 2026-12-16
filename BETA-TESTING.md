# Beta 2 acceptance checklist

Use a disposable snapshot-backed openSUSE VM. Keep Alpha 26 and its matching helper available.

- Build with cargo test and cargo run --release. Reinstall the exact Beta 2 administrator helper and verify LAB9 / 2.0.0-beta.2.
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
