# Signed native-setup binding manifest (0.1.30+)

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
3. The stage job makes an immutable same-attempt artifact with exactly the
   stage receipt, native-setup installer and its checksum. The read-only SDK
   workflow authenticates its producer job and archive, validates source
   identity, installed evidence and exact payload bytes, independently tests
   the native installer on fresh hosted Windows and attests the manifest
   through GitHub OIDC. Neither the signer nor the installer test gets
   release-writing credentials; the latter also has no OIDC permission.
4. The caller independently verifies the attestation (pinned SDK signer
   identity/commit, producer repository/owner/source/run/attempt and public
   transparency timestamp), installed evidence and draft asset snapshot.
   It attaches the manifest and Sigstore bundle by exact release ID, reads
   both back, then promotes that same release ID to stable Latest. The
   privileged caller also re-downloads every actual draft installer and
   sidecar by exact numeric asset ID and checks bytes and SHA-256 against
   the immutable stage receipt both before attaching authority and again
   after attachment immediately before numeric-ID promotion. Each read is
   followed by an exact metadata recheck. No overwrite or retargeting is allowed.

Only the native-setup family is identified as the live binding owner.
Ordinary MSI/EXE remain link-only in Hub. No installation or release data can
enable the keyboard binding without the user's existing explicit preference.

## Failure and retry

All authoritative artifacts include the run attempt number. Do not retry
only failed jobs for a signed release; a whole-run retry must deliver fresh
same-attempt evidence. Missing/expired evidence or a conflicting draft stops
publication. A failure after a partial upload leaves an unpublished draft
for maintainer review; it must not be silently clobbered, deleted or retagged.
Previously published releases remain unchanged. Versions 0.1.28 and 0.1.29 remain unpublished exact drafts after signer stops on artifact transport and draft visibility respectively. 0.1.30 is a new transaction, not a retag of either draft. Preserve the exact old and
new IDs/digests when investigating a failure.

GitHub does not provide an atomic compare-and-swap spanning a release, its
assets, and a Git ref. The workflow serializes its own publication, uses the
exact numeric draft ID for every write, checks all identities around writes,
and refuses unexpected state. An independently authorized repository
writer concurrently mutating release/tag metadata is outside this
transaction's threat boundary; the readback fails if interference is seen.
