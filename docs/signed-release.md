# Signed native-setup binding manifest (0.1.29+)

This release metadata establishes installer/installed-executable identity for
a compatible Hub. It is not consent to own Win+Shift+S, and it is not an
Authenticode signature over the installer. Standalone operation and ordinary
MSI/EXE installations are unchanged.

Publication is a same-main-push transaction:

1. All existing Windows build, installation, UI, capture, shortcut, and
   binding checks succeed. The Windows matrix checks real public 0.1.25,
   0.1.26 and 0.1.27 upgrades, including retained user choices.
2. Stage three verified installers and their SHA-256 files on an ordinary
   release draft whose tag and target are the exact tested commit. Stage
   records exact numeric release/asset IDs and digests. Nothing is published.
3. The immutable SDK reusable workflow independently checks source identity,
   installed evidence and payload bytes, tests the native-setup package on
   fresh hosted Windows, and attests the exact manifest through GitHub OIDC.
   The installer test has no OIDC signing permission.
4. The caller independently verifies the attestation (pinned SDK signer
   identity/commit, producer repository/owner/source/run/attempt and public
   transparency timestamp), installed evidence and draft asset snapshot.
   It attaches the manifest and Sigstore bundle by exact release ID, reads
   both back, then promotes that same release ID to stable Latest. No
   overwrite or retargeting is allowed.

Only the native-setup family is identified as the live binding owner.
Ordinary MSI/EXE remain link-only in Hub. No installation or release data can
enable the keyboard binding without the user's existing explicit preference.

## Failure and retry

All authoritative artifacts include the run attempt number. Do not retry
only failed jobs for a signed release; a whole-run retry must deliver fresh
same-attempt evidence. Missing/expired evidence or a conflicting draft stops
publication. A failure after a partial upload leaves an unpublished draft
for maintainer review; it must not be silently clobbered, deleted or retagged.
Previously published releases remain unchanged. Version 0.1.28 remained an unpublished exact draft after the signer stopped on artifact transport; 0.1.29 is a new transaction, not a retag of that draft. Preserve the exact old and
new IDs/digests when investigating a failure.

GitHub does not provide an atomic compare-and-swap spanning a release, its
assets, and a Git ref. The workflow serializes its own publication, uses the
exact numeric draft ID for every write, checks all identities around writes,
and refuses unexpected state. An independently authorized repository
writer concurrently mutating release/tag metadata is outside this
transaction's threat boundary; the readback fails if interference is seen.
