#import <Foundation/Foundation.h>
#import <Security/Security.h>

#ifndef VAULT_APP
#define VAULT_APP "app.reflexdesk.hoverlocal"
#endif
#define SERVICE_ID VAULT_APP ".vault"
#define REQUIREMENT(id) @"identifier \"" id "\" and certificate leaf = H\"" VAULT_SIGNER "\""

@protocol LocalVault
- (void)access:(NSString *)account value:(NSData *)value reply:(void (^)(int, NSData *))reply;
@end

#ifdef VAULT_SERVICE
@interface Vault : NSObject <NSXPCListenerDelegate, LocalVault>
@end
@implementation Vault
- (BOOL)listener:(NSXPCListener *)listener shouldAcceptNewConnection:(NSXPCConnection *)connection {
    if (connection.effectiveUserIdentifier != geteuid()) return NO;
    [connection setCodeSigningRequirement:REQUIREMENT(VAULT_APP)
            " and info[HoverVaultClient] = \"1\""];
    connection.exportedInterface = [NSXPCInterface interfaceWithProtocol:@protocol(LocalVault)];
    connection.exportedObject = self;
    [connection resume];
    return YES;
}

- (void)access:(NSString *)account value:(NSData *)value reply:(void (^)(int, NSData *))reply {
    if (!account.length || account.length > 128 || value.length > 8192) {
        reply(errSecParam, nil);
        return;
    }
    NSMutableDictionary *query = [@{(id)kSecClass:(id)kSecClassGenericPassword,
        (id)kSecAttrService:@VAULT_APP, (id)kSecAttrAccount:account} mutableCopy];
    if (!value) {
        query[(id)kSecReturnData] = @YES;
        CFTypeRef data = NULL;
        OSStatus status = SecItemCopyMatching((__bridge CFDictionaryRef)query, &data);
        reply(status, CFBridgingRelease(data));
    } else if (!value.length) {
        reply(SecItemDelete((__bridge CFDictionaryRef)query), nil);
    } else {
        NSDictionary *fields = @{(id)kSecValueData:value};
        OSStatus status = SecItemUpdate((__bridge CFDictionaryRef)query, (__bridge CFDictionaryRef)fields);
        if (status == errSecItemNotFound) {
            [query addEntriesFromDictionary:fields];
            status = SecItemAdd((__bridge CFDictionaryRef)query, NULL);
        }
        reply(status, nil);
    }
}
@end

int main(void) {
    @autoreleasepool {
        NSXPCListener *listener = NSXPCListener.serviceListener;
        __attribute__((objc_precise_lifetime)) Vault *vault = [Vault new];
        listener.delegate = vault;
        [listener resume];
    }
}
#else
int hover_local_vault(const char *account, const char *value, char **output) {
    @autoreleasepool {
        NSXPCConnection *connection = [[NSXPCConnection alloc] initWithServiceName:@SERVICE_ID];
        [connection setCodeSigningRequirement:REQUIREMENT(SERVICE_ID)];
        connection.remoteObjectInterface = [NSXPCInterface interfaceWithProtocol:@protocol(LocalVault)];
        [connection resume];
        __block int status = errSecNotAvailable;
        id<LocalVault> proxy = [connection synchronousRemoteObjectProxyWithErrorHandler:^(NSError *error) {
            status = errSecNotAvailable;
        }];
        NSData *input = value ? [NSData dataWithBytes:value length:strlen(value)] : nil;
        [proxy access:[NSString stringWithUTF8String:account] value:input reply:^(int result, NSData *data) {
            status = result;
            if (!result && !value) {
                if (!output || !data.length || memchr(data.bytes, 0, data.length)) {
                    status = errSecDecode;
                } else if (!(*output = strndup(data.bytes, data.length))) {
                    status = errSecAllocate;
                }
            }
        }];
        [connection invalidate];
        return status;
    }
}
void hover_local_free(char *value) { free(value); }
#endif
