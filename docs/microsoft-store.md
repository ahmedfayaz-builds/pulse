# Publishing Pulse in the Microsoft Store

The Store build of Pulse is an MSIX package that holds both the desktop app
and the command-line tool. It is uploaded unsigned; Microsoft signs it after
certification, so Store installs carry Microsoft's signature and no
SmartScreen warning. The standalone `.exe` files on GitHub Releases are not
affected and stay unsigned.

What the package gives people:

- **Pulse** in the Start menu, also started by typing `pulse` in Run or a terminal.
- **`pulse-cli`** in any terminal, through an app execution alias. It has no
  Start menu entry.
- Settings and history in `%LOCALAPPDATA%\Pulse`, as before. Windows usually
  redirects a Store install's new files there into the package's own data
  folder, which is removed on uninstall.

## Files

- `packaging/msix/AppxManifest.xml`: manifest template.
- `packaging/msix/Assets/`: tile and Store logos, made from `pulse.png`.
- `packaging/msix/build-msix.ps1`: builds `dist/Pulse_<version>.0_x64.msix`.
- `.github/workflows/store.yml`: builds the package on Windows for pull
  requests that touch packaging (as a test package), for manual runs, and for
  `v*` tags (as the real Store package, artifact `pulse-msix-store`).

## Steps in Partner Center (only your account can do these)

1. **Reserve the name.** Apps and games > New product > MSIX or PWA app, and
   reserve "Pulse". If it's taken, try "Pulse Speed Test" or
   "Pulse Network Speed Test".
2. **Copy the identity values.** Product management > Product identity shows
   `Package/Identity/Name`, `Package/Identity/Publisher` and
   `Package/Properties/PublisherDisplayName`.
3. **Add them in GitHub** as repository variables (Settings > Secrets and
   variables > Actions > Variables; these aren't secret):
   `STORE_IDENTITY_NAME`, `STORE_PUBLISHER`, `STORE_PUBLISHER_DISPLAY_NAME`,
   and `STORE_DISPLAY_NAME` if the reserved name isn't exactly "Pulse".
4. **Keep the version at 1.0.0 or higher.** The Store rejects a package whose
   major version is 0, which is why Pulse moved from 0.2.0 to 1.0.0.
5. **Tag a release** (for example `v1.0.0`). Download the
   `pulse-msix-store` artifact from the "Microsoft Store package" run.
6. **Optional test on your PC** before submitting: with Developer Mode on,
   build locally (`cargo build --release -p pulse-ui -p pulse-cli`, then
   `./packaging/msix/build-msix.ps1`) and run
   `Add-AppxPackage -Register dist\msix-layout\AppxManifest.xml`.
   Remove it afterwards with `Get-AppxPackage *Pulse* | Remove-AppxPackage`.
7. **Create the submission:**
   - Pricing and availability: Free, all markets (or the ones you want).
   - Properties: category **Utilities & tools**; privacy policy URL
     `https://ahmedfayaz.com/apps/pulse/privacy`; website
     `https://ahmedfayaz.com/apps/pulse`; support contact
     `https://bugs.ahmedfayaz.com`.
   - Age ratings: fill in the IARC questionnaire. Pulse has no violence,
     purchases, chat or user content. It shows the device's approximate
     location (city and ISP from the network) to the user only, and doesn't
     share it with other users.
   - Packages: upload the `.msix`.
   - Store listings: use the text below and the screenshots.
   - Submission options: Partner Center will ask why the package uses the
     restricted `runFullTrust` capability; use the note below.
8. **Submit for certification.** Once it's live, copy the Store ID from
   Product identity so the apps page can link to it.

## Automatic Store updates

After the first submission is live, every `v*` tag can send the new package
to the Store for certification by itself. Microsoft's Store CLI only updates
an app that is already published, so the first release above stays manual.

One-time setup (your account only):

1. In Partner Center, open Account settings > Tenants and associate a
   Microsoft Entra ID tenant (or create one there).
2. In that tenant, register an app (Entra admin center > App registrations)
   and create a client secret for it.
3. In Partner Center, User management > Microsoft Entra applications, add
   that app and give it the **Manager** role.
4. In GitHub, add these repository secrets: `AZURE_AD_TENANT_ID`,
   `SELLER_ID` (Partner Center > Account settings > Identifiers),
   `AZURE_AD_APPLICATION_CLIENT_ID` and `AZURE_AD_APPLICATION_SECRET`.
5. Add the repository variable `STORE_PRODUCT_ID` with Pulse's Store ID.

From then on, tagging `v1.0.1` (with the crate version bumped to match)
builds the package and submits it. Certification still takes Microsoft's
usual time, and the Store listing text keeps whatever is in Partner Center.
The client secret expires on the date you pick, so renew it before then.

## Store listing draft

**Product name:** Pulse

**Short description**

Fast, honest network speed tests: download, upload, latency, jitter,
bufferbloat grade and packet loss, plus LAN testing with a built-in iperf3
engine.

**Description**

Pulse is a small, standalone network speed tester for Windows.

Press Start for a one-click Internet speed test against Cloudflare, Hetzner,
OVH or LibreSpeed servers. Pulse measures download and upload with several
parallel streams, idle latency and jitter, packet loss, and latency under
load, then grades your connection's bufferbloat from A+ to F.

For your own network, Pulse speaks the iperf3 protocol natively. Run one PC
as a server and another as a client to test Wi-Fi, cables or a NAS, with no
extra tools to install.

Privacy Mode hides your ISP, IP addresses, location and VPN name from the
screen and from exports, so you can share results safely. Export a run as
PDF, CSV or text, and look back through your history.

The Store version also installs the pulse-cli command for scripted tests in
any terminal, with JSON and CSV output.

Pulse sends no analytics. It only talks to the speed-test servers you
choose and the services listed in its privacy policy.

**Features**

- One-click Internet speed test with download, upload, latency and jitter
- Bufferbloat grade (A+ to F) from latency under load
- Packet loss measurement
- Cloudflare, Hetzner, OVH and LibreSpeed servers, with Quick, Standard and Extended presets
- Native iperf3 client and server for LAN and peer-to-peer tests
- Privacy Mode that hides ISP, IP, location and VPN details
- Meter and live graph views
- Export results as PDF, CSV or TXT, with local history
- pulse-cli command-line tool with JSON and CSV output
- Built-in diagnostics for DNS, interfaces and reachability

**Keywords:** speed test, internet speed, bufferbloat, iperf3, latency,
network test, wifi speed

**Screenshots** (desktop, 2320×1520 PNG, already on the website):
`01-pulse-monitor.png`, `02-pulse-graph.png`, `03-pulse-parameters.png`,
`04-pulse-diagnostics.png` in the website's `user/pages/06.apps/01.pulse/`
folder. Check they match the current version before uploading.

**runFullTrust note for certification**

Pulse is a native Win32 desktop application written in Rust and packaged with
MSIX. runFullTrust is required for a Win32 desktop app to run as a packaged
app. Pulse opens network connections to speed-test servers and, in iperf3
server mode, listens for clients on the local network.
