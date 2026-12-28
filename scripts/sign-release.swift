// Sign what installed copies of Bifold look at to find a new version.
//
//   swift scripts/sign-release.swift create            make the key, once; prints its public half
//   swift scripts/sign-release.swift sign dist 1.2.3.4 write dist/update.txt for the files of 1.2.3.4
//   swift scripts/sign-release.swift backup FILE       copy the private key to a file; keep it offline
//   swift scripts/sign-release.swift restore FILE      put it back, on a new Mac
//
// The private key is in the login keychain, and macOS asks each time it is read.
// Without it, people have to install the next version by hand once.
// BIFOLD_SIGNING_KEY=FILE uses a key in a file instead, for tests.
//
// update.txt is a minisign signature, four lines, followed by what it signs.
import CryptoKit
import Foundation
import Security

func stop(_ m: String) -> Never {
    FileHandle.standardError.write(Data((m + "\n").utf8))
    exit(1)
}
let item: [CFString: Any] = [kSecClass: kSecClassGenericPassword, kSecAttrService: "Bifold release signing", kSecAttrAccount: "Bifold updates"]
let testFile = ProcessInfo.processInfo.environment["BIFOLD_SIGNING_KEY"]
func why(_ s: OSStatus) -> String { SecCopyErrorMessageString(s, nil) as String? ?? "error \(s)" }

func exists() -> Bool {
    if let testFile { return FileManager.default.fileExists(atPath: testFile) }
    return SecItemCopyMatching(item as CFDictionary, nil) == errSecSuccess
}
func write(_ key: Data, to file: String) {
    guard FileManager.default.createFile(atPath: file, contents: key.base64EncodedData(), attributes: [.posixPermissions: 0o600]) else { stop("Could not write \(file)") }
}
func store(_ key: Data) {
    if let testFile { return write(key, to: testFile) }
    // No program is trusted with it, so that every use needs a person's consent.
    var access: SecAccess?
    guard SecAccessCreate("Bifold release signing key" as CFString, [] as CFArray, &access) == errSecSuccess, let access else { stop("The keychain refused") }
    let s = SecItemAdd(item.merging([kSecValueData: Data(key.base64EncodedString().utf8), kSecAttrLabel: "Bifold release signing key", kSecAttrAccess: access]) { a, _ in a } as CFDictionary, nil)
    guard s == errSecSuccess else { stop("Not stored: \(why(s))") }
}
func load() -> Curve25519.Signing.PrivateKey {
    var text: Data?
    if let testFile { text = FileManager.default.contents(atPath: testFile) } else {
        var found: CFTypeRef?
        let s = SecItemCopyMatching(item.merging([kSecReturnData: true]) { a, _ in a } as CFDictionary, &found)
        guard s == errSecSuccess else { stop("The key was not read: \(why(s))") }
        text = found as? Data
    }
    guard let text, let raw = Data(base64Encoded: String(decoding: text, as: UTF8.self).trimmingCharacters(in: .whitespacesAndNewlines)), let key = try? Curve25519.Signing.PrivateKey(rawRepresentation: raw) else { stop("That is not a signing key") }
    return key
}
/// minisign: "Ed", eight bytes that tell keys apart, and the key or signature.
func id(_ k: Curve25519.Signing.PrivateKey) -> Data { Data(SHA256.hash(data: k.publicKey.rawRepresentation).prefix(8)) }
func publicKey(_ k: Curve25519.Signing.PrivateKey) -> String { (Data("Ed".utf8) + id(k) + k.publicKey.rawRepresentation).base64EncodedString() }

func sign(_ folder: String, _ version: String) throws {
    guard version.range(of: "^[0-9]+([.][0-9]+){3}$", options: .regularExpression) != nil else { stop("A version looks like 1.2.3.4") }
    let names = ["macos-arm64.dmg", "windows-arm64-setup.exe", "windows-x64-setup.exe", "windows-arm64-portable.zip", "windows-x64-portable.zip", "linux-arm64.deb", "linux-amd64.deb", "linux-arm64.tar.gz", "linux-amd64.tar.gz"]
    var files: [String: Any] = [:]
    for n in names {
        let name = "Bifold-\(version)-\(n)", path = "\(folder)/\(name)"
        guard let data = FileManager.default.contents(atPath: path) else { stop("\(path) is missing") }
        let hash = SHA256.hash(data: data).map { String(format: "%02x", $0) }.joined()
        // The list beside it comes from the build: both must mean the same file.
        guard let list = try? String(contentsOfFile: path + ".sha256", encoding: .utf8), list.hasPrefix(hash) else { stop("\(name).sha256 does not fit the file") }
        files[n] = ["size": data.count, "sha256": hash]
    }
    let payload = try JSONSerialization.data(withJSONObject: ["product": "bifold", "version": version, "files": files], options: [.sortedKeys, .prettyPrinted])
    let key = load(), comment = "Bifold \(version)"
    let signature = try key.signature(for: payload)
    let global = try key.signature(for: signature + Data(comment.utf8))
    let head = ["untrusted comment: signature of the text below", (Data("Ed".utf8) + id(key) + signature).base64EncodedString(), "trusted comment: \(comment)", global.base64EncodedString(), ""].joined(separator: "\n")
    try (Data(head.utf8) + payload).write(to: URL(fileURLWithPath: "\(folder)/update.txt"))
    print("\(folder)/update.txt is signed with \(publicKey(key))")
}

let a = CommandLine.arguments.dropFirst()
switch (a.first, a.count) {
case ("create", 1):
    guard !exists() else { stop("There is a key already. A new one would cut off everyone who has Bifold.") }
    let k = Curve25519.Signing.PrivateKey()
    store(k.rawRepresentation)
    print(publicKey(k))
case ("sign", 3): try sign(a[a.startIndex + 1], a[a.startIndex + 2])
case ("backup", 2):
    guard let to = a.last, !FileManager.default.fileExists(atPath: to) else { stop("That file exists already") }
    write(load().rawRepresentation, to: to)
    print("The private key is in \(to). Whoever has it can sign updates: keep it offline, and delete this copy.")
case ("restore", 2):
    guard !exists() else { stop("There is a key already") }
    guard let from = a.last, let d = FileManager.default.contents(atPath: from), let raw = Data(base64Encoded: String(decoding: d, as: UTF8.self).trimmingCharacters(in: .whitespacesAndNewlines)), let k = try? Curve25519.Signing.PrivateKey(rawRepresentation: raw) else { stop("That is not a signing key") }
    store(k.rawRepresentation)
    print(publicKey(k))
default: stop("create, sign FOLDER VERSION, backup FILE or restore FILE")
}
