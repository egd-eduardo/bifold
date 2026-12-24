# Security

Please report vulnerabilities privately through **Security › Report a vulnerability** on GitHub, not in a public issue. Include a sample file if an archive triggers the problem. The latest release is supported.

Of most interest: archives that write outside their destination, loss of data, and anything that runs a file without being asked.

Bifold collects nothing and never asks for administrator rights. It uses the network only for servers you connect to, through [rclone](https://rclone.org). The first time, it asks before downloading rclone and uses it only if its SHA-256 checksum is the one built into Bifold. Sign-in details are encrypted with a key that is kept in the macOS keychain or, on Linux, in the desktop's password store, and rclone listens only on a private socket inside a folder that other users cannot open. Archive passwords stay in memory until the app quits.
