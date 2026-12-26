// Synchronous SDK calls on an exclusive, aligned Rust workspace.
// The caller frees the context even when starting the digest fails.
#ifdef __cplusplus
static_assert(sizeof(mbedtls_sha256_context) <= 120 && alignof(mbedtls_sha256_context) <= 8,
              "enlarge the Rust SHA workspace");
extern "C" {
#else
_Static_assert(sizeof(mbedtls_sha256_context) <= 120 && _Alignof(mbedtls_sha256_context) <= 8,
               "enlarge the Rust SHA workspace");
#endif

bool coffee_image_hash_start(mbedtls_sha256_context *ctx) {
    mbedtls_sha256_init(ctx);
    return mbedtls_sha256_starts(ctx, 0) == 0;
}
bool coffee_image_hash_update(mbedtls_sha256_context *ctx,
                              const uint8_t *bytes, size_t count) {
    return mbedtls_sha256_update(ctx, bytes, count) == 0;
}
bool coffee_image_hash_end(mbedtls_sha256_context *ctx, uint8_t *digest) {
    return mbedtls_sha256_finish(ctx, digest) == 0;
}
void coffee_image_hash_free(mbedtls_sha256_context *ctx) {
    mbedtls_sha256_free(ctx);
}
#ifdef __cplusplus
}
#endif
