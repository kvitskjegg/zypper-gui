# RC3 acceptance checklist

Use a disposable snapshot-backed openSUSE VM. Keep RC2 and its matching helper available for rollback.

- Build with cargo test and cargo run --release. Reinstall the exact RC3 administrator helper and verify LAB11 / 2.0.0-rc.3.
- Verify Tumbleweed and Slowroll use dup, Leap uses up, and unknown distribution IDs are refused. Test on each distribution; simulation alone is insufficient.
- Exercise preview, Stop before approval, normal cancel, admin expiry and session reuse.
- Install, reinstall and remove a nonessential repository package. Verify package history and RPM state.
- Repeat signed local RPM installation, already-installed case, changed source, unsigned RPM explicit consent, and failed verification rejection.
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

RC1 development checks (package list):
- Click Package, Version, Arch, Repository and Status twice; verify ascending/descending indicators and consistent ordering when loading more than 500 rows.
- Verify RPM ordering (1.9 < 1.10, prereleases before final releases, epoch before version).
- Search again, change the Available/Installed filter, and refresh repositories; verify sort direction stays selected.
- Refresh from Packages: confirm current query and filter are used again after refresh finishes. Test success, cancellation, and a busy package manager; a failed refresh must not be reported as successful. No automated key acceptance.
- Resize to the minimum window size, and confirm the refresh action remains accessible.
- Install the updated matching administrator helper. Unlock once; refresh from Packages and Updates without any further password prompt. Lock/expire the session and verify authentication is required. Verify cancelled authentication produces no successful refresh.
- On a disposable VM with an unknown repository signing key, verify the session refresh refuses automatic trust, reports failure and shows details. Explicitly choose Refresh in Konsole only if a trust decision is needed; never retry automatically. Confirm normal GPG policy remains unchanged.

- RC1 exact package selection: search a package with both x86_64 and i586 variants and multiple repository versions. Check displayed command and final plan in both Konsole and interactive GUI. Verify actual installed edition/architecture against RPM and package history. Select an older edition for an explicit downgrade; reinstall only the selected available edition. If Zypper proposes alternative solver choices, review the entire new plan before approval.
- Test a locally installed package shown as (System Packages); no arbitrary version reinstall should be offered. Removal must request the selected edition/architecture. Test duplicate repository names, disabled repositories, partial search, rapid row changes and refresh. Lock package remains name-based.
- Test the new LAB11 helper, rejection of mismatched old helpers, and invalid variant requests. No automatic trust, license acceptance or transaction confirmation.

- Select 0ad, plocate and a library/data package. Compare summary and full description with the selected Zypper info record; no metadata from a different edition/architecture/repository should be shown. Test missing descriptions, rapid row selection, and opening/closing the longer description at minimum window size. Install and preview actions must remain accessible.

RC2 usability checks:
- Check administrator active status and Lock, including expiry and cancelled authentication.
- Inspect a local RPM with a missing signing key: display Unknown publisher and offer Install anyway with a clear warning. Test trusted, digest-only and failed verification cases. Never approve a bad signature or checksum.
- Review a newly installed RPM: the initial reported changes view must list new packages without requiring a tab click. Unreported categories are not silently treated as zero.
- Open technical details, copy output, and return to the review without losing the pending action. Repeat with interactive output while waiting for an answer and after completion; confirm that Back returns to the transaction rather than approving or cancelling it.

RC3 local RPM checks (snapshot-backed VM):
- Confirm separate reported integrity and signature status. A digest-only RPM is not verified.
- Select an RPM with NOKEY. Choose an unrelated key, a private key, an expired key or multiple keys; verify that no RPM trust is added. Cancel a valid candidate before confirmation; verify no new keys.
- Use a trusted publisher's ASCII-armored public key, verify the full fingerprint independently, review the system-wide trust warning, explicitly confirm and import using the active administrator session. Verify the exact unchanged RPM is rechecked; successful import alone must not enable GUI installation.
- Replace the RPM after inspection, and replace the public key file after inspection. The former must be refused; the latter must not change the reviewed bytes handed to RPM.
- Verify Again also works after importing a trusted key outside the application. Test session expiry, import failure, and a tampered RPM. Confirm invalid or unrecognized verification results block installation. Re-run RC2 regression tests.

RC3 local publisher approval (snapshot-backed VM only):
- Verified package: normal installation review; no exception requested.
- Missing key (NOKEY): Install anyway opens review; approving the plan must not automatically accept the key prompt. The exact local download prompt should offer Cancel installation and Install anyway — only this RPM. Cancel, then repeat and explicitly approve. Check the private log and installed version.
- Unsigned RPM: explicit plan approval; check that the command is confined to one staged local file. No repository change.
- A different package, repository, unknown prompt, failed digest, expired/untrusted key or invalid signature must not get an override. Change the original file after inspection and verify that the helper rejects it.
- If the local prompt differs from the expected English Zypper message, the override must not be available. Capture raw output before changing the policy.
- Test wrong key, key import and both previews again. LAB11 requires reinstalling the matching helper.

RC3 file chooser checks:
- On Plasma Wayland, open Choose RPM and Import signing key. The main window must not obscure the KDE file chooser; it should return after selection, cancellation or a dialog error.
- Check the localized Downloads directory (or Home fallback), select a file with spaces in its name, and cancel both dialogs repeatedly. Verify the main window, selected RPM and administrator state remain usable.
- Close the main window normally after the dialog returns; confirm the GUI process exits. Repeat under X11 if available. No package installation or key import should occur merely by opening or cancelling a chooser.
