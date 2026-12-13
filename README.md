# Homebrew Dev Service Manager

A macOS app for finding Homebrew formulae and managing services for the current
user. It does not manage system-wide, root-owned services.

## Build and run

Requires macOS 13 or later and Xcode with its command-line tools selected.
There are no third-party package dependencies.

```sh
swift run HomebrewServiceManager
```

To build a universal app and DMG for Apple Silicon and Intel Macs:

```sh
sh scripts/build-app.sh
```

To build an architecture-specific DMG:

```sh
sh scripts/build-app.sh --arch arm64
sh scripts/build-app.sh --arch x86_64
```

The script prints the paths to the app and DMG in a new directory under
`dist/`. Open the DMG and drag the app to Applications. The build requires
macOS 13 or later. Compatibility on every Mac cannot be guaranteed.

By default the app is not signed with a Developer ID or notarized. Gatekeeper
may block it on another Mac. For distribution, use an Apple Developer ID
Application certificate and a preconfigured `notarytool` Keychain profile:

```sh
xcrun notarytool store-credentials PROFILE
sh scripts/build-app.sh \
  --sign "Developer ID Application: NAME (TEAMID)" \
  --notarize-profile PROFILE
```

The script submits the DMG to Apple and staples its ticket only when the
profile is explicitly supplied. Code signing and notarization require valid
Apple credentials and network access. The script retains its build
intermediates in the generated directory.

If Swift reports that the SwiftUI macro plugin is missing while the standalone
Command Line Tools are selected, use Xcode's toolchain instead:

```sh
export DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer
swift test
sh scripts/build-app.sh
```

## Use and limitations

- Homebrew installation opens the official interactive installer in Terminal.
  macOS may ask for permission to control Terminal. Complete the installer
  prompts there, then refresh in the app.
- **Run** starts without registering at login; **Start** and **Restart**
  register at login; **Stop** stops and unregisters. **Uninstall** removes the
  selected Homebrew formula after confirmation; its data and configuration may
  remain on disk. A running process is not necessarily ready to accept
  connections.
- **Enable Login Start** restarts and registers a service. **Disable Login
  Start** unregisters it; if it was running, Homebrew stops and reruns it
  without login registration. A failed rerun can leave the service stopped.
  Controls are unavailable when the required status is unknown.
- **Logs** shows a refreshable snapshot of up to the last 128 KiB from each
  log file reported by Homebrew. Paths may be missing or outdated; services
  can also log elsewhere. Cerbos logs are not included. Logs may contain secrets.
- The catalog includes PostgreSQL, MySQL, MariaDB, Kafka, Redis, Temporal and MinIO, and
  formula search can find other Homebrew packages. Not all packages provide a
  service. MySQL and MariaDB may conflict. Homebrew has deprecated its MinIO
  formula and may disable it.
- Temporal's Homebrew CLI can start its local development server and Web UI from
  the Services view. The app binds them to `127.0.0.1` on ports 7233 and 8233
  and stops the server when the app exits. This development server is not for
  production use.
- Cerbos is a third-party cask, not a Homebrew service. Installing it requires
  trusting its official tap. The app can create its own user LaunchAgent for
  Cerbos at login; it requires a policy directory and explicit confirmation.
  Cerbos may listen on all network interfaces. Other Cerbos processes are not
  managed.
- Configuration paths and default ports are hints, not proof of active
  configuration. Observed listening ports are best effort. Credentials are not
  discovered or displayed. Service **Details** includes credential guidance.

## Database usernames and passwords

There is no universal username or password for an existing installation:
authentication depends on how the service was initialized and configured. The
app does not read or reveal secrets. Check your password manager, deployment
configuration, or the active service configuration; the paths in **Details**
are candidates and may not be the files actually in use.

- PostgreSQL: `psql -d postgres -c '\du'` lists roles if the local connection
  succeeds. The local macOS username is commonly used, but authentication and
  roles vary. Check the active `pg_hba.conf` for authentication rules.
- MySQL/MariaDB: `mysql -u root -p -e 'SELECT User, Host FROM mysql.user;'`
  prompts for a password and lists accounts if that administrator can connect
  and has sufficient privileges. `root` is not guaranteed to be available or
  configured with a password.
- Redis: `redis-cli ACL USERS` lists usernames if the server permits the
  command. Authentication may be disabled, or passwords and ACLs may be
  configured. If authentication is required, use `redis-cli --user USER
  --askpass ACL USERS` to prompt without putting a password in shell history.

PostgreSQL and MySQL/MariaDB generally store password hashes rather than
recoverable passwords. If a password is lost, use the database's documented
account recovery or reset procedure. Avoid sharing configuration files or logs:
they can contain secrets.

Run the tests with `swift test`. They use temporary files and mocked launchd
operations; they do not install packages or change real services.
