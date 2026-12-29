# Windows code signing

Pulse's Windows executables (`pulse-windows-x86_64.exe` and
`pulse-cli-windows-x86_64.exe`) are signed in the release workflow before
they are attached to the GitHub Release. The download links on
<https://ahmedfayaz.com/apps/pulse> point at `releases/latest/download/...`,
so a signed release is all the website needs.

## How it works

1. `release.yml` builds and tests on `windows-latest`, as before.
2. When signing is set up, it uploads the two unsigned `.exe` files as the
   `pulse-windows-unsigned` artifact and submits that artifact to SignPath
   with `signpath/github-action-submit-signing-request`.
3. Tag builds (`v*`) use the `release-signing` policy, which waits for a
   manual approval in SignPath (up to 3 hours). Manual runs from the Actions
   tab use `test-signing`, which signs with SignPath's untrusted test
   certificate so the pipeline can be tried without a release.
4. SignPath signs and timestamps the files. The workflow copies them back
   and runs `scripts/verify-windows-signature.ps1`, which fails the job if a
   file is unsigned, has no timestamp, or (for releases) isn't trusted by
   Windows.
5. Only the final per-OS artifacts (`pulse-*-latest`) go into the release.

The tag must match the crate version (`v0.2.0` for `0.2.0`). The SignPath
artifact configuration checks that each `.exe` has `ProductName = Pulse` and
`ProductVersion = <version>`, which the crates' `build.rs` files embed.

If the SignPath secret and variable below are missing, the workflow skips
signing and releases unsigned binaries exactly as before.

## One-time setup (SignPath Foundation, free for open source)

1. Apply at <https://signpath.org/apply> with this repository.
2. Once approved, in SignPath:
   - create (or confirm) the project with slug `pulse`, linked to this
     GitHub repository as a trusted build system;
   - add an artifact configuration with the contents of
     `.signpath/artifact-configuration.xml` (slug `initial`, or set
     `SIGNPATH_ARTIFACT_CONFIGURATION_SLUG`);
   - create an API token for a CI user with submitter rights on the project.
3. In GitHub, Settings > Secrets and variables > Actions:
   - secret `SIGNPATH_API_TOKEN`
   - variable `SIGNPATH_ORGANIZATION_ID`
   - optional variables `SIGNPATH_PROJECT_SLUG` (default `pulse`) and
     `SIGNPATH_ARTIFACT_CONFIGURATION_SLUG` (default `initial`)
4. Run the Release workflow by hand once (test signing), then tag a release.

## Signing on your own PC instead

With a certificate of your own (for example Certum's Open Source Code
Signing in the cloud, used through SimplySign Desktop), sign an existing
release locally:

```powershell
gh release download v0.2.0 -R ahmedfayaz-builds/pulse -p "*.exe" -D dist
./scripts/sign-windows.ps1 -Thumbprint <thumbprint> -Files dist/*.exe
gh release upload v0.2.0 -R ahmedfayaz-builds/pulse dist/*.exe --clobber
```

## Code signing policy

Free code signing provided by [SignPath.io](https://about.signpath.io),
certificate by [SignPath Foundation](https://signpath.org).

- Committers and reviewers: [Ahmed Fayaz](https://github.com/ahmedfayaz-builds)
- Approvers: [Ahmed Fayaz](https://github.com/ahmedfayaz-builds)

### Privacy policy

Pulse sends no analytics or telemetry. It connects to other systems only to
do what it is for:

- the speed-test servers you choose (Cloudflare by default, Hetzner, OVH or
  LibreSpeed servers, and postman-echo.com for some upload tests);
- `librespeed.org`, to refresh the public LibreSpeed server list (cached for
  later runs);
- `speed.cloudflare.com/meta` or `ipinfo.io`, to show your ISP, edge node and
  approximate location (hidden in Privacy Mode);
- in `iperf3` mode, the host you enter, or clients that connect to your
  listener.

Results and history are stored only on your device.
