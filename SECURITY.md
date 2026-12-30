# Security

Please report vulnerabilities privately through **Security › Report a vulnerability** on GitHub, not in a public issue. Include a sample file if an archive triggers the problem. The latest release is supported.

Of most interest: archives that write outside their destination, loss of data, and anything that runs a file without being asked.

Bifold collects nothing. It works with your own rights, and asks for those of an administrator only after the system refused a step and you chose to go on as administrator, or when you choose that command yourself. The password goes to the system’s own dialog; Bifold never sees it. It uses the network for servers you connect to, through [rclone](https://rclone.org), and to look for new versions, daily only if you agree. The first time, it asks before downloading rclone and uses it only if its SHA-256 checksum is the one built into Bifold. Sign-in details are encrypted with a key that is kept in the macOS keychain, in the Credential Manager of Windows or, on Linux, in the desktop's password store, and rclone listens only on a private socket inside a folder that other users cannot open. Archive passwords stay in memory until the app quits.

## Updates

Each release has a file `update.txt` with the size and SHA-256 of every download, signed with Ed25519 (minisign format). The public key is part of the program; the private key is only with the author, not on GitHub. Bifold uses no file that does not match, and never offers an older version. Versions before 0.7.0 do not check anything.
