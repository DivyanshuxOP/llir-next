#include "rt_prelude.h"

#ifdef LLIR_OS_RUNTIME
LLIR_FN void llir_b64_encode(const unsigned char* in, size_t len, char* out, size_t cap) {
    static const char tbl[] = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    size_t wi = 0;
    for (size_t i = 0; i < len && wi + 5 <= cap; i += 3) {
        uint32_t b0 = in[i];
        uint32_t b1 = (i + 1 < len) ? in[i + 1] : 0;
        uint32_t b2 = (i + 2 < len) ? in[i + 2] : 0;
        uint32_t tri = (b0 << 16) | (b1 << 8) | b2;
        out[wi++] = tbl[(tri >> 18) & 0x3Fu];
        out[wi++] = tbl[(tri >> 12) & 0x3Fu];
        out[wi++] = (i + 1 < len) ? tbl[(tri >> 6) & 0x3Fu] : '=';
        out[wi++] = (i + 2 < len) ? tbl[tri & 0x3Fu] : '=';
    }
    if (wi < cap) out[wi] = '\0';
}

static int llir_base64_value(unsigned char c) {
    if (c >= 'A' && c <= 'Z') return (int)(c - 'A');
    if (c >= 'a' && c <= 'z') return (int)(c - 'a') + 26;
    if (c >= '0' && c <= '9') return (int)(c - '0') + 52;
    if (c == '+') return 62;
    if (c == '/') return 63;
    return -1;
}

static int llir_base64_utf8_text_valid(const unsigned char* s, size_t len) {
    size_t i = 0;
    while (i < len) {
        unsigned char c = s[i++];
        if (c == 0) return 0;
        if (c <= 0x7Fu) continue;
        if (c >= 0xC2u && c <= 0xDFu) {
            if (i >= len || (s[i++] & 0xC0u) != 0x80u) return 0;
            continue;
        }
        if (c >= 0xE0u && c <= 0xEFu) {
            if (i + 1 >= len) return 0;
            unsigned char c1 = s[i++], c2 = s[i++];
            if ((c1 & 0xC0u) != 0x80u || (c2 & 0xC0u) != 0x80u) return 0;
            if ((c == 0xE0u && c1 < 0xA0u) || (c == 0xEDu && c1 >= 0xA0u)) return 0;
            continue;
        }
        if (c >= 0xF0u && c <= 0xF4u) {
            if (i + 2 >= len) return 0;
            unsigned char c1 = s[i++], c2 = s[i++], c3 = s[i++];
            if ((c1 & 0xC0u) != 0x80u || (c2 & 0xC0u) != 0x80u || (c3 & 0xC0u) != 0x80u) return 0;
            if ((c == 0xF0u && c1 < 0x90u) || (c == 0xF4u && c1 >= 0x90u)) return 0;
            continue;
        }
        return 0;
    }
    return 1;
}

LLIR_FN const char* llir_base64_encode(const char* text) {
    const unsigned char* input = (const unsigned char*)(text ? text : "");
    size_t len = strlen((const char*)input);
    if (len > SIZE_MAX - 2u) {
        llir_set_err("Base64 input too large");
        return "";
    }
    size_t groups = (len + 2u) / 3u;
    if (groups > (SIZE_MAX - 1u) / 4u) {
        llir_set_err("Base64 input too large");
        return "";
    }
    size_t out_len = groups * 4u;
    char* out = (char*)llir_scratch_alloc(out_len + 1u);
    if (!out) {
        llir_set_err("Base64 allocation failed");
        return "";
    }
    llir_b64_encode(input, len, out, out_len + 1u);
    llir_set_err(NULL);
    return out;
}

LLIR_FN const char* llir_base64_decode(const char* encoded) {
    const unsigned char* input = (const unsigned char*)(encoded ? encoded : "");
    size_t len = strlen((const char*)input);
    if ((len & 3u) != 0u) {
        llir_set_err("Invalid Base64 text");
        return "";
    }
    size_t groups = len / 4u;
    if (groups > SIZE_MAX / 3u) {
        llir_set_err("Base64 input too large");
        return "";
    }
    size_t padding = 0;
    if (len > 0 && input[len - 1u] == '=') {
        padding = 1;
        if (len > 1u && input[len - 2u] == '=') padding = 2;
    }
    size_t decoded_len = groups * 3u - padding;
    if (decoded_len == SIZE_MAX) {
        llir_set_err("Base64 input too large");
        return "";
    }

    for (size_t i = 0; i < len; i += 4u) {
        int a = llir_base64_value(input[i]);
        int b = llir_base64_value(input[i + 1u]);
        int last = i + 4u == len;
        if (a < 0 || b < 0) goto invalid_base64;
        if (input[i + 2u] == '=') {
            if (!last || input[i + 3u] != '=' || (b & 0x0F) != 0) goto invalid_base64;
        } else {
            int c = llir_base64_value(input[i + 2u]);
            if (c < 0) goto invalid_base64;
            if (input[i + 3u] == '=') {
                if (!last || (c & 0x03) != 0) goto invalid_base64;
            } else if (llir_base64_value(input[i + 3u]) < 0) {
                goto invalid_base64;
            }
        }
    }

    unsigned char* out = (unsigned char*)llir_scratch_alloc(decoded_len + 1u);
    if (!out) {
        llir_set_err("Base64 allocation failed");
        return "";
    }
    size_t wi = 0;
    for (size_t i = 0; i < len; i += 4u) {
        unsigned int a = (unsigned int)llir_base64_value(input[i]);
        unsigned int b = (unsigned int)llir_base64_value(input[i + 1u]);
        int c_val = input[i + 2u] == '=' ? 0 : llir_base64_value(input[i + 2u]);
        int d_val = input[i + 3u] == '=' ? 0 : llir_base64_value(input[i + 3u]);
        unsigned int c = (unsigned int)c_val;
        unsigned int d = (unsigned int)d_val;
        out[wi++] = (unsigned char)((a << 2) | (b >> 4));
        if (wi < decoded_len) out[wi++] = (unsigned char)((b << 4) | (c >> 2));
        if (wi < decoded_len) out[wi++] = (unsigned char)((c << 6) | d);
    }
    out[decoded_len] = 0;
    if (!llir_base64_utf8_text_valid(out, decoded_len)) {
        memset(out, 0, decoded_len + 1u);
        llir_set_err("Base64 payload is not NUL-free UTF-8 text");
        return "";
    }
    llir_set_err(NULL);
    return (const char*)out;

invalid_base64:
    llir_set_err("Invalid Base64 text");
    return "";
}

#endif /* LLIR_OS_RUNTIME */
