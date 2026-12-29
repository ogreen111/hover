import Foundation
import Security

let args = CommandLine.arguments
guard args.count == 3 else { exit(1) }
var query: [String: Any] = [
    kSecClass as String: kSecClassGenericPassword,
    kSecAttrService as String: "local.hover.briefing.telegram.bot",
    kSecAttrAccount as String: args[2]
]

switch args[1] {
case "store":
    let data = FileHandle.standardInput.readDataToEndOfFile()
    guard !data.isEmpty else { exit(1) }
    let value = [kSecValueData as String: data]
    let status = SecItemUpdate(query as CFDictionary, value as CFDictionary)
    if status == errSecItemNotFound {
        query[kSecValueData as String] = data
        guard SecItemAdd(query as CFDictionary, nil) == errSecSuccess else { exit(1) }
    } else if status != errSecSuccess {
        exit(1)
    }
case "read":
    guard isatty(STDOUT_FILENO) == 0 else { exit(1) }
    query[kSecReturnData as String] = true
    var result: CFTypeRef?
    guard SecItemCopyMatching(query as CFDictionary, &result) == errSecSuccess,
          let data = result as? Data else { exit(1) }
    FileHandle.standardOutput.write(data)
default:
    exit(1)
}
