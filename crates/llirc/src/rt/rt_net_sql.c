#include "rt_prelude.h"
#include <errno.h>

/* =========================================================================
 * 6. HTTP Request Parser (llir_http_parse)
 * ========================================================================= */

/* LlirHttpRequest defined in rt_prelude.h */

LLIR_FN int llir_ascii_strncasecmp(const char *a, const char *b, size_t n) {
  for (size_t i = 0; i < n; i++) {
    unsigned char ca = (unsigned char)tolower((unsigned char)a[i]);
    unsigned char cb = (unsigned char)tolower((unsigned char)b[i]);
    if (ca != cb) {
      return (int)ca - (int)cb;
    }
    if (ca == '\0') {
      return 0;
    }
  }
  return 0;
}

LLIR_FN int llir_http_valid_field_name(const char *name, size_t len) {
  if (!name || len == 0)
    return 0;
  for (size_t i = 0; i < len; i++) {
    unsigned char c = (unsigned char)name[i];
    if (c != '\0' &&
        ((c >= '0' && c <= '9') || (c >= 'A' && c <= 'Z') ||
         (c >= 'a' && c <= 'z') || strchr("!#$%&'*+-.^_`|~", (int)c) != NULL)) {
      continue;
    }
    return 0;
  }
  return 1;
}

LLIR_FN LlirHttpRequest *llir_http_make_invalid(void) {
  LlirHttpRequest *req =
      (LlirHttpRequest *)llir_scratch_alloc(sizeof(LlirHttpRequest));
  if (!req) {
    return NULL;
  }
  req->method = "";
  req->path = "";
  req->body = "";
  req->body_len = 0;
  req->valid = 0;
  return req;
}

/* LlirHttpRequestExt defined in rt_prelude.h */

LLIR_FN LlirHttpRequest *llir_http_parse(const char *buf, size_t len) {
  if (!buf || len == 0) {
    return llir_http_make_invalid();
  }

  size_t line_end = 0;
  int found_nl = 0;
  while (line_end < len) {
    if (buf[line_end] == '\n') {
      found_nl = 1;
      break;
    }
    if (buf[line_end] == '\0') {
      return llir_http_make_invalid();
    }
    line_end++;
  }
  if (!found_nl) {
    return llir_http_make_invalid();
  }
  size_t line_clean_end = line_end;
  if (line_clean_end > 0 && buf[line_clean_end - 1] == '\r') {
    line_clean_end--;
  }

  size_t i = 0;
  size_t m_start = 0;
  while (i < line_clean_end && buf[i] != ' ') {
    unsigned char c = (unsigned char)buf[i];
    if (!isupper(c) && c != '-' && c != '_') {
      return llir_http_make_invalid();
    }
    i++;
  }
  size_t m_len = i - m_start;
  if (m_len == 0 || i >= line_clean_end) {
    return llir_http_make_invalid();
  }
  while (i < line_clean_end && buf[i] == ' ') {
    i++;
  }

  size_t t_start = i;
  while (i < line_clean_end && buf[i] != ' ') {
    i++;
  }
  size_t t_len = i - t_start;
  if (t_len == 0 || buf[t_start] != '/') {
    return llir_http_make_invalid();
  }
  size_t path_len = t_len;
  for (size_t k = 0; k < t_len; k++) {
    if (buf[t_start + k] == '?') {
      path_len = k;
      break;
    }
  }
  if (path_len == 0) {
    return llir_http_make_invalid();
  }

  while (i < line_clean_end && buf[i] == ' ') {
    i++;
  }

  size_t v_len = line_clean_end - i;
  if (v_len < 7 || memcmp(buf + i, "HTTP/", 5) != 0) {
    return llir_http_make_invalid();
  }

  size_t hdr_pos = line_end + 1;
  size_t body_offset = 0;
  int found_eoh = 0;
  int has_content_length = 0;
  size_t content_length = 0;

  while (hdr_pos < len) {
    if (buf[hdr_pos] == '\n') {
      body_offset = hdr_pos + 1;
      found_eoh = 1;
      break;
    }
    if (hdr_pos + 1 < len && buf[hdr_pos] == '\r' && buf[hdr_pos + 1] == '\n') {
      body_offset = hdr_pos + 2;
      found_eoh = 1;
      break;
    }

    size_t h_end = hdr_pos;
    while (h_end < len && buf[h_end] != '\n') {
      if (buf[h_end] == '\0') {
        return llir_http_make_invalid();
      }
      h_end++;
    }
    if (h_end >= len) {
      return llir_http_make_invalid();
    }
    size_t h_clean_end = h_end;
    if (h_clean_end > hdr_pos && buf[h_clean_end - 1] == '\r') {
      h_clean_end--;
    }

    size_t h_len = h_clean_end - hdr_pos;
    const char *h_colon = (const char *)memchr(buf + hdr_pos, ':', h_len);
    if (h_len == 0 || memchr(buf + hdr_pos, '\r', h_len) != NULL || !h_colon ||
        !llir_http_valid_field_name(buf + hdr_pos,
                                    (size_t)(h_colon - (buf + hdr_pos)))) {
      return llir_http_make_invalid();
    }
    if (h_len >= 18 &&
        llir_ascii_strncasecmp(buf + hdr_pos, "Transfer-Encoding:", 18) == 0) {
      /* Disallow Transfer-Encoding to prevent CL.TE / TE.CL HTTP request
       * smuggling */
      return llir_http_make_invalid();
    }
    if (h_len >= 15 &&
        llir_ascii_strncasecmp(buf + hdr_pos, "Content-Length:", 15) == 0) {
      if (has_content_length) {
        /* Reject duplicate Content-Length headers to prevent CL.CL smuggling */
        return llir_http_make_invalid();
      }
      size_t p = hdr_pos + 15;
      while (p < h_clean_end && (buf[p] == ' ' || buf[p] == '\t')) {
        p++;
      }
      if (p >= h_clean_end || buf[p] < '0' || buf[p] > '9') {
        return llir_http_make_invalid();
      }
      size_t cl = 0;
      while (p < h_clean_end && buf[p] >= '0' && buf[p] <= '9') {
        size_t d = (size_t)(buf[p] - '0');
        if (cl > (SIZE_MAX - d) / 10) {
          return llir_http_make_invalid();
        }
        cl = cl * 10 + d;
        p++;
      }
      while (p < h_clean_end && (buf[p] == ' ' || buf[p] == '\t')) {
        p++;
      }
      if (p != h_clean_end) {
        return llir_http_make_invalid();
      }
      has_content_length = 1;
      content_length = cl;
    }

    hdr_pos = h_end + 1;
  }

  if (!found_eoh) {
    return llir_http_make_invalid();
  }

  size_t remaining = (body_offset <= len) ? (len - body_offset) : 0;
  if (has_content_length && content_length > remaining) {
    return llir_http_make_invalid();
  }
  size_t actual_body_len = has_content_length ? content_length : remaining;

  LlirHttpRequestExt *ext =
      (LlirHttpRequestExt *)llir_scratch_alloc(sizeof(LlirHttpRequestExt));
  if (!ext) {
    return NULL;
  }

  size_t q_len = (path_len < t_len && buf[t_start + path_len] == '?')
                     ? (t_len - path_len - 1)
                     : 0;
  size_t hdr_block_start = line_end + 1;
  size_t hdr_block_len =
      (body_offset >= hdr_block_start) ? (body_offset - hdr_block_start) : 0;

  char *method_str = (char *)llir_scratch_alloc(m_len + 1);
  char *path_str = (char *)llir_scratch_alloc(path_len + 1);
  char *query_str = (char *)llir_scratch_alloc(q_len + 1);
  char *hdr_str = (char *)llir_scratch_alloc(hdr_block_len + 1);
  char *body_str = (char *)llir_scratch_alloc(actual_body_len + 1);
  if (!method_str || !path_str || !query_str || !hdr_str || !body_str) {
    return llir_http_make_invalid();
  }

  memcpy(method_str, buf + m_start, m_len);
  method_str[m_len] = '\0';

  memcpy(path_str, buf + t_start, path_len);
  path_str[path_len] = '\0';

  if (q_len > 0) {
    memcpy(query_str, buf + t_start + path_len + 1, q_len);
  }
  query_str[q_len] = '\0';

  if (hdr_block_len > 0) {
    memcpy(hdr_str, buf + hdr_block_start, hdr_block_len);
  }
  hdr_str[hdr_block_len] = '\0';

  if (actual_body_len > 0) {
    memcpy(body_str, buf + body_offset, actual_body_len);
  }
  body_str[actual_body_len] = '\0';

  ext->base.method = method_str;
  ext->base.path = path_str;
  ext->base.body = body_str;
  ext->base.body_len = actual_body_len;
  ext->base.valid = 1;
  ext->magic = LLIR_HTTP_EXT_MAGIC;
  ext->query = query_str;
  ext->headers_raw = hdr_str;
  ext->headers_len = hdr_block_len;
  return &ext->base;
}

#ifdef LLIR_OS_RUNTIME
LLIR_FN void llir_s3_load_sym(llir_s3_lib_t lib, const char *name, void *dst,
                              size_t sz) {
#ifdef _WIN32
  FARPROC p = GetProcAddress(lib, name);
  memcpy(dst, &p, sz);
#else
  void *p = dlsym(lib, name);
  memcpy(dst, &p, sz);
#endif
}

LLIR_GLOBAL volatile sig_atomic_t g_llir_stop = 0;

static void llir_sig_handler(int sig) {
  (void)sig;
  g_llir_stop = 1;
}

LLIR_FN void llir_install_sig_handlers(void) {
  signal(SIGINT, llir_sig_handler);
#ifdef SIGTERM
  signal(SIGTERM, llir_sig_handler);
#endif
}

LLIR_FN int llir_parse_url(const char *url, LlirUrlParts *out) {
  if (!url || !out)
    return 0;
  memset(out, 0, sizeof(*out));
  const char *p = url;
  if (llir_ascii_strncasecmp(p, "https://", 8) == 0 ||
      llir_ascii_strncasecmp(p, "wss://", 6) == 0) {
    out->is_tls = 1;
    out->port = 443;
    p = strchr(p, '/') + 2;
  } else if (llir_ascii_strncasecmp(p, "http://", 7) == 0 ||
             llir_ascii_strncasecmp(p, "ws://", 5) == 0) {
    out->is_tls = 0;
    out->port = 80;
    p = strchr(p, '/') + 2;
  } else {
    return 0;
  }
  const char *slash = strchr(p, '/');
  const char *qm = strchr(p, '?');
  const char *frag = strchr(p, '#');
  const char *host_end = slash;
  if (qm && (!host_end || qm < host_end))
    host_end = qm;
  if (frag && (!host_end || frag < host_end))
    host_end = frag;
  if (!host_end)
    host_end = p + strlen(p);

  for (const char *c = p; c < host_end; c++) {
    if (*c == '@')
      return 0; /* Reject userinfo authority confusion */
  }

  const char *hstart = p;
  const char *hstop = host_end;
  const char *colon = NULL;
  if (*p == '[') {
    const char *rb =
        (const char *)memchr(p + 1, ']', (size_t)(host_end - p - 1));
    if (!rb)
      return 0;
    hstart = p + 1;
    hstop = rb;
    if (rb + 1 < host_end) {
      if (rb[1] != ':')
        return 0;
      colon = rb + 1;
    }
  } else {
    for (const char *c = p; c < host_end; c++) {
      if (*c == ':') {
        colon = c;
        hstop = c;
        break;
      }
    }
  }
  size_t hlen = (size_t)(hstop - hstart);
  if (hlen == 0 || hlen >= sizeof(out->host))
    return 0;
  memcpy(out->host, hstart, hlen);
  out->host[hlen] = '\0';
  if (colon) {
    if (colon + 1 >= host_end)
      return 0;
    long pt = 0;
    for (const char *d = colon + 1; d < host_end; d++) {
      if (*d < '0' || *d > '9')
        return 0;
      pt = pt * 10 + (*d - '0');
      if (pt > 65535)
        return 0;
    }
    if (pt <= 0)
      return 0;
    out->port = (int)pt;
  }
  const char *target = NULL;
  int prefix_slash = 0;
  if (*host_end == '/') {
    target = host_end;
  } else if (*host_end == '?') {
    target = host_end;
    prefix_slash = 1;
  }
  if (target) {
    const char *target_end = strchr(target, '#');
    if (!target_end)
      target_end = target + strlen(target);
    size_t target_len = (size_t)(target_end - target);
    if (prefix_slash) {
      if (target_len >= sizeof(out->path) - 1)
        return 0;
      out->path[0] = '/';
      memcpy(out->path + 1, target, target_len);
      out->path[target_len + 1] = '\0';
    } else {
      if (target_len >= sizeof(out->path))
        return 0;
      memcpy(out->path, target, target_len);
      out->path[target_len] = '\0';
    }
  } else {
    out->path[0] = '/';
    out->path[1] = '\0';
  }
  return 1;
}

LLIR_FN int llir_private_net_blocked(void) {
#ifdef LLIR_BLOCK_PRIVATE_NET
  return 1;
#else
  const char *v = getenv("LLIR_BLOCK_PRIVATE_NET");
  return (v && v[0] == '1' && v[1] == '\0') ? 1 : 0;
#endif
}

LLIR_FN int llir_ipv4_is_private(uint32_t ip_be) {
  uint32_t ip = ntohl(ip_be);
  uint8_t b0 = (uint8_t)((ip >> 24) & 0xFFu);
  uint8_t b1 = (uint8_t)((ip >> 16) & 0xFFu);
  uint8_t b2 = (uint8_t)((ip >> 8) & 0xFFu);
  if (b0 == 0)
    return 1; /* 0.0.0.0/8 */
  if (b0 == 10)
    return 1; /* 10.0.0.0/8 */
  if (b0 == 100 && b1 >= 64 && b1 <= 127)
    return 1; /* 100.64.0.0/10 CGNAT */
  if (b0 == 127)
    return 1; /* 127.0.0.0/8 loopback */
  if (b0 == 169 && b1 == 254)
    return 1; /* 169.254.0.0/16 link-local / cloud metadata */
  if (b0 == 172 && b1 >= 16 && b1 <= 31)
    return 1; /* 172.16.0.0/12 */
  if (b0 == 192 && b1 == 0 && b2 == 0)
    return 1; /* 192.0.0.0/24 */
  if (b0 == 192 && b1 == 0 && b2 == 2)
    return 1; /* TEST-NET-1 */
  if (b0 == 192 && b1 == 88 && b2 == 99)
    return 1; /* deprecated 6to4 relay */
  if (b0 == 192 && b1 == 168)
    return 1; /* 192.168.0.0/16 */
  if (b0 == 198 && (b1 == 18 || b1 == 19))
    return 1; /* 198.18.0.0/15 */
  if (b0 == 198 && b1 == 51 && b2 == 100)
    return 1; /* TEST-NET-2 */
  if (b0 == 203 && b1 == 0 && b2 == 113)
    return 1; /* TEST-NET-3 */
  if (b0 >= 224)
    return 1; /* multicast / reserved / broadcast */
  return 0;
}

LLIR_FN int llir_sockaddr_is_private(const struct sockaddr *sa) {
  if (!sa)
    return 1;
  if (sa->sa_family == AF_INET) {
    const struct sockaddr_in *in4 = (const struct sockaddr_in *)sa;
    return llir_ipv4_is_private(in4->sin_addr.s_addr);
  }
  if (sa->sa_family == AF_INET6) {
    const struct sockaddr_in6 *in6 = (const struct sockaddr_in6 *)sa;
    const uint8_t *a = (const uint8_t *)in6->sin6_addr.s6_addr;
    static const uint8_t zeros16[16] = {0};
    if (memcmp(a, zeros16, 16) == 0)
      return 1; /* :: */
    static const uint8_t loop16[16] = {0, 0, 0, 0, 0, 0, 0, 0,
                                       0, 0, 0, 0, 0, 0, 0, 1};
    if (memcmp(a, loop16, 16) == 0)
      return 1; /* ::1 */
    if ((a[0] & 0xFEu) == 0xFCu)
      return 1; /* fc00::/7 ULA */
    if (a[0] == 0xFEu && (a[1] & 0xC0u) == 0x80u)
      return 1; /* fe80::/10 link-local */
    if (a[0] == 0xFEu && (a[1] & 0xC0u) == 0xC0u)
      return 1; /* fec0::/10 site-local */
    if (a[0] == 0xFFu)
      return 1; /* ff00::/8 multicast */
    static const uint8_t compat_prefix[12] = {0};
    if (memcmp(a, compat_prefix, sizeof(compat_prefix)) == 0)
      return 1; /* ::/96 */
    static const uint8_t v4map[12] = {0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0xFF, 0xFF};
    if (memcmp(a, v4map, 12) == 0) {
      uint32_t v4_be;
      memcpy(&v4_be, a + 12, 4);
      return llir_ipv4_is_private(v4_be);
    }

    static const uint8_t nat64_wkp[12] = {0x00, 0x64, 0xFF, 0x9B, 0, 0,
                                          0,    0,    0,    0,    0, 0};
    if (memcmp(a, nat64_wkp, sizeof(nat64_wkp)) == 0) {
      uint32_t v4_be;
      memcpy(&v4_be, a + 12, 4);
      return llir_ipv4_is_private(v4_be);
    }
    static const uint8_t nat64_local[6] = {0x00, 0x64, 0xFF, 0x9B, 0x00, 0x01};
    if (memcmp(a, nat64_local, sizeof(nat64_local)) == 0)
      return 1; /* 64:ff9b:1::/48 */

    if (a[0] == 0x20u &&
        a[1] == 0x02u) { /* 2002::/16 embeds IPv4 in bytes 2..5 */
      uint32_t v4_be;
      memcpy(&v4_be, a + 2, 4);
      if (llir_ipv4_is_private(v4_be))
        return 1;
    }

    static const uint8_t discard_only[8] = {0x01, 0x00, 0, 0, 0, 0, 0, 0};
    static const uint8_t dummy_prefix[8] = {0x01, 0x00, 0, 0, 0, 0, 0, 0x01};
    if (memcmp(a, discard_only, sizeof(discard_only)) == 0 ||
        memcmp(a, dummy_prefix, sizeof(dummy_prefix)) == 0)
      return 1;

    static const uint8_t doc_2001[4] = {0x20, 0x01, 0x0D, 0xB8};
    static const uint8_t bench_2001_2[6] = {0x20, 0x01, 0x00, 0x02, 0, 0};
    if (memcmp(a, doc_2001, sizeof(doc_2001)) == 0 ||
        memcmp(a, bench_2001_2, sizeof(bench_2001_2)) == 0)
      return 1;
    if (a[0] == 0x20u && a[1] == 0x01u && (a[2] & 0xFEu) == 0) {
      static const uint8_t zero_tail[11] = {0};
      int globally_allocated =
          (a[2] == 0 && a[3] == 1 &&
           memcmp(a + 4, zero_tail, sizeof(zero_tail)) == 0 &&
           (a[15] == 1 || a[15] == 2 || a[15] == 3)) ||
          (a[2] == 0 && a[3] == 3) ||
          (a[2] == 0 && a[3] == 4 && a[4] == 1 && a[5] == 0x12u) ||
          (a[2] == 0 && a[3] >= 0x20u && a[3] <= 0x3Fu);
      if (!globally_allocated)
        return 1; /* 2001::/23 except global IETF allocations */
    }
    if (a[0] == 0x20u && a[1] == 0x01u && a[2] == 0 && a[3] == 0)
      return 1; /* 2001::/32 Teredo */
    if (a[0] == 0x20u && a[1] == 0x01u && a[2] == 0 && (a[3] & 0xF0u) == 0x10u)
      return 1; /* 2001:10::/28 ORCHIDv1 */
    if (a[0] == 0x5Fu && a[1] == 0)
      return 1; /* 5f00::/16 SRv6 SIDs */
    if (a[0] == 0x3Fu && a[1] == 0xFFu && (a[2] & 0xF0u) == 0)
      return 1; /* 3fff::/20 docs */
    return 0;
  }
  return 1;
}

LLIR_FN int llir_host_resolves_private_ipv4(const char *host, int port) {
  if (!host || host[0] == '\0')
    return 0;
  struct addrinfo hints = {0}, *res = NULL;
  hints.ai_family = AF_INET;
  hints.ai_socktype = SOCK_STREAM;
  char port_s[16];
  snprintf(port_s, sizeof(port_s), "%d", port);
  if (getaddrinfo(host, port_s, &hints, &res) != 0 || !res)
    return 0;
  int blocked = 0;
  for (struct addrinfo *cur = res; cur != NULL; cur = cur->ai_next) {
    if (cur->ai_family == AF_INET && llir_sockaddr_is_private(cur->ai_addr)) {
      blocked = 1;
      break;
    }
  }
  freeaddrinfo(res);
  return blocked;
}

LLIR_FN int llir_resolve_validate_host(const char *host, int port,
                                       int block_private, char *ip_buf,
                                       size_t ip_cap) {
  if (!host || host[0] == '\0')
    return 0;
  struct addrinfo hints = {0}, *res = NULL;
  hints.ai_family = AF_UNSPEC;
  hints.ai_socktype = SOCK_STREAM;
  char port_s[16];
  snprintf(port_s, sizeof(port_s), "%d", port);
  if (getaddrinfo(host, port_s, &hints, &res) != 0 || !res) {
    return 0;
  }
  if (block_private && llir_host_resolves_private_ipv4(host, port)) {
    freeaddrinfo(res);
    return 0;
  }
  int found = 0;
  for (struct addrinfo *cur = res; cur != NULL; cur = cur->ai_next) {
    if (cur->ai_family != AF_INET && cur->ai_family != AF_INET6)
      continue;
    if (block_private && llir_sockaddr_is_private(cur->ai_addr)) {
      freeaddrinfo(res);
      return 0;
    }
    if (!found && ip_buf && ip_cap > 0) {
      const void *src =
          (cur->ai_family == AF_INET)
              ? (const void *)&((const struct sockaddr_in *)cur->ai_addr)
                    ->sin_addr
              : (const void *)&((const struct sockaddr_in6 *)cur->ai_addr)
                    ->sin6_addr;
      if (inet_ntop(cur->ai_family, (void *)src, ip_buf,
                    (
#ifdef _WIN32
                        socklen_t
#else
                        socklen_t
#endif
                        )ip_cap) != NULL) {
        found = 1;
      }
    } else if (!found) {
      found = 1;
    }
  }
  freeaddrinfo(res);
  return found;
}

LLIR_FN void llir_net_init(void) {
#ifdef _WIN32
  static int inited = 0;
  if (!inited) {
    WSADATA llir_wsa;
    WSAStartup(MAKEWORD(2, 2), &llir_wsa);
    atexit((void (*)(void))WSACleanup);
    inited = 1;
  }
#endif
}

LLIR_FN void llir_sleep(int ms) {
  if (ms <= 0) {
    return;
  }
#ifdef _WIN32
#ifndef CREATE_WAITABLE_TIMER_HIGH_RESOLUTION
#define CREATE_WAITABLE_TIMER_HIGH_RESOLUTION 0x00000002
#endif
  HANDLE timer = CreateWaitableTimerExW(
      NULL, NULL, CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, TIMER_ALL_ACCESS);
  if (timer) {
    LARGE_INTEGER due;
    due.QuadPart = -((LONGLONG)ms * 10000LL);
    if (SetWaitableTimer(timer, &due, 0, NULL, NULL, FALSE)) {
      DWORD wait_result = WaitForSingleObject(timer, INFINITE);
      CloseHandle(timer);
      if (wait_result == WAIT_OBJECT_0)
        return;
    } else {
      CloseHandle(timer);
    }
  }
  Sleep((DWORD)ms);
#else
  struct timespec ts;
  ts.tv_sec = ms / 1000;
  ts.tv_nsec = (long)(ms % 1000) * 1000000L;
  nanosleep(&ts, NULL);
#endif
}

LLIR_FN void llir_sock_close(int s) {
  if (s < 0) {
    return;
  }
  if (s == g_llir_tls_sock && g_llir_tls_srv_ssl && g_llir_tls_srv_free) {
    g_llir_tls_srv_free(g_llir_tls_srv_ssl);
    g_llir_tls_srv_ssl = NULL;
  }
#ifdef _WIN32
  shutdown((SOCKET)s, SD_SEND);
  closesocket((SOCKET)s);
#else
  shutdown(s, SHUT_WR);
  close(s);
#endif
}

LLIR_FN int llir_sock_create(void) {
  llir_net_init();
  int sock = (int)socket(AF_INET, SOCK_STREAM, 0);
  if (sock < 0) {
    llir_set_err("socket create failed");
  } else {
    llir_set_err(NULL);
  }
  return sock;
}

LLIR_FN void llir_sock_bind(int sock, const char *ip, int port) {
  if (sock < 0 || !ip || port < 0 || port > 65535) {
    llir_set_err("invalid socket bind arguments");
    return;
  }
  int opt = 1;
#ifdef _WIN32
  setsockopt((SOCKET)sock, SOL_SOCKET, SO_REUSEADDR, (const char *)&opt,
             sizeof(opt));
#else
  setsockopt(sock, SOL_SOCKET, SO_REUSEADDR, &opt, sizeof(opt));
#endif
  struct sockaddr_in addr = {0};
  addr.sin_family = AF_INET;
  addr.sin_port = htons((uint16_t)port);
  if (inet_pton(AF_INET, ip, &addr.sin_addr) != 1) {
    llir_set_err("invalid IPv4 bind address");
    return;
  }
  if (bind((
#ifdef _WIN32
               SOCKET
#else
               int
#endif
               )sock,
           (struct sockaddr *)&addr, sizeof(addr)) < 0) {
    fprintf(stderr, "LLIR bind failed\n");
    llir_set_err("socket bind failed");
    return;
  }
  llir_set_err(NULL);
}

LLIR_FN int llir_sock_serve_bind(const char *ip, int port) {
  int s = llir_sock_create();
  if (s < 0) {
    llir_set_err("socket create failed");
    return -1;
  }
  const char *reuseport_env = getenv("LLIR_REUSEPORT");
  int reuseport_requested = reuseport_env && strcmp(reuseport_env, "1") == 0;
#if !defined(__linux__)
  if (reuseport_requested) {
    llir_set_err("LLIR_REUSEPORT=1 is supported only on Linux");
    llir_sock_close(s);
    return -1;
  }
#endif
  int opt = 1;
#ifdef _WIN32
  DWORD rto = 5000;
  setsockopt((SOCKET)s, SOL_SOCKET, SO_REUSEADDR, (const char *)&opt,
             sizeof(opt));
  setsockopt((SOCKET)s, SOL_SOCKET, SO_RCVTIMEO, (const char *)&rto,
             sizeof(rto));
#else
  struct timeval tv;
  tv.tv_sec = 5;
  tv.tv_usec = 0;
  setsockopt(s, SOL_SOCKET, SO_REUSEADDR, &opt, sizeof(opt));
  setsockopt(s, SOL_SOCKET, SO_RCVTIMEO, &tv, sizeof(tv));
#endif
#if defined(__linux__)
  if (reuseport_requested) {
    int reuseport_opt = 1;
    if (setsockopt(s, SOL_SOCKET, SO_REUSEPORT, &reuseport_opt,
                   sizeof(reuseport_opt)) < 0) {
      llir_set_err("SO_REUSEPORT setup failed");
      llir_sock_close(s);
      return -1;
    }
  }
#endif
  struct sockaddr_in addr = {0};
  addr.sin_family = AF_INET;
  addr.sin_port = htons((uint16_t)port);
  const char *bind_ip = (ip && ip[0] != '\0') ? ip : "0.0.0.0";
  if (inet_pton(AF_INET, bind_ip, &addr.sin_addr) != 1 ||
      bind((
#ifdef _WIN32
               SOCKET
#else
               int
#endif
               )s,
           (struct sockaddr *)&addr, sizeof(addr)) < 0 ||
      listen((
#ifdef _WIN32
                 SOCKET
#else
                 int
#endif
                 )s,
             128) < 0) {
    llir_set_err("bind/listen failed");
    llir_sock_close(s);
    return -1;
  }
  return s;
}

LLIR_FN void llir_sock_listen(int sock) {
  if (sock < 0) {
    llir_set_err("listen on invalid socket");
    return;
  }
  if (listen((
#ifdef _WIN32
                 SOCKET
#else
                 int
#endif
                 )sock,
             128) < 0) {
    fprintf(stderr, "LLIR listen failed\n");
    llir_set_err("socket listen failed");
    return;
  }
  llir_set_err(NULL);
}

LLIR_FN int llir_sock_accept(int sock) {
  if (sock < 0) {
    llir_set_err("accept on invalid socket");
    llir_sleep(1);
    return -1;
  }
  int accepted = (int)accept((
#ifdef _WIN32
                                 SOCKET
#else
                                 int
#endif
                                 )sock,
                             NULL, NULL);
  if (accepted < 0) {
    llir_set_err("socket accept failed");
    llir_sleep(1);
    return -1;
  }
  llir_set_err(NULL);
  return accepted;
}

LLIR_FN int llir_sock_recv_raw(int s, char *buf, int cap) {
  int is_server_sock = s >= 0 && s == g_llir_tls_sock;
  if (s < 0 || !buf || cap <= 0) {
    if (!is_server_sock)
      llir_set_err("invalid socket read arguments");
    return -1;
  }
  int received;
  if (is_server_sock && g_llir_tls_srv_ssl && g_llir_tls_srv_read) {
    received = g_llir_tls_srv_read(g_llir_tls_srv_ssl, buf, cap);
  } else {
    do {
      received = (int)recv((
#ifdef _WIN32
                               SOCKET
#else
                               int
#endif
                               )s,
                           buf, cap, 0);
    } while (
#ifndef _WIN32
        received < 0 && errno == EINTR
#else
        0
#endif
    );
  }
  if (received < 0) {
    if (!is_server_sock)
      llir_set_err("socket read failed");
  } else if (!is_server_sock) {
    llir_set_err(NULL);
  }
  return received;
}

static int llir_sock_write_all(int s, const char *data, size_t total) {
  int is_server_sock = s >= 0 && s == g_llir_tls_sock;
  if (s < 0 || (!data && total != 0)) {
    if (!is_server_sock)
      llir_set_err("invalid socket write arguments");
    return -1;
  }
  size_t sent = 0;
  int is_tls =
      (s == g_llir_tls_sock && g_llir_tls_srv_ssl && g_llir_tls_srv_write);
  int send_flags = 0;
#if !defined(_WIN32) && defined(MSG_NOSIGNAL)
  send_flags = MSG_NOSIGNAL;
#endif
  while (sent < total) {
    int chunk = (total - sent > 65536) ? 65536 : (int)(total - sent);
    int n;
    if (is_tls) {
      n = g_llir_tls_srv_write(g_llir_tls_srv_ssl, data + sent, chunk);
    } else {
      do {
        n = (int)send((
#ifdef _WIN32
                          SOCKET
#else
                          int
#endif
                          )s,
                      data + sent, chunk, send_flags);
      } while (
#ifndef _WIN32
          n < 0 && errno == EINTR
#else
          0
#endif
      );
    }
    if (n <= 0) {
      if (!is_server_sock)
        llir_set_err("socket write failed");
      return -1;
    }
    sent += (size_t)n;
  }
  if (!is_server_sock)
    llir_set_err(NULL);
  return 0;
}

LLIR_FN void llir_sock_write_n(int s, const char *data, size_t total) {
  (void)llir_sock_write_all(s, data, total);
}

LLIR_FN void llir_sock_write(int s, const char *data) {
  if (data)
    llir_sock_write_n(s, data, strlen(data));
}

static _Thread_local LlirSB *g_llir_tls_resp_capture = NULL;
static _Thread_local int g_llir_tls_resp_capture_failed = 0;
LLIR_GLOBAL atomic_size_t g_llir_resp_capture_bytes = ATOMIC_VAR_INIT(0);
static _Thread_local LlirHttpRequest *g_llir_tls_ev_req = NULL;
static _Thread_local int g_llir_tls_ev_keep = 0;
static _Thread_local char g_llir_tls_req_id[64] = "";
static _Thread_local int g_llir_tls_req_status = 200;
#define LLIR_RESP_CUSTOM_HEADERS_MAX 8192U
#define LLIR_RESP_CUSTOM_HEADER_COUNT_MAX 32U
#define LLIR_RESP_CUSTOM_HEADER_NAME_MAX 256U
#define LLIR_RESP_CUSTOM_HEADER_VALUE_MAX 4096U
static _Thread_local char g_llir_tls_resp_headers[LLIR_RESP_CUSTOM_HEADERS_MAX];
static _Thread_local size_t g_llir_tls_resp_headers_len = 0;
static _Thread_local size_t g_llir_tls_resp_headers_count = 0;

LLIR_FN int llir_tls_ev_active(void) {
  return g_llir_tls_ev_req != NULL ? 1 : 0;
}
LLIR_FN LlirHttpRequest *llir_tls_ev_get_req(void) { return g_llir_tls_ev_req; }
LLIR_FN int llir_tls_ev_get_keep_alive(void) { return g_llir_tls_ev_keep; }
LLIR_FN const char *llir_tls_get_req_id(void) { return g_llir_tls_req_id; }

LLIR_FN void llir_resp_headers_reset(void) {
  g_llir_tls_resp_headers_len = 0;
  g_llir_tls_resp_headers_count = 0;
}

static int llir_resp_header_name_eq_ci(const char *name, size_t name_len,
                                       const char *expected) {
  size_t expected_len = strlen(expected);
  if (name_len != expected_len)
    return 0;
  for (size_t i = 0; i < name_len; i++) {
    unsigned char a = (unsigned char)name[i];
    unsigned char b = (unsigned char)expected[i];
    if (a >= 'A' && a <= 'Z')
      a = (unsigned char)(a + ('a' - 'A'));
    if (b >= 'A' && b <= 'Z')
      b = (unsigned char)(b + ('a' - 'A'));
    if (a != b)
      return 0;
  }
  return 1;
}

static int llir_resp_header_name_is_managed(const char *name, size_t name_len) {
  static const char *const names[] = {"Content-Length",
                                      "Content-Type",
                                      "Transfer-Encoding",
                                      "Connection",
                                      "Keep-Alive",
                                      "Proxy-Connection",
                                      "TE",
                                      "Trailer",
                                      "Upgrade",
                                      "X-Request-Id"};
  for (size_t i = 0; i < sizeof(names) / sizeof(names[0]); i++) {
    if (llir_resp_header_name_eq_ci(name, name_len, names[i]))
      return 1;
  }
  return 0;
}

static int llir_resp_header_name_char(unsigned char c) {
  if ((c >= '0' && c <= '9') || (c >= 'A' && c <= 'Z') ||
      (c >= 'a' && c <= 'z'))
    return 1;
  switch (c) {
  case '!':
  case '#':
  case '$':
  case '%':
  case '&':
  case '\'':
  case '*':
  case '+':
  case '-':
  case '.':
  case '^':
  case '_':
  case '`':
  case '|':
  case '~':
    return 1;
  default:
    return 0;
  }
}

LLIR_FN int llir_sock_resp_header(const char *name, const char *value) {
  if (g_llir_tls_sock < 0 || !name || !value) {
    llir_set_err("invalid response header");
    return 0;
  }
  size_t name_len = 0;
  while (name_len <= LLIR_RESP_CUSTOM_HEADER_NAME_MAX && name[name_len] != '\0')
    name_len++;
  size_t value_len = 0;
  while (value_len <= LLIR_RESP_CUSTOM_HEADER_VALUE_MAX &&
         value[value_len] != '\0')
    value_len++;
  if (name_len == 0 || name_len > LLIR_RESP_CUSTOM_HEADER_NAME_MAX ||
      value_len > LLIR_RESP_CUSTOM_HEADER_VALUE_MAX ||
      llir_resp_header_name_is_managed(name, name_len)) {
    llir_set_err("invalid or reserved response header");
    return 0;
  }
  for (size_t i = 0; i < name_len; i++) {
    if (!llir_resp_header_name_char((unsigned char)name[i])) {
      llir_set_err("invalid response header name");
      return 0;
    }
  }
  for (size_t i = 0; i < value_len; i++) {
    unsigned char c = (unsigned char)value[i];
    if ((c < 0x20 && c != '\t') || c == 0x7f) {
      llir_set_err("invalid response header value");
      return 0;
    }
  }
  size_t line_len = name_len + 2 + value_len + 2;
  if (g_llir_tls_resp_headers_count >= LLIR_RESP_CUSTOM_HEADER_COUNT_MAX ||
      line_len > LLIR_RESP_CUSTOM_HEADERS_MAX - g_llir_tls_resp_headers_len) {
    llir_set_err("response header limit exceeded");
    return 0;
  }
  char *dst = g_llir_tls_resp_headers + g_llir_tls_resp_headers_len;
  memcpy(dst, name, name_len);
  dst += name_len;
  memcpy(dst, ": ", 2);
  dst += 2;
  memcpy(dst, value, value_len);
  dst += value_len;
  memcpy(dst, "\r\n", 2);
  g_llir_tls_resp_headers_len += line_len;
  g_llir_tls_resp_headers_count++;
  llir_set_err(NULL);
  return 1;
}

LLIR_FN size_t llir_resp_buffer_max(void) {
  const char *env = getenv("LLIR_RESP_BUFFER_MAX");
  if (env && env[0] >= '1' && env[0] <= '9') {
    unsigned long long v = strtoull(env, NULL, 10);
    if (v >= 1024ULL && v <= 1024ULL * 1024ULL * 1024ULL)
      return (size_t)v;
  }
  return 64U * 1024U * 1024U;
}

LLIR_FN int llir_resp_buffer_reserve(size_t bytes) {
  size_t limit = llir_resp_buffer_max();
  size_t used =
      atomic_load_explicit(&g_llir_resp_capture_bytes, memory_order_relaxed);
  for (;;) {
    if (bytes > limit || used > limit - bytes)
      return 0;
    if (atomic_compare_exchange_weak_explicit(
            &g_llir_resp_capture_bytes, &used, used + bytes,
            memory_order_acq_rel, memory_order_relaxed))
      return 1;
  }
}

LLIR_FN void llir_resp_buffer_release(size_t bytes) {
  if (bytes)
    atomic_fetch_sub_explicit(&g_llir_resp_capture_bytes, bytes,
                              memory_order_acq_rel);
}

LLIR_FN int llir_resp_header(char *header, size_t cap, int status,
                             const char *ctype, size_t body_len, int ka,
                             const char *custom_headers,
                             size_t custom_headers_len) {
  const char *ct = (ctype && ctype[0] != '\0') ? ctype : "text/plain";
  for (const char *q = ct; *q; q++) {
    if (*q == '\r' || *q == '\n') {
      ct = "text/plain";
      break;
    }
  }
  const char *reason = (status == 200)   ? "OK"
                       : (status == 201) ? "Created"
                       : (status == 400) ? "Bad Request"
                       : (status == 401) ? "Unauthorized"
                       : (status == 404) ? "Not Found"
                       : (status == 413) ? "Payload Too Large"
                                         : "Internal Server Error";
  int n = snprintf(header, cap, "HTTP/1.1 %d %s\r\nContent-Type: %s\r\n",
                   status, reason, ct);
  if (n < 0 || (size_t)n >= cap || custom_headers_len > cap - (size_t)n)
    return -1;
  size_t used = (size_t)n;
  if (custom_headers_len) {
    memcpy(header + used, custom_headers, custom_headers_len);
    used += custom_headers_len;
  }
  int tail_n =
      g_llir_tls_req_id[0] != '\0'
          ? snprintf(header + used, cap - used,
                     "Content-Length: %zu\r\nX-Request-Id: %s\r\nConnection: "
                     "%s\r\n\r\n",
                     body_len, g_llir_tls_req_id, ka ? "keep-alive" : "close")
          : snprintf(header + used, cap - used,
                     "Content-Length: %zu\r\nConnection: %s\r\n\r\n", body_len,
                     ka ? "keep-alive" : "close");
  if (tail_n < 0 || (size_t)tail_n >= cap - used)
    return -1;
  return n + tail_n + (int)custom_headers_len;
}

LLIR_FN int llir_sb_reserve_append(LlirSB *sb, size_t extra) {
#if defined(LLIR_TEST_FAIL_RESP_ALLOC)
  const char *fail_resp_alloc = getenv("LLIR_TEST_FAIL_RESP_ALLOC");
  if (fail_resp_alloc && fail_resp_alloc[0] == '1')
    return 0;
#endif
  if (!sb || sb->len == SIZE_MAX || extra > SIZE_MAX - sb->len - 1)
    return 0;
  size_t needed = sb->len + extra + 1;
  if (sb->data && needed <= sb->cap)
    return 1;
  size_t cap = sb->cap ? sb->cap : 256;
  if (extra > cap) {
    cap = needed;
  } else {
    while (cap < needed) {
      if (cap > SIZE_MAX / 2) {
        cap = needed;
        break;
      }
      cap *= 2;
    }
  }
  size_t budget_reserve = 0;
  size_t old_cap = sb->cap;
  int budget_response = (sb == g_llir_tls_resp_capture);
  if (budget_response) {
    /* A moving realloc may hold both the old and replacement buffers. */
    budget_reserve = cap;
    if (!llir_resp_buffer_reserve(budget_reserve))
      return 0;
  }
  char *data = (char *)realloc(sb->data, cap);
  if (!data) {
    llir_resp_buffer_release(budget_reserve);
    return 0;
  }
  if (budget_response)
    llir_resp_buffer_release(old_cap);
  sb->data = data;
  sb->cap = cap;
  return 1;
}

LLIR_FN void llir_resp_capture_free(char *data, size_t cap) {
  free(data);
  llir_resp_buffer_release(cap);
}

LLIR_FN void llir_sock_resp_n(int s, int status, const char *ctype,
                              const char *body, size_t body_len) {
  if (s < 0) {
    llir_resp_headers_reset();
    return;
  }
  if (g_llir_tls_resp_capture_failed) {
    llir_resp_headers_reset();
    return;
  }
  g_llir_tls_req_status = status;
  const char *b = body ? body : "";
  if (!body)
    body_len = 0;
  char header[1024 + LLIR_RESP_CUSTOM_HEADERS_MAX];
  int ka = g_llir_tls_keep_alive;
  int n =
      llir_resp_header(header, sizeof(header), status, ctype, body_len, ka,
                       g_llir_tls_resp_headers, g_llir_tls_resp_headers_len);
  llir_resp_headers_reset();
  if (n > 0 && (size_t)n < sizeof(header)) {
    if (g_llir_tls_resp_capture != NULL) {
      LlirSB *capture = g_llir_tls_resp_capture;
      size_t extra = (size_t)n;
      if (body_len > SIZE_MAX - extra ||
          !llir_sb_reserve_append(capture, extra + body_len)) {
        llir_resp_capture_free(capture->data, capture->cap);
        capture->data = NULL;
        capture->len = 0;
        capture->cap = 0;
        g_llir_tls_resp_capture_failed = 1;
        g_llir_tls_req_status = 500;
        return;
      }
      memcpy(capture->data + capture->len, header, extra);
      memcpy(capture->data + capture->len + extra, b, body_len);
      capture->len += extra + body_len;
      capture->data[capture->len] = '\0';
      return;
    }
    if (llir_sock_write_all(s, header, (size_t)n) != 0 ||
        llir_sock_write_all(s, b, body_len) != 0) {
      ka = 0;
    }
  } else {
    llir_sock_close(s);
    return;
  }
  if (!ka) {
    llir_sock_close(s);
    if (s == g_llir_tls_sock) {
      g_llir_tls_sock = -1;
    }
  }
}

LLIR_FN void llir_sock_resp(int s, int status, const char *ctype,
                            const char *body) {
  llir_sock_resp_n(s, status, ctype, body, body ? strlen(body) : 0);
}

LLIR_FN size_t llir_resp_file_max(void) {
  const char *env = getenv("LLIR_RESP_FILE_MAX");
  if (env && env[0] >= '1' && env[0] <= '9') {
    unsigned long long v = strtoull(env, NULL, 10);
    if (v >= 1024ULL && v <= 256ULL * 1024ULL * 1024ULL)
      return (size_t)v;
  }
  return 16U * 1024U * 1024U;
}

LLIR_FN void llir_sock_resp_file_type(int s, const char *path,
                                      const char *ctype) {
  if (s < 0)
    return;
  const char *safe_ct = (ctype && ctype[0] != '\0' && llir_hdr_is_safe(ctype))
                            ? ctype
                            : "application/octet-stream";
  FILE *f = llir_fs_fopen_safe(path, "rb");
  if (!f) {
    llir_sock_resp(s, 404, "text/plain", "not found");
    return;
  }
#ifdef _WIN32
  if (_fseeki64(f, 0, SEEK_END) != 0) {
    fclose(f);
    llir_sock_resp(s, 500, "text/plain", "file read failed");
    return;
  }
  __int64 end = _ftelli64(f);
  int seek_start_ok = _fseeki64(f, 0, SEEK_SET) == 0;
#else
  if (fseeko(f, 0, SEEK_END) != 0) {
    fclose(f);
    llir_sock_resp(s, 500, "text/plain", "file read failed");
    return;
  }
  off_t end = ftello(f);
  int seek_start_ok = fseeko(f, 0, SEEK_SET) == 0;
#endif
  if (end < 0 || (uintmax_t)end > (uintmax_t)SIZE_MAX || !seek_start_ok) {
    fclose(f);
    llir_sock_resp(s, 500, "text/plain", "file read failed");
    return;
  }
  size_t len = (size_t)end;
  if (len > llir_resp_file_max()) {
    fclose(f);
    llir_sock_resp(s, 413, "text/plain", "payload too large");
    return;
  }
  char header[1024 + LLIR_RESP_CUSTOM_HEADERS_MAX];
  int ka = g_llir_tls_keep_alive;
  int hn =
      llir_resp_header(header, sizeof(header), 200, safe_ct, len, ka,
                       g_llir_tls_resp_headers, g_llir_tls_resp_headers_len);
  llir_resp_headers_reset();
  if (hn <= 0 || (size_t)hn >= sizeof(header) || len > SIZE_MAX - (size_t)hn) {
    fclose(f);
    llir_sock_resp(s, 500, "text/plain", "file read failed");
    return;
  }
  size_t total = (size_t)hn + len;
  if (g_llir_tls_resp_capture) {
    LlirSB *capture = g_llir_tls_resp_capture;
    if (!llir_sb_reserve_append(capture, total)) {
      fclose(f);
      llir_resp_capture_free(capture->data, capture->cap);
      capture->data = NULL;
      capture->len = 0;
      capture->cap = 0;
      llir_sock_resp(s, 500, "text/plain", "file read failed");
      return;
    }
    size_t old_len = capture->len;
    memcpy(capture->data + old_len, header, (size_t)hn);
    if (len && fread(capture->data + old_len + (size_t)hn, 1, len, f) != len) {
      capture->data[old_len] = '\0';
      fclose(f);
      llir_sock_resp(s, 500, "text/plain", "file read failed");
      return;
    }
    fclose(f);
    capture->len = old_len + total;
    capture->data[capture->len] = '\0';
    g_llir_tls_req_status = 200;
    return;
  }
  if (total > SIZE_MAX - 1) {
    fclose(f);
    llir_sock_resp(s, 500, "text/plain", "file read failed");
    return;
  }
  size_t alloc_size = total ? total : 1;
  if (!llir_resp_buffer_reserve(alloc_size)) {
    fclose(f);
    llir_sock_resp(s, 500, "text/plain", "response memory limit reached");
    return;
  }
  char *response = (char *)malloc(alloc_size);
  if (!response) {
    llir_resp_buffer_release(alloc_size);
    fclose(f);
    llir_sock_resp(s, 500, "text/plain", "file read failed");
    return;
  }
  memcpy(response, header, (size_t)hn);
  if (len && fread(response + hn, 1, len, f) != len) {
    free(response);
    llir_resp_buffer_release(alloc_size);
    fclose(f);
    llir_sock_resp(s, 500, "text/plain", "file read failed");
    return;
  }
  fclose(f);
  g_llir_tls_req_status = 200;
  if (llir_sock_write_all(s, response, total) != 0) {
    ka = 0;
  }
  free(response);
  llir_resp_buffer_release(alloc_size);
  if (!ka) {
    llir_sock_close(s);
    if (s == g_llir_tls_sock)
      g_llir_tls_sock = -1;
  }
}

LLIR_FN void llir_sock_resp_file(int s, const char *path) {
  llir_sock_resp_file_type(s, path, "application/octet-stream");
}

typedef void (*LlirServeWorker)(int client_sock);

#define LLIR_SERVE_POOL_THREADS 16
#define LLIR_SERVE_MAX_THREADS 64
#define LLIR_SERVE_QUEUE_CAP 256

LLIR_FN int llir_serve_worker_count(void);

typedef struct LlirServePool {
  int socks[LLIR_SERVE_QUEUE_CAP];
  int head;
  int tail;
  int count;
  int stop;
  LlirServeWorker worker;
#ifdef _WIN32
  CRITICAL_SECTION mu;
  CONDITION_VARIABLE cv_nonempty;
#else
  pthread_mutex_t mu;
  pthread_cond_t cv_nonempty;
#endif
} LlirServePool;

#ifdef _WIN32
static DWORD WINAPI llir_serve_pool_win_worker(LPVOID p) {
  LlirServePool *pool = (LlirServePool *)p;
  for (;;) {
    EnterCriticalSection(&pool->mu);
    while (pool->count == 0 && !pool->stop) {
      SleepConditionVariableCS(&pool->cv_nonempty, &pool->mu, INFINITE);
    }
    if (pool->count == 0 && pool->stop) {
      LeaveCriticalSection(&pool->mu);
      break;
    }
    int csock = pool->socks[pool->head];
    pool->head = (pool->head + 1) % LLIR_SERVE_QUEUE_CAP;
    pool->count--;
    LeaveCriticalSection(&pool->mu);

    pool->worker(csock);
    llir_req_arena_leave();
    llir_scratch_reset();
  }
  llir_sql_close_worker_read_db();
  llir_scratch_thread_cleanup();
  return 0;
}
#else
static void *llir_serve_pool_posix_worker(void *p) {
  LlirServePool *pool = (LlirServePool *)p;
  for (;;) {
    pthread_mutex_lock(&pool->mu);
    while (pool->count == 0 && !pool->stop) {
      pthread_cond_wait(&pool->cv_nonempty, &pool->mu);
    }
    if (pool->count == 0 && pool->stop) {
      pthread_mutex_unlock(&pool->mu);
      break;
    }
    int csock = pool->socks[pool->head];
    pool->head = (pool->head + 1) % LLIR_SERVE_QUEUE_CAP;
    pool->count--;
    pthread_mutex_unlock(&pool->mu);

    pool->worker(csock);
    llir_req_arena_leave();
    llir_scratch_reset();
  }
  llir_sql_close_worker_read_db();
  llir_scratch_thread_cleanup();
  return NULL;
}
#endif

LLIR_FN void llir_sock_serve_run_legacy(int listen_sock,
                                        LlirServeWorker worker) {
  if (listen_sock < 0 || !worker)
    return;
  llir_install_sig_handlers();
  g_llir_stop = 0;

  LlirServePool pool;
  memset(&pool, 0, sizeof(pool));
  pool.worker = worker;
#ifdef _WIN32
  InitializeCriticalSection(&pool.mu);
  InitializeConditionVariable(&pool.cv_nonempty);
  HANDLE threads[LLIR_SERVE_MAX_THREADS];
  int spawned = 0;
  int worker_limit = llir_serve_worker_count();
  for (int i = 0; i < worker_limit; i++) {
    HANDLE h =
        CreateThread(NULL, 0, llir_serve_pool_win_worker, &pool, 0, NULL);
    if (h)
      threads[spawned++] = h;
  }
#else
  pthread_mutex_init(&pool.mu, NULL);
  pthread_cond_init(&pool.cv_nonempty, NULL);
  pthread_t threads[LLIR_SERVE_MAX_THREADS];
  int spawned = 0;
  int worker_limit = llir_serve_worker_count();
  for (int i = 0; i < worker_limit; i++) {
    if (pthread_create(&threads[spawned], NULL, llir_serve_pool_posix_worker,
                       &pool) == 0) {
      spawned++;
    }
  }
#endif

  while (!g_llir_stop) {
#ifdef _WIN32
    fd_set rfds;
    FD_ZERO(&rfds);
    FD_SET((SOCKET)listen_sock, &rfds);
    struct timeval tv;
    tv.tv_sec = 0;
    tv.tv_usec = 200000;
    int ready = select(listen_sock + 1, &rfds, NULL, NULL, &tv);
#else
    struct pollfd pfd;
    pfd.fd = listen_sock;
    pfd.events = POLLIN;
    pfd.revents = 0;
    int ready = poll(&pfd, 1, 200);
#endif
    if (ready <= 0)
      continue;

    int csock = llir_sock_accept(listen_sock);
    if (csock < 0)
      continue;

#ifdef _WIN32
    DWORD rto = 5000;
    setsockopt((SOCKET)csock, SOL_SOCKET, SO_RCVTIMEO, (const char *)&rto,
               sizeof(rto));
#else
    struct timeval ctv;
    ctv.tv_sec = 5;
    ctv.tv_usec = 0;
    setsockopt(csock, SOL_SOCKET, SO_RCVTIMEO, &ctv, sizeof(ctv));
#endif

    int queued = 0;
    if (spawned > 0) {
#ifdef _WIN32
      EnterCriticalSection(&pool.mu);
      if (pool.count < LLIR_SERVE_QUEUE_CAP) {
        pool.socks[pool.tail] = csock;
        pool.tail = (pool.tail + 1) % LLIR_SERVE_QUEUE_CAP;
        pool.count++;
        queued = 1;
        WakeConditionVariable(&pool.cv_nonempty);
      }
      LeaveCriticalSection(&pool.mu);
#else
      pthread_mutex_lock(&pool.mu);
      if (pool.count < LLIR_SERVE_QUEUE_CAP) {
        pool.socks[pool.tail] = csock;
        pool.tail = (pool.tail + 1) % LLIR_SERVE_QUEUE_CAP;
        pool.count++;
        queued = 1;
        pthread_cond_signal(&pool.cv_nonempty);
      }
      pthread_mutex_unlock(&pool.mu);
#endif
    }
    if (!queued) {
      /* Backpressure: execute inline if pool unavailable or queue saturated */
      worker(csock);
      llir_req_arena_leave();
      llir_scratch_reset();
    }
  }

#ifdef _WIN32
  EnterCriticalSection(&pool.mu);
  pool.stop = 1;
  WakeAllConditionVariable(&pool.cv_nonempty);
  LeaveCriticalSection(&pool.mu);
  if (spawned > 0) {
    DWORD wait_rc = WaitForMultipleObjects((DWORD)spawned, threads, TRUE, 3000);
    if (wait_rc != WAIT_OBJECT_0) {
      /* Keep the stack-owned pool and its lock alive until every worker exits.
       */
      for (int i = 0; i < spawned; i++) {
        DWORD thread_rc;
        do {
          thread_rc = WaitForSingleObject(threads[i], 1000);
        } while (thread_rc != WAIT_OBJECT_0);
      }
    }
    for (int i = 0; i < spawned; i++)
      CloseHandle(threads[i]);
  }
  DeleteCriticalSection(&pool.mu);
#else
  pthread_mutex_lock(&pool.mu);
  pool.stop = 1;
  pthread_cond_broadcast(&pool.cv_nonempty);
  pthread_mutex_unlock(&pool.mu);
  for (int i = 0; i < spawned; i++) {
    pthread_join(threads[i], NULL);
  }
  pthread_mutex_destroy(&pool.mu);
  pthread_cond_destroy(&pool.cv_nonempty);
#endif
  llir_sock_close(listen_sock);
}

static const char *llir_sock_find_eoh_from(const char *buf, size_t len,
                                           size_t start_pos, size_t *out_sep) {
  if (!buf || len == 0U)
    return NULL;
  size_t i = (start_pos > 3U) ? (start_pos - 3U) : 0U;
  if (i >= len)
    i = 0U;
  const char *end = buf + len;
  while (i < len) {
    const char *nl = (const char *)memchr(buf + i, '\n', len - i);
    if (!nl)
      break;
    if (nl > buf && nl[-1] == '\r' && nl + 2 < end && nl[1] == '\r' &&
        nl[2] == '\n') {
      *out_sep = 4;
      return nl - 1;
    }
    if (nl + 1 < end && nl[1] == '\n') {
      *out_sep = 2;
      return nl;
    }
    i = (size_t)(nl - buf) + 1U;
  }
  return NULL;
}

LLIR_FN const char *llir_sock_find_eoh(const char *buf, size_t len,
                                       size_t *out_sep) {
  return llir_sock_find_eoh_from(buf, len, 0U, out_sep);
}

#ifndef LLIR_RT_EXPORT
typedef struct LlirConnBuf {
  char leftover[16384];
  size_t leftover_len;
  int keep_alive;
} LlirConnBuf;
#endif

LLIR_FN int llir_http_validate_headers(const char *buf, const char *hdr_end,
                                       size_t max_body, size_t *out_cl,
                                       int *out_keep_alive) {
  size_t cl = 0;
  int seen_cl = 0;
  int is_http10 = 0;
  int conn_close = 0;
  int conn_ka = 0;

  const char *nl0 = (const char *)memchr(buf, '\n', (size_t)(hdr_end - buf));
  if (nl0) {
    size_t rl_len = (size_t)(nl0 - buf);
    if (rl_len >= 8 && memcmp(nl0 - 8, "HTTP/1.0", 8) == 0) {
      is_http10 = 1;
    } else if (rl_len >= 9 && nl0[-1] == '\r' &&
               memcmp(nl0 - 9, "HTTP/1.0", 8) == 0) {
      is_http10 = 1;
    }
  }
  const char *allowed_origin = getenv("LLIR_ALLOWED_ORIGIN");
  const char *req_origin_env = getenv("LLIR_REQUIRE_ORIGIN");
  int need_origin = (allowed_origin != NULL && allowed_origin[0] != '\0');
  int require_origin = (req_origin_env != NULL && req_origin_env[0] == '1');
  int seen_origin = 0;
  int origin_ok = !need_origin;

  const char *scan = nl0 ? (nl0 + 1) : hdr_end;
  while (scan < hdr_end) {
    const char *nl = (const char *)memchr(scan, '\n', (size_t)(hdr_end - scan));
    const char *line_end = nl ? nl : hdr_end;
    const char *clean_end =
        (line_end > scan && line_end[-1] == '\r') ? (line_end - 1) : line_end;
    size_t hlen = (size_t)(clean_end - scan);
    const char *colon = (const char *)memchr(scan, ':', hlen);
    if (!colon || !llir_http_valid_field_name(scan, (size_t)(colon - scan))) {
      llir_sec_log("http", "400 Bad Request: invalid header field name");
      return 0;
    }
    if (hlen >= 18 &&
        llir_ascii_strncasecmp(scan, "Transfer-Encoding:", 18) == 0) {
      llir_sec_log("http", "400 Bad Request: disallowed Transfer-Encoding");
      return 0;
    }
    if (hlen >= 11 && llir_ascii_strncasecmp(scan, "Connection:", 11) == 0) {
      const char *cp = scan + 11;
      while (cp < clean_end && (*cp == ' ' || *cp == '\t'))
        cp++;
      size_t clen = (size_t)(clean_end - cp);
      if (clen >= 5 && llir_ascii_strncasecmp(cp, "close", 5) == 0) {
        conn_close = 1;
      } else if (clen >= 10 &&
                 llir_ascii_strncasecmp(cp, "keep-alive", 10) == 0) {
        conn_ka = 1;
      }
    }
    if ((need_origin || require_origin) && hlen >= 7 &&
        llir_ascii_strncasecmp(scan, "Origin:", 7) == 0) {
      if (seen_origin) {
        llir_sec_log("http", "400 Bad Request: duplicate Origin header");
        return 0;
      }
      seen_origin = 1;
      if (need_origin) {
        const char *op = scan + 7;
        while (op < clean_end && (*op == ' ' || *op == '\t'))
          op++;
        size_t olen = (size_t)(clean_end - op);
        size_t alen = strlen(allowed_origin);
        origin_ok = (olen == alen && memcmp(op, allowed_origin, alen) == 0);
      }
    }
    if (hlen >= 15 &&
        llir_ascii_strncasecmp(scan, "Content-Length:", 15) == 0) {
      if (seen_cl) {
        llir_sec_log("http", "400 Bad Request: duplicate Content-Length");
        return 0;
      }
      const char *p = scan + 15;
      while (p < clean_end && (*p == ' ' || *p == '\t'))
        p++;
      if (p >= clean_end || *p < '0' || *p > '9') {
        llir_sec_log("http", "400 Bad Request: invalid Content-Length");
        return 0;
      }
      while (p < clean_end && *p >= '0' && *p <= '9') {
        size_t d = (size_t)(*p - '0');
        if (cl > (max_body - d) / 10) {
          llir_sec_log("http",
                       "400 Bad Request: Content-Length exceeds 256 KiB");
          return 0;
        }
        cl = cl * 10 + d;
        p++;
      }
      while (p < clean_end && (*p == ' ' || *p == '\t'))
        p++;
      if (p != clean_end) {
        llir_sec_log("http",
                     "400 Bad Request: trailing chars in Content-Length");
        return 0;
      }
      seen_cl = 1;
    }
    if (!nl)
      break;
    scan = nl + 1;
  }

  if ((require_origin && !seen_origin) || !origin_ok) {
    llir_sec_log("http", "400 Bad Request: Origin mismatch or missing against "
                         "LLIR_ALLOWED_ORIGIN");
    return 0;
  }
  if (out_cl)
    *out_cl = cl;
  if (out_keep_alive)
    *out_keep_alive = conn_close ? 0 : (is_http10 ? conn_ka : 1);
  return 1;
}

LLIR_FN LlirHttpRequest *llir_sock_read_req_ka(int s, LlirConnBuf *cbuf) {
  if (s < 0) {
    return llir_http_make_invalid();
  }
  const size_t MAX_HDR = 16384;
  const size_t MAX_BODY = 262144;
  char *buf = (char *)llir_scratch_alloc(MAX_HDR + 1);
  if (!buf) {
    return llir_http_make_invalid();
  }
  size_t total = 0;
  const char *hdr_end = NULL;
  size_t eoh_sep = 0;

  if (cbuf && cbuf->leftover_len > 0) {
    size_t copy_n = cbuf->leftover_len;
    if (copy_n > MAX_HDR)
      copy_n = MAX_HDR;
    memcpy(buf, cbuf->leftover, copy_n);
    total = copy_n;
    cbuf->leftover_len = 0;
    buf[total] = '\0';
    hdr_end = llir_sock_find_eoh(buf, total, &eoh_sep);
  }

  while (!hdr_end && total < MAX_HDR) {
    int n = llir_sock_recv_raw(s, buf + total, (int)(MAX_HDR - total));
    if (n <= 0)
      break;
    total += (size_t)n;
    buf[total] = '\0';
    hdr_end = llir_sock_find_eoh(buf, total, &eoh_sep);
  }
  if (total == 0 && cbuf != NULL) {
    return NULL; /* Clean EOF between keep-alive requests */
  }
  if (!hdr_end) {
    llir_sec_log("http", "400 Bad Request: incomplete or oversized headers");
    return llir_http_make_invalid();
  }

  size_t hdr_bytes = (size_t)(hdr_end - buf) + eoh_sep;
  size_t cl = 0;
  int ka = 1;
  if (!llir_http_validate_headers(buf, hdr_end, MAX_BODY, &cl, &ka)) {
    return llir_http_make_invalid();
  }
  if (cbuf) {
    cbuf->keep_alive = ka;
  }

  size_t want = hdr_bytes + cl;
  if (want > total) {
    if (want > MAX_HDR) {
      char *big = (char *)llir_scratch_alloc(want + 1);
      if (!big) {
        return llir_http_make_invalid();
      }
      memcpy(big, buf, total);
      buf = big;
    }
    while (total < want) {
      int m = llir_sock_recv_raw(s, buf + total, (int)(want - total));
      if (m <= 0) {
        return llir_http_make_invalid();
      }
      total += (size_t)m;
    }
    buf[total] = '\0';
  } else if (cbuf && total > want) {
    size_t extra = total - want;
    if (extra > sizeof(cbuf->leftover)) {
      extra = sizeof(cbuf->leftover);
    }
    memcpy(cbuf->leftover, buf + want, extra);
    cbuf->leftover_len = extra;
    buf[want] = '\0';
  }
  return llir_http_parse(buf, want);
}

LLIR_FN LlirHttpRequest *llir_sock_read_req(int s) {
  return llir_sock_read_req_ka(s, NULL);
}

#ifdef __linux__
#include <errno.h>
#include <fcntl.h>
#include <sys/epoll.h>

#elif !defined(_WIN32)
#include <errno.h>
#include <fcntl.h>
#endif

typedef enum {
  LLIR_CONN_FREE = 0,
  LLIR_CONN_TLS_HANDSHAKE,
  LLIR_CONN_READING_HEADERS,
  LLIR_CONN_READING_BODY,
  LLIR_CONN_QUEUED,
  LLIR_CONN_WRITING,
  LLIR_CONN_KEEPALIVE
} LlirConnState;

#define LLIR_EV_MAX_CONNS 1024
#define LLIR_EV_MAX_HDR 16384U
#define LLIR_EV_MAX_BODY 262144U
#define LLIR_EV_DONE_CAP 1024

typedef struct LlirEvConn {
  int sock;
  void *ssl;
  int tls_want_write;
#ifdef _WIN32
  _Atomic LlirConnState state;
#else
  LlirConnState state;
#endif
  uint32_t gen;
#ifdef _WIN32
  atomic_uint_fast64_t deadline_ms;
#else
  uint64_t deadline_ms;
#endif
  char *in_buf;
  size_t in_len;
  size_t in_cap;
  size_t eoh_scan_pos;
  size_t hdr_bytes;
  size_t content_length;
  int keep_alive;
  int ka_count;
  char *out_buf;
  size_t out_len;
  size_t out_sent;
  size_t out_cap;
#ifdef __linux__
  uint32_t epoll_mask;
#endif
#ifdef _WIN32
  OVERLAPPED ov;
  OVERLAPPED done_ov;
  WSABUF wbuf;
  atomic_int io_op; /* 0 = none, 1 = recv, 2 = send */
  atomic_int io_pending;
#endif
} LlirEvConn;

typedef struct LlirEvWorkItem {
  int conn_id;
  uint32_t gen;
  int sock;
  char *raw_req;
  size_t req_len;
  size_t raw_req_cap;
  int keep_alive;
  char req_id[48];
} LlirEvWorkItem;

typedef struct LlirEvDoneItem {
  int conn_id;
  uint32_t gen;
  char *out_buf;
  size_t out_len;
  size_t out_cap;
  int keep_alive;
} LlirEvDoneItem;

typedef int (*LlirServeFastHandler)(int);
_Thread_local static LlirServeFastHandler g_llir_tls_fast_handler = NULL;

LLIR_FN void
llir_sock_serve_set_fast_handler(LlirServeFastHandler fast_handler) {
  g_llir_tls_fast_handler = fast_handler;
}

typedef struct LlirEvServer {
  LlirEvConn conns[LLIR_EV_MAX_CONNS];
  LlirEvWorkItem work_q[LLIR_SERVE_QUEUE_CAP];
  int work_head;
  int work_tail;
  int work_count;
  LlirEvDoneItem done_q[LLIR_EV_DONE_CAP];
  int done_head;
  int done_tail;
  int done_count;
  int stop;
  LlirServeWorker worker;
  LlirServeFastHandler fast_handler;
  int metrics_enabled;
  int access_log_enabled;
  int max_cid;
  uint64_t last_sweep_ms;
  void *tls_ctx;
#ifdef _WIN32
  HANDLE iocp;
  int iocp_mode;
  atomic_int iocp_force_cancel;
#endif
  int wake_r;
  int wake_w;
  size_t max_conns;
  size_t max_queue;
  size_t max_hdr;
  size_t max_body;
  size_t max_ingress;
  atomic_size_t ingress_bytes;
  uint64_t tls_to_ms;
  uint64_t hdr_to_ms;
  uint64_t body_to_ms;
  uint64_t ka_to_ms;
  uint64_t write_to_ms;
  atomic_uint_fast64_t req_seq;
  atomic_uint_fast64_t m_requests;
  atomic_uint_fast64_t m_2xx;
  atomic_uint_fast64_t m_4xx;
  atomic_uint_fast64_t m_5xx;
  atomic_uint_fast64_t m_503;
  atomic_uint_fast64_t m_timeouts;
  atomic_uint_fast64_t m_lat_ms_sum;
  atomic_uint_fast64_t m_lat_ms_max;
  atomic_int m_active_conns;
#ifdef __linux__
  int epfd;
#endif
#ifdef _WIN32
  CRITICAL_SECTION mu;
  CONDITION_VARIABLE cv_work;
#else
  pthread_mutex_t mu;
  pthread_cond_t cv_work;
#endif
} LlirEvServer;

LLIR_FN uint64_t llir_monotonic_ms(void) {
#ifdef _WIN32
  return (uint64_t)GetTickCount64();
#else
  struct timespec ts;
  clock_gettime(CLOCK_MONOTONIC, &ts);
  return (uint64_t)ts.tv_sec * 1000ULL + (uint64_t)ts.tv_nsec / 1000000ULL;
#endif
}

LLIR_FN uint64_t llir_ev_timeout_ms(const char *env_name, uint64_t def_ms) {
  const char *v = getenv(env_name);
  if (v && v[0] >= '1' && v[0] <= '9') {
    uint64_t n = (uint64_t)strtoull(v, NULL, 10);
    if (n >= 50ULL && n <= 300000ULL)
      return n;
  }
  return def_ms;
}

LLIR_FN void llir_sock_set_nonblock(int s, int nb) {
  if (s < 0)
    return;
#ifdef _WIN32
  u_long mode = nb ? 1UL : 0UL;
  ioctlsocket((SOCKET)s, FIONBIO, &mode);
#else
  int fl = fcntl(s, F_GETFL, 0);
  if (fl >= 0) {
    fcntl(s, F_SETFL, nb ? (fl | O_NONBLOCK) : (fl & ~O_NONBLOCK));
  }
#endif
}

LLIR_FN int llir_ev_would_block(void) {
#ifdef _WIN32
  int e = WSAGetLastError();
  return (e == WSAEWOULDBLOCK || e == WSAEINTR);
#else
  return (errno == EAGAIN || errno == EWOULDBLOCK || errno == EINTR);
#endif
}

LLIR_FN void llir_ev_wake(LlirEvServer *ev) {
  if (!ev || ev->wake_w < 0)
    return;
  char b = 1;
#ifdef _WIN32
  send((SOCKET)ev->wake_w, &b, 1, 0);
#else
  ssize_t r = write(ev->wake_w, &b, 1);
  (void)r;
#endif
}

LLIR_FN void llir_ev_drain_wake(LlirEvServer *ev) {
  if (!ev || ev->wake_r < 0)
    return;
  char buf[64];
  for (;;) {
#ifdef _WIN32
    int n = recv((SOCKET)ev->wake_r, buf, sizeof(buf), 0);
#else
    ssize_t n = read(ev->wake_r, buf, sizeof(buf));
#endif
    if (n <= 0)
      break;
  }
}

LLIR_FN size_t llir_ev_limit(const char *env_name, size_t def_v, size_t min_v,
                             size_t max_v) {
  const char *v = getenv(env_name);
  if (v && v[0] >= '1' && v[0] <= '9') {
    size_t n = (size_t)strtoull(v, NULL, 10);
    if (n >= min_v && n <= max_v)
      return n;
  }
  return def_v;
}

LLIR_FN int llir_serve_default_workers(void) {
  int cpus = 0;
#if defined(_WIN32)
  SYSTEM_INFO si;
  GetSystemInfo(&si);
  cpus = (int)si.dwNumberOfProcessors;
#elif defined(__linux__) && defined(_GNU_SOURCE)
  cpu_set_t set;
  CPU_ZERO(&set);
  if (sched_getaffinity(0, sizeof(set), &set) == 0) {
    cpus = CPU_COUNT(&set);
  }
  if (cpus <= 0) {
    long n = sysconf(_SC_NPROCESSORS_ONLN);
    if (n > 0)
      cpus = (int)n;
  }
#elif defined(_SC_NPROCESSORS_ONLN)
  long n = sysconf(_SC_NPROCESSORS_ONLN);
  if (n > 0)
    cpus = (int)n;
#endif
  if (cpus <= 0)
    return LLIR_SERVE_POOL_THREADS;
  if (cpus < 2)
    return 2;
  if (cpus > LLIR_SERVE_POOL_THREADS)
    return LLIR_SERVE_POOL_THREADS;
  return cpus;
}

LLIR_FN int llir_serve_worker_count(void) {
  const char *configured = getenv("LLIR_SERVE_WORKERS");
  if (!configured || configured[0] < '1' || configured[0] > '9') {
    return llir_serve_default_workers();
  }
  char *end = NULL;
  unsigned long long count = strtoull(configured, &end, 10);
  if (!end || *end != '\0' || count < 1 || count > LLIR_SERVE_MAX_THREADS) {
    return llir_serve_default_workers();
  }
  return (int)count;
}

LLIR_FN int llir_ev_ingress_reserve(LlirEvServer *ev, size_t bytes) {
  if (!ev || bytes == 0)
    return 1;
  if (bytes > ev->max_ingress)
    return 0;
  size_t used = atomic_load_explicit(&ev->ingress_bytes, memory_order_relaxed);
  for (;;) {
    if (used > ev->max_ingress - bytes)
      return 0;
    if (atomic_compare_exchange_weak_explicit(
            &ev->ingress_bytes, &used, used + bytes, memory_order_acq_rel,
            memory_order_relaxed)) {
      return 1;
    }
  }
}

LLIR_FN void llir_ev_ingress_release(LlirEvServer *ev, size_t bytes) {
  if (ev && bytes)
    atomic_fetch_sub_explicit(&ev->ingress_bytes, bytes, memory_order_acq_rel);
}

LLIR_FN void llir_ev_extract_req_id(LlirEvServer *ev, const char *raw,
                                    size_t len, char out[48]) {
  const char *scan = raw;
  const char *end = raw + len;
  while (scan < end) {
    const char *nl = (const char *)memchr(scan, '\n', (size_t)(end - scan));
    const char *le = nl ? nl : end;
    const char *ce = (le > scan && le[-1] == '\r') ? (le - 1) : le;
    if (ce == scan)
      break;
    size_t hlen = (size_t)(ce - scan);
    if (hlen >= 13 && llir_ascii_strncasecmp(scan, "X-Request-Id:", 13) == 0) {
      const char *p = scan + 13;
      while (p < ce && (*p == ' ' || *p == '\t'))
        p++;
      size_t idlen = (size_t)(ce - p);
      if (idlen >= 1 && idlen < 47) {
        int ok = 1;
        for (size_t i = 0; i < idlen; i++) {
          unsigned char ch = (unsigned char)p[i];
          if (!((ch >= 'a' && ch <= 'z') || (ch >= 'A' && ch <= 'Z') ||
                (ch >= '0' && ch <= '9') || ch == '-' || ch == '_')) {
            ok = 0;
            break;
          }
        }
        if (ok) {
          memcpy(out, p, idlen);
          out[idlen] = '\0';
          return;
        }
      }
    }
    if (!nl)
      break;
    scan = nl + 1;
  }
  uint64_t seq = atomic_fetch_add(&ev->req_seq, 1) + 1;
  snprintf(out, 48, "req-%08llx-%04llx",
           (unsigned long long)llir_monotonic_ms(),
           (unsigned long long)(seq & 0xFFFFULL));
}

LLIR_FN void *llir_ev_ssl_new_fd(void *ctx, int sock);
LLIR_FN int llir_ev_ssl_accept(void *ssl);
LLIR_FN int llir_ev_ssl_read(void *ssl, void *buf, int n);
LLIR_FN int llir_ev_ssl_write(void *ssl, const void *buf, int n);
LLIR_FN int llir_ev_ssl_get_error(void *ssl, int rc);
LLIR_FN void llir_ev_ssl_free(void *ssl);

LLIR_FN void llir_ev_close_conn(LlirEvServer *ev, int cid) {
  if (!ev || cid < 0 || cid >= LLIR_EV_MAX_CONNS)
    return;
  LlirEvConn *c = &ev->conns[cid];
  if (c->state == LLIR_CONN_FREE)
    return;
#ifdef __linux__
  if (ev->epfd >= 0 && c->sock >= 0) {
    epoll_ctl(ev->epfd, EPOLL_CTL_DEL, c->sock, NULL);
  }
#endif
  if (c->ssl) {
    llir_ev_ssl_free(c->ssl);
    c->ssl = NULL;
  }
  if (c->sock >= 0)
    llir_sock_close(c->sock);
  free(c->in_buf);
  llir_ev_ingress_release(ev, c->in_cap);
  free(c->out_buf);
  if (c->out_cap)
    atomic_fetch_sub_explicit(&g_llir_resp_capture_bytes, c->out_cap,
                              memory_order_acq_rel);
  uint32_t next_gen = c->gen + 1;
  memset(c, 0, sizeof(*c));
  c->sock = -1;
  c->gen = next_gen;
  c->state = LLIR_CONN_FREE;
  atomic_fetch_sub(&ev->m_active_conns, 1);
}

LLIR_FN void llir_ev_set_static_resp(LlirEvServer *ev, int cid, int status,
                                     const char *msg, int ka) {
  LlirEvConn *c = &ev->conns[cid];
  const char *reason = (status == 400)   ? "Bad Request"
                       : (status == 503) ? "Service Unavailable"
                                         : "Error";
  const char *body = msg ? msg : reason;
  size_t blen = strlen(body);
  size_t cap = blen + 192;
  if (!llir_resp_buffer_reserve(cap)) {
    llir_ev_close_conn(ev, cid);
    return;
  }
  char *ob = (char *)malloc(cap);
  if (!ob) {
    llir_resp_buffer_release(cap);
    llir_ev_close_conn(ev, cid);
    return;
  }
  int n =
      snprintf(ob, cap,
               "HTTP/1.1 %d %s\r\nContent-Type: text/plain\r\nContent-Length: "
               "%zu\r\nConnection: %s\r\n\r\n%s",
               status, reason, blen, ka ? "keep-alive" : "close", body);
  free(c->out_buf);
  if (c->out_cap)
    atomic_fetch_sub_explicit(&g_llir_resp_capture_bytes, c->out_cap,
                              memory_order_acq_rel);
  c->out_buf = ob;
  c->out_cap = cap;
  c->out_len = (n > 0) ? (size_t)n : 0;
  c->out_sent = 0;
  c->keep_alive = ka;
  c->tls_want_write = 1;
  c->state = LLIR_CONN_WRITING;
  c->deadline_ms = llir_monotonic_ms() + ev->write_to_ms;
}

LLIR_FN void llir_ev_update_epoll(LlirEvServer *ev, int cid) {
#ifdef __linux__
  if (!ev || ev->epfd < 0 || cid < 0 || cid >= LLIR_EV_MAX_CONNS)
    return;
  LlirEvConn *c = &ev->conns[cid];
  if (c->state == LLIR_CONN_FREE || c->sock < 0)
    return;
  struct epoll_event e;
  memset(&e, 0, sizeof(e));
  e.data.u32 = (uint32_t)cid;
  if ((c->state == LLIR_CONN_WRITING && (!c->ssl || c->tls_want_write)) ||
      (c->state == LLIR_CONN_TLS_HANDSHAKE && c->tls_want_write)) {
    e.events = EPOLLOUT | EPOLLERR | EPOLLHUP;
  } else if (c->state == LLIR_CONN_WRITING && c->ssl) {
    e.events = EPOLLIN | EPOLLERR | EPOLLHUP;
  } else if (c->state == LLIR_CONN_TLS_HANDSHAKE ||
             c->state == LLIR_CONN_READING_HEADERS ||
             c->state == LLIR_CONN_READING_BODY ||
             c->state == LLIR_CONN_KEEPALIVE) {
    e.events = EPOLLIN | EPOLLERR | EPOLLHUP;
  } else {
    e.events = EPOLLERR | EPOLLHUP;
  }
  if (c->epoll_mask == e.events)
    return;
  if (epoll_ctl(ev->epfd, EPOLL_CTL_MOD, c->sock, &e) == 0) {
    c->epoll_mask = e.events;
  }
#else
  (void)ev;
  (void)cid;
#endif
}

LLIR_FN int llir_ev_enqueue_work(LlirEvServer *ev, int cid, size_t req_len) {
  LlirEvConn *c = &ev->conns[cid];
  size_t rem = c->in_len - req_len;
  char *raw = NULL;
  size_t raw_cap = 0;
  if (rem == 0 && c->in_buf && c->in_cap > req_len) {
    raw = c->in_buf;
    raw_cap = c->in_cap;
    c->in_buf = NULL;
    c->in_cap = 0;
    raw[req_len] = '\0';
  } else {
    raw_cap = req_len + 1;
    if (!llir_ev_ingress_reserve(ev, raw_cap)) {
      atomic_fetch_add(&ev->m_503, 1);
      return 0;
    }
    raw = (char *)malloc(raw_cap);
    if (!raw) {
      llir_ev_ingress_release(ev, raw_cap);
      atomic_fetch_add(&ev->m_503, 1);
      return 0;
    }
    memcpy(raw, c->in_buf, req_len);
    raw[req_len] = '\0';
    if (rem > 0) {
      memmove(c->in_buf, c->in_buf + req_len, rem);
    }
  }
  c->in_len = rem;

  char req_id[48];
  llir_ev_extract_req_id(ev, raw, req_len, req_id);
  size_t req_id_len = strlen(req_id) + 1;

  int queued = 0;
  int qcap = (int)ev->max_queue;
#ifdef _WIN32
  EnterCriticalSection(&ev->mu);
  if (ev->work_count < qcap) {
    LlirEvWorkItem *w = &ev->work_q[ev->work_tail];
    w->conn_id = cid;
    w->gen = c->gen;
    w->sock = c->sock;
    w->raw_req = raw;
    w->req_len = req_len;
    w->raw_req_cap = raw_cap;
    w->keep_alive = (c->keep_alive && c->ka_count < 63) ? 1 : 0;
    memcpy(w->req_id, req_id, req_id_len);
    ev->work_tail = (ev->work_tail + 1) % LLIR_SERVE_QUEUE_CAP;
    ev->work_count++;
    queued = 1;
    WakeConditionVariable(&ev->cv_work);
  }
  LeaveCriticalSection(&ev->mu);
#else
  pthread_mutex_lock(&ev->mu);
  if (ev->work_count < qcap) {
    LlirEvWorkItem *w = &ev->work_q[ev->work_tail];
    w->conn_id = cid;
    w->gen = c->gen;
    w->sock = c->sock;
    w->raw_req = raw;
    w->req_len = req_len;
    w->raw_req_cap = raw_cap;
    w->keep_alive = (c->keep_alive && c->ka_count < 63) ? 1 : 0;
    memcpy(w->req_id, req_id, req_id_len);
    ev->work_tail = (ev->work_tail + 1) % LLIR_SERVE_QUEUE_CAP;
    ev->work_count++;
    queued = 1;
    pthread_cond_signal(&ev->cv_work);
  }
  pthread_mutex_unlock(&ev->mu);
#endif
  if (!queued) {
    atomic_fetch_add(&ev->m_503, 1);
    free(raw);
    llir_ev_ingress_release(ev, raw_cap);
    return 0;
  }
  c->state = LLIR_CONN_QUEUED;
  c->eoh_scan_pos = 0;
  c->hdr_bytes = 0;
  c->content_length = 0;
  llir_ev_update_epoll(ev, cid);
  return 1;
}

LLIR_FN void llir_ev_handle_write(LlirEvServer *ev, int cid);
LLIR_FN void llir_ev_log_json(const char *req_id, const LlirHttpRequest *req,
                              int status, uint64_t lat_ms, int ka);

LLIR_FN int llir_ev_try_fast_path(LlirEvServer *ev, int cid, size_t req_len,
                                  uint64_t now) {
  LlirEvConn *c = &ev->conns[cid];
  if (!ev->fast_handler || c->ssl)
    return 0;

  int metrics_enabled = ev->metrics_enabled;
  int access_log_enabled = ev->access_log_enabled;
  uint64_t t0 =
      (metrics_enabled || access_log_enabled) ? llir_monotonic_ms() : 0;

  char req_id[48];
  llir_ev_extract_req_id(ev, c->in_buf, req_len, req_id);
  int ka = (c->keep_alive && c->ka_count < 63) ? 1 : 0;

  llir_req_arena_enter();
  LlirHttpRequest *req = llir_http_parse(c->in_buf, req_len);
  LlirSB resp_sb = {0};
  g_llir_tls_resp_capture = &resp_sb;
  g_llir_tls_resp_capture_failed = 0;
  g_llir_tls_ev_req = req;
  g_llir_tls_ev_keep = ka;
  g_llir_tls_keep_alive = ka;
  snprintf(g_llir_tls_req_id, sizeof(g_llir_tls_req_id), "%s", req_id);
  g_llir_tls_req_status = 200;

  int handled = 0;
  if (metrics_enabled && req && req->valid && req->path) {
    if (strcmp(req->path, "/_health") == 0) {
      llir_sock_resp(c->sock, 200, "application/json", "{\"status\":\"ok\"}");
      handled = 1;
    } else if (strcmp(req->path, "/_metrics") == 0) {
      uint64_t reqs = atomic_load(&ev->m_requests);
      uint64_t s2 = atomic_load(&ev->m_2xx);
      uint64_t s4 = atomic_load(&ev->m_4xx);
      uint64_t s5 = atomic_load(&ev->m_5xx);
      uint64_t s503 = atomic_load(&ev->m_503);
      uint64_t tos = atomic_load(&ev->m_timeouts);
      uint64_t lsum = atomic_load(&ev->m_lat_ms_sum);
      uint64_t lmax = atomic_load(&ev->m_lat_ms_max);
      int aconns = atomic_load(&ev->m_active_conns);
      double avg = reqs > 0 ? ((double)lsum / (double)reqs) : 0.0;
      char mbuf[512];
      snprintf(mbuf, sizeof(mbuf),
               "{\"status\":\"ok\",\"active_conns\":%d,\"requests_total\":%llu,"
               "\"status_2xx\":%llu,\"status_4xx\":%llu,\"status_5xx\":%llu,"
               "\"rejected_503\":%llu,\"timeouts_total\":%llu,"
               "\"avg_latency_ms\":%.3f,\"max_latency_ms\":%llu}",
               aconns, (unsigned long long)reqs, (unsigned long long)s2,
               (unsigned long long)s4, (unsigned long long)s5,
               (unsigned long long)s503, (unsigned long long)tos, avg,
               (unsigned long long)lmax);
      llir_sock_resp(c->sock, 200, "application/json", mbuf);
      handled = 1;
    }
  }
  if (!handled) {
    handled = ev->fast_handler(c->sock);
  }

  if (!handled) {
    llir_resp_capture_free(resp_sb.data, resp_sb.cap);
    g_llir_tls_resp_capture = NULL;
    g_llir_tls_resp_capture_failed = 0;
    g_llir_tls_ev_req = NULL;
    g_llir_tls_ev_keep = 0;
    g_llir_tls_keep_alive = 0;
    g_llir_tls_req_id[0] = '\0';
    llir_req_arena_leave();
    llir_scratch_reset();
    return 0;
  }

  int final_status = g_llir_tls_req_status;
  uint64_t lat_ms =
      (metrics_enabled || access_log_enabled) ? llir_monotonic_ms() - t0 : 0;
  if (metrics_enabled) {
    atomic_fetch_add(&ev->m_requests, 1);
    if (final_status >= 200 && final_status < 300)
      atomic_fetch_add(&ev->m_2xx, 1);
    else if (final_status >= 400 && final_status < 500)
      atomic_fetch_add(&ev->m_4xx, 1);
    else if (final_status >= 500)
      atomic_fetch_add(&ev->m_5xx, 1);
    atomic_fetch_add(&ev->m_lat_ms_sum, lat_ms);
    uint64_t prev_max = atomic_load(&ev->m_lat_ms_max);
    while (lat_ms > prev_max && !atomic_compare_exchange_weak(
                                    &ev->m_lat_ms_max, &prev_max, lat_ms)) {
    }
  }
  if (access_log_enabled) {
    llir_ev_log_json(req_id, req, final_status, lat_ms, ka);
  }

  int cap_failed = g_llir_tls_resp_capture_failed;
  g_llir_tls_resp_capture = NULL;
  g_llir_tls_resp_capture_failed = 0;
  g_llir_tls_ev_req = NULL;
  g_llir_tls_ev_keep = 0;
  g_llir_tls_keep_alive = 0;
  g_llir_tls_req_id[0] = '\0';
  llir_req_arena_leave();
  llir_scratch_reset();

  size_t rem = c->in_len - req_len;
  if (rem > 0) {
    memmove(c->in_buf, c->in_buf + req_len, rem);
  }
  c->in_len = rem;
  c->eoh_scan_pos = 0;
  c->hdr_bytes = 0;
  c->content_length = 0;
  c->out_buf = resp_sb.data;
  c->out_len = resp_sb.len;
  c->out_cap = resp_sb.cap;
  c->out_sent = 0;
  c->keep_alive = cap_failed ? 0 : ka;
  c->state = LLIR_CONN_WRITING;
  c->deadline_ms = now + ev->write_to_ms;
#ifdef _WIN32
  if (!ev->iocp_mode) {
    llir_ev_handle_write(ev, cid);
  }
#else
  llir_ev_handle_write(ev, cid);
#endif
  return 1;
}

LLIR_FN void llir_ev_try_progress_inbuf(LlirEvServer *ev, int cid,
                                        uint64_t now) {
  LlirEvConn *c = &ev->conns[cid];
  if (c->state == LLIR_CONN_KEEPALIVE && c->in_len > 0) {
    c->state = LLIR_CONN_READING_HEADERS;
    c->deadline_ms = now + ev->hdr_to_ms;
  }
  if (c->state == LLIR_CONN_READING_HEADERS) {
    size_t eoh_sep = 0;
    const char *hdr_end = llir_sock_find_eoh_from(c->in_buf, c->in_len,
                                                  c->eoh_scan_pos, &eoh_sep);
    if (!hdr_end) {
      c->eoh_scan_pos = c->in_len;
      if (c->in_len >= ev->max_hdr) {
        llir_sec_log("http", "400 Bad Request: oversized headers");
        llir_ev_set_static_resp(ev, cid, 400, "Bad Request", 0);
        llir_ev_update_epoll(ev, cid);
      }
      return;
    }
    size_t hdr_bytes = (size_t)(hdr_end - c->in_buf) + eoh_sep;
    if (hdr_bytes > ev->max_hdr) {
      llir_sec_log("http", "400 Bad Request: oversized headers");
      llir_ev_set_static_resp(ev, cid, 400, "Bad Request", 0);
      llir_ev_update_epoll(ev, cid);
      return;
    }
    size_t cl = 0;
    int ka = 1;
    if (!llir_http_validate_headers(c->in_buf, hdr_end, ev->max_body, &cl,
                                    &ka)) {
      llir_ev_set_static_resp(ev, cid, 400, "Bad Request", 0);
      llir_ev_update_epoll(ev, cid);
      return;
    }
    c->hdr_bytes = hdr_bytes;
    c->content_length = cl;
    c->keep_alive = ka;
    c->state = LLIR_CONN_READING_BODY;
    c->deadline_ms = now + ev->body_to_ms;
  }
  if (c->state == LLIR_CONN_READING_BODY) {
    size_t want = c->hdr_bytes + c->content_length;
    if (c->in_len >= want) {
      if (ev->fast_handler && !c->ssl &&
          llir_ev_try_fast_path(ev, cid, want, now)) {
        return;
      }
      if (!llir_ev_enqueue_work(ev, cid, want)) {
        llir_ev_set_static_resp(ev, cid, 503, "Service Unavailable", 0);
        llir_ev_update_epoll(ev, cid);
      }
    }
  }
}

LLIR_FN void llir_ev_handle_tls_handshake(LlirEvServer *ev, int cid) {
  LlirEvConn *c = &ev->conns[cid];
  if (c->state != LLIR_CONN_TLS_HANDSHAKE || !c->ssl)
    return;
  int rc = llir_ev_ssl_accept(c->ssl);
  if (rc == 1) {
    c->tls_want_write = 0;
    c->state = LLIR_CONN_READING_HEADERS;
    c->deadline_ms = llir_monotonic_ms() + ev->hdr_to_ms;
    llir_ev_update_epoll(ev, cid);
    return;
  }
  int err = llir_ev_ssl_get_error(c->ssl, rc);
  if (err == 2 /* SSL_ERROR_WANT_READ */) {
    c->tls_want_write = 0;
    llir_ev_update_epoll(ev, cid);
  } else if (err == 3 /* SSL_ERROR_WANT_WRITE */) {
    c->tls_want_write = 1;
    llir_ev_update_epoll(ev, cid);
  } else {
    llir_ev_close_conn(ev, cid);
  }
}

LLIR_FN void llir_ev_handle_read(LlirEvServer *ev, int cid) {
  LlirEvConn *c = &ev->conns[cid];
  if (c->state == LLIR_CONN_TLS_HANDSHAKE) {
    llir_ev_handle_tls_handshake(ev, cid);
    return;
  }
  if (c->state != LLIR_CONN_READING_HEADERS &&
      c->state != LLIR_CONN_READING_BODY && c->state != LLIR_CONN_KEEPALIVE) {
    return;
  }
  uint64_t now = llir_monotonic_ms();
  size_t max_in = (c->state == LLIR_CONN_READING_BODY)
                      ? (c->hdr_bytes + c->content_length)
                      : ev->max_hdr;
  if (max_in > ev->max_hdr + ev->max_body) {
    llir_ev_close_conn(ev, cid);
    return;
  }
  for (;;) {
    if (c->in_len >= max_in)
      break;
    if (c->in_len + 4096 > c->in_cap) {
      size_t new_cap = c->in_cap ? c->in_cap * 2 : 4096;
      if (new_cap < c->in_len + 4096)
        new_cap = c->in_len + 4096;
      if (new_cap > ev->max_hdr + ev->max_body + 1) {
        new_cap = ev->max_hdr + ev->max_body + 1;
      }
      if (new_cap <= c->in_cap)
        break;
      /* A moving realloc may hold both buffers until the old one is freed. */
      size_t old_cap = c->in_cap;
      size_t reserve = new_cap;
      if (!llir_ev_ingress_reserve(ev, reserve)) {
        atomic_fetch_add(&ev->m_503, 1);
        llir_ev_set_static_resp(ev, cid, 503, "Service Unavailable", 0);
        llir_ev_update_epoll(ev, cid);
        return;
      }
      char *nb = (char *)realloc(c->in_buf, new_cap);
      if (!nb) {
        llir_ev_ingress_release(ev, reserve);
        llir_ev_close_conn(ev, cid);
        return;
      }
      llir_ev_ingress_release(ev, old_cap);
      c->in_buf = nb;
      c->in_cap = new_cap;
    }
    size_t avail = c->in_cap - c->in_len - 1;
    if (avail > 65536U)
      avail = 65536U;
    if (c->state == LLIR_CONN_READING_HEADERS && c->in_len < ev->max_hdr) {
      size_t hdr_avail = ev->max_hdr - c->in_len;
      if (avail > hdr_avail)
        avail = hdr_avail;
    }
    if (avail == 0)
      break;
    int n = c->ssl ? llir_ev_ssl_read(c->ssl, c->in_buf + c->in_len, (int)avail)
                   : (int)recv((
#ifdef _WIN32
                                   SOCKET
#else
                                   int
#endif
                                   )c->sock,
                               c->in_buf + c->in_len, (int)avail, 0);
    if (n > 0) {
      c->in_len += (size_t)n;
      c->in_buf[c->in_len] = '\0';
      if (c->state == LLIR_CONN_KEEPALIVE) {
        c->state = LLIR_CONN_READING_HEADERS;
        c->deadline_ms = now + ev->hdr_to_ms;
      }
      if (c->state == LLIR_CONN_READING_HEADERS) {
        size_t dummy = 0;
        if (llir_sock_find_eoh(c->in_buf, c->in_len, &dummy))
          break;
        if (c->in_len >= ev->max_hdr)
          break;
      } else if (c->state == LLIR_CONN_READING_BODY) {
        if (c->in_len >= c->hdr_bytes + c->content_length)
          break;
      }
    } else if (c->ssl) {
      int serr = llir_ev_ssl_get_error(c->ssl, n);
      if (serr == 2) {
        c->tls_want_write = 0;
        break;
      }
      if (serr == 3) {
        c->tls_want_write = 1;
        break;
      }
      llir_ev_close_conn(ev, cid);
      return;
    } else if (n == 0) {
      llir_ev_close_conn(ev, cid);
      return;
    } else {
      if (llir_ev_would_block())
        break;
      llir_ev_close_conn(ev, cid);
      return;
    }
  }
  llir_ev_try_progress_inbuf(ev, cid, now);
}

LLIR_FN void llir_ev_handle_write(LlirEvServer *ev, int cid) {
  LlirEvConn *c = &ev->conns[cid];
  if (c->state == LLIR_CONN_TLS_HANDSHAKE) {
    llir_ev_handle_tls_handshake(ev, cid);
    return;
  }
  if (c->state != LLIR_CONN_WRITING)
    return;
  while (c->out_sent < c->out_len) {
    size_t rem = c->out_len - c->out_sent;
    int chunk = (rem > 65536U) ? 65536 : (int)rem;
    int n = c->ssl ? llir_ev_ssl_write(c->ssl, c->out_buf + c->out_sent, chunk)
                   : (int)send((
#ifdef _WIN32
                                   SOCKET
#else
                                   int
#endif
                                   )c->sock,
                               c->out_buf + c->out_sent, chunk, 0);
    if (n > 0) {
      c->out_sent += (size_t)n;
    } else if (c->ssl) {
      int serr = llir_ev_ssl_get_error(c->ssl, n);
      if (serr == 2) {
        c->tls_want_write = 0;
        llir_ev_update_epoll(ev, cid);
        return;
      }
      if (serr == 3) {
        c->tls_want_write = 1;
        llir_ev_update_epoll(ev, cid);
        return;
      }
      llir_ev_close_conn(ev, cid);
      return;
    } else if (n < 0 && llir_ev_would_block()) {
      llir_ev_update_epoll(ev, cid);
      return;
    } else {
      llir_ev_close_conn(ev, cid);
      return;
    }
  }
  free(c->out_buf);
  if (c->out_cap)
    atomic_fetch_sub_explicit(&g_llir_resp_capture_bytes, c->out_cap,
                              memory_order_acq_rel);
  c->out_buf = NULL;
  c->out_cap = 0;
  c->out_len = 0;
  c->out_sent = 0;
  if (c->keep_alive && c->ka_count < 63 && !ev->stop) {
    c->ka_count++;
    c->state = LLIR_CONN_KEEPALIVE;
    c->eoh_scan_pos = 0;
    uint64_t now = llir_monotonic_ms();
    c->deadline_ms = now + ev->ka_to_ms;
    llir_ev_update_epoll(ev, cid);
    if (c->in_len > 0) {
      llir_ev_try_progress_inbuf(ev, cid, now);
    }
  } else {
    llir_ev_close_conn(ev, cid);
  }
}

LLIR_FN void llir_ev_handle_ready(LlirEvServer *ev, int cid, int readable,
                                  int writable) {
  if (!ev || cid < 0 || cid >= LLIR_EV_MAX_CONNS)
    return;
  LlirEvConn *c = &ev->conns[cid];
  if (readable) {
    if (c->state == LLIR_CONN_WRITING && c->ssl && !c->tls_want_write) {
      llir_ev_handle_write(ev, cid);
    } else {
      llir_ev_handle_read(ev, cid);
    }
  }
  c = &ev->conns[cid];
  if (writable &&
      ((c->state == LLIR_CONN_WRITING && (!c->ssl || c->tls_want_write)) ||
       (c->state == LLIR_CONN_TLS_HANDSHAKE && c->tls_want_write))) {
    llir_ev_handle_write(ev, cid);
  }
}

LLIR_FN void llir_ev_process_done(LlirEvServer *ev) {
  llir_ev_drain_wake(ev);
  for (;;) {
    LlirEvDoneItem d = {0};
    int has = 0;
#ifdef _WIN32
    EnterCriticalSection(&ev->mu);
    if (ev->done_count > 0) {
      d = ev->done_q[ev->done_head];
      ev->done_head = (ev->done_head + 1) % LLIR_EV_DONE_CAP;
      ev->done_count--;
      has = 1;
    }
    LeaveCriticalSection(&ev->mu);
#else
    pthread_mutex_lock(&ev->mu);
    if (ev->done_count > 0) {
      d = ev->done_q[ev->done_head];
      ev->done_head = (ev->done_head + 1) % LLIR_EV_DONE_CAP;
      ev->done_count--;
      has = 1;
    }
    pthread_mutex_unlock(&ev->mu);
#endif
    if (!has)
      break;
    if (d.conn_id >= 0 && d.conn_id < LLIR_EV_MAX_CONNS) {
      LlirEvConn *c = &ev->conns[d.conn_id];
      if (c->state == LLIR_CONN_QUEUED && c->gen == d.gen) {
        free(c->out_buf);
        if (c->out_cap)
          atomic_fetch_sub_explicit(&g_llir_resp_capture_bytes, c->out_cap,
                                    memory_order_acq_rel);
        c->out_buf = d.out_buf;
        c->out_len = d.out_len;
        c->out_cap = d.out_cap;
        c->out_sent = 0;
        c->keep_alive = d.keep_alive;
        c->tls_want_write = 1;
        c->state = LLIR_CONN_WRITING;
        c->deadline_ms = llir_monotonic_ms() + ev->write_to_ms;
        if (c->ssl)
          llir_ev_update_epoll(ev, d.conn_id);
        llir_ev_handle_write(ev, d.conn_id);
        continue;
      }
    }
    llir_resp_capture_free(d.out_buf, d.out_cap);
  }
}

LLIR_FN void llir_ev_log_json(const char *req_id, const LlirHttpRequest *req,
                              int status, uint64_t lat_ms, int ka) {
  const char *m = (req && req->method) ? req->method : "-";
  const char *p = (req && req->path) ? req->path : "/";
  fprintf(stderr, "{\"ts\":%llu,\"req_id\":\"%s\",\"method\":\"",
          (unsigned long long)llir_monotonic_ms(), req_id ? req_id : "");
  for (const char *q = m; *q; q++) {
    unsigned char ch = (unsigned char)*q;
    if (ch == '"' || ch == '\\')
      fputc('\\', stderr);
    if (ch >= 0x20)
      fputc(ch, stderr);
  }
  fprintf(stderr, "\",\"path\":\"");
  for (const char *q = p; *q; q++) {
    unsigned char ch = (unsigned char)*q;
    if (ch == '"' || ch == '\\')
      fputc('\\', stderr);
    if (ch >= 0x20)
      fputc(ch, stderr);
  }
  fprintf(stderr, "\",\"status\":%d,\"latency_ms\":%llu,\"keep_alive\":%d}\n",
          status, (unsigned long long)lat_ms, ka);
  fflush(stderr);
}

LLIR_FN void llir_ev_run_worker_item(LlirEvServer *ev,
                                     const LlirEvWorkItem *item) {
  int metrics_enabled = ev->metrics_enabled;
  int access_log_enabled = ev->access_log_enabled;
  uint64_t t0 =
      (metrics_enabled || access_log_enabled) ? llir_monotonic_ms() : 0;
  llir_req_arena_enter();
  LlirHttpRequest *req = llir_http_parse(item->raw_req, item->req_len);
  LlirHttpRequest log_req_storage = {0};
  const LlirHttpRequest *log_req = req;
  char *log_method_copy = NULL;
  char *log_path_copy = NULL;
  if (access_log_enabled && req) {
    log_req_storage = *req;
    log_req_storage.method = "-";
    log_req_storage.path = "/";
    if (req->method) {
      size_t method_len = strlen(req->method);
      log_method_copy = (char *)malloc(method_len + 1);
      if (log_method_copy) {
        memcpy(log_method_copy, req->method, method_len + 1);
        log_req_storage.method = log_method_copy;
      }
    }
    if (req->path) {
      size_t path_len = strlen(req->path);
      log_path_copy = (char *)malloc(path_len + 1);
      if (log_path_copy) {
        memcpy(log_path_copy, req->path, path_len + 1);
        log_req_storage.path = log_path_copy;
      }
    }
    log_req = &log_req_storage;
  }
  free(item->raw_req);
  llir_ev_ingress_release(ev, item->raw_req_cap);

  LlirSB resp_sb = {0};
  g_llir_tls_resp_capture = &resp_sb;
  g_llir_tls_resp_capture_failed = 0;
  g_llir_tls_ev_req = req;
  g_llir_tls_ev_keep = item->keep_alive;
  g_llir_tls_keep_alive = item->keep_alive;
  snprintf(g_llir_tls_req_id, sizeof(g_llir_tls_req_id), "%s", item->req_id);
  g_llir_tls_req_status = 200;

  int handled_builtin = 0;
  if (metrics_enabled && req && req->valid && req->path) {
    if (strcmp(req->path, "/_health") == 0) {
      llir_sock_resp(item->sock, 200, "application/json",
                     "{\"status\":\"ok\"}");
      handled_builtin = 1;
    } else if (strcmp(req->path, "/_metrics") == 0) {
      uint64_t reqs = atomic_load(&ev->m_requests);
      uint64_t s2 = atomic_load(&ev->m_2xx);
      uint64_t s4 = atomic_load(&ev->m_4xx);
      uint64_t s5 = atomic_load(&ev->m_5xx);
      uint64_t s503 = atomic_load(&ev->m_503);
      uint64_t tos = atomic_load(&ev->m_timeouts);
      uint64_t lsum = atomic_load(&ev->m_lat_ms_sum);
      uint64_t lmax = atomic_load(&ev->m_lat_ms_max);
      int aconns = atomic_load(&ev->m_active_conns);
      double avg = reqs > 0 ? ((double)lsum / (double)reqs) : 0.0;
      char mbuf[512];
      snprintf(mbuf, sizeof(mbuf),
               "{\"status\":\"ok\",\"active_conns\":%d,\"requests_total\":%llu,"
               "\"status_2xx\":%llu,\"status_4xx\":%llu,\"status_5xx\":%llu,"
               "\"rejected_503\":%llu,\"timeouts_total\":%llu,"
               "\"avg_latency_ms\":%.3f,\"max_latency_ms\":%llu}",
               aconns, (unsigned long long)reqs, (unsigned long long)s2,
               (unsigned long long)s4, (unsigned long long)s5,
               (unsigned long long)s503, (unsigned long long)tos, avg,
               (unsigned long long)lmax);
      llir_sock_resp(item->sock, 200, "application/json", mbuf);
      handled_builtin = 1;
    }
  }
  if (!handled_builtin) {
    ev->worker(item->sock);
  }

  int final_status = g_llir_tls_req_status;
  uint64_t lat_ms =
      (metrics_enabled || access_log_enabled) ? llir_monotonic_ms() - t0 : 0;
  if (metrics_enabled) {
    atomic_fetch_add(&ev->m_requests, 1);
    if (final_status >= 200 && final_status < 300)
      atomic_fetch_add(&ev->m_2xx, 1);
    else if (final_status >= 400 && final_status < 500)
      atomic_fetch_add(&ev->m_4xx, 1);
    else if (final_status >= 500)
      atomic_fetch_add(&ev->m_5xx, 1);
    atomic_fetch_add(&ev->m_lat_ms_sum, lat_ms);
    uint64_t prev_max = atomic_load(&ev->m_lat_ms_max);
    while (lat_ms > prev_max && !atomic_compare_exchange_weak(
                                    &ev->m_lat_ms_max, &prev_max, lat_ms)) {
    }
  }

  if (access_log_enabled) {
    llir_ev_log_json(item->req_id, log_req, final_status, lat_ms,
                     item->keep_alive);
  }
  free(log_method_copy);
  free(log_path_copy);

  g_llir_tls_resp_capture = NULL;
  g_llir_tls_ev_req = NULL;
  g_llir_tls_ev_keep = 0;
  g_llir_tls_req_id[0] = '\0';

  char *ob = resp_sb.data;
  size_t olen = resp_sb.len;
  size_t ocap = resp_sb.cap;
  resp_sb.data = NULL;
  resp_sb.len = 0;
  resp_sb.cap = 0;
  llir_req_arena_leave();
  llir_scratch_reset();

#ifdef _WIN32
  EnterCriticalSection(&ev->mu);
  if (ev->iocp_mode) {
    LlirEvConn *c = &ev->conns[item->conn_id];
    if (c->state == LLIR_CONN_QUEUED && c->gen == item->gen) {
      c->out_buf = ob;
      c->out_len = olen;
      c->out_sent = 0;
      c->out_cap = ocap;
      c->keep_alive = g_llir_tls_resp_capture_failed ? 0 : item->keep_alive;
      c->state = LLIR_CONN_WRITING;
      PostQueuedCompletionStatus(ev->iocp, 0, (ULONG_PTR)item->conn_id,
                                 &c->done_ov);
    } else {
      llir_resp_capture_free(ob, ocap);
    }
    LeaveCriticalSection(&ev->mu);
    return;
  }
  if (ev->done_count < LLIR_EV_DONE_CAP) {
    LlirEvDoneItem *d = &ev->done_q[ev->done_tail];
    d->conn_id = item->conn_id;
    d->gen = item->gen;
    d->out_buf = ob;
    d->out_len = olen;
    d->out_cap = ocap;
    d->keep_alive = g_llir_tls_resp_capture_failed ? 0 : item->keep_alive;
    ev->done_tail = (ev->done_tail + 1) % LLIR_EV_DONE_CAP;
    ev->done_count++;
  } else {
    llir_resp_capture_free(ob, ocap);
  }
  LeaveCriticalSection(&ev->mu);
#else
  pthread_mutex_lock(&ev->mu);
  if (ev->done_count < LLIR_EV_DONE_CAP) {
    LlirEvDoneItem *d = &ev->done_q[ev->done_tail];
    d->conn_id = item->conn_id;
    d->gen = item->gen;
    d->out_buf = ob;
    d->out_len = olen;
    d->out_cap = ocap;
    d->keep_alive = g_llir_tls_resp_capture_failed ? 0 : item->keep_alive;
    ev->done_tail = (ev->done_tail + 1) % LLIR_EV_DONE_CAP;
    ev->done_count++;
  } else {
    llir_resp_capture_free(ob, ocap);
  }
  pthread_mutex_unlock(&ev->mu);
#endif
  llir_ev_wake(ev);
}

#ifdef _WIN32
static DWORD WINAPI llir_ev_win_worker(LPVOID p) {
  LlirEvServer *ev = (LlirEvServer *)p;
  for (;;) {
    EnterCriticalSection(&ev->mu);
    while (ev->work_count == 0 && !ev->stop) {
      SleepConditionVariableCS(&ev->cv_work, &ev->mu, INFINITE);
    }
    if (ev->work_count == 0 && ev->stop) {
      LeaveCriticalSection(&ev->mu);
      break;
    }
    LlirEvWorkItem item = ev->work_q[ev->work_head];
    ev->work_head = (ev->work_head + 1) % LLIR_SERVE_QUEUE_CAP;
    ev->work_count--;
    LeaveCriticalSection(&ev->mu);
    llir_ev_run_worker_item(ev, &item);
  }
  llir_sql_close_worker_read_db();
  llir_scratch_thread_cleanup();
  return 0;
}

LLIR_FN void llir_ev_make_wake_pair(int *out_r, int *out_w) {
  *out_r = -1;
  *out_w = -1;
  SOCKET ls = socket(AF_INET, SOCK_STREAM, IPPROTO_TCP);
  if (ls == INVALID_SOCKET)
    return;
  struct sockaddr_in addr;
  memset(&addr, 0, sizeof(addr));
  addr.sin_family = AF_INET;
  addr.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
  addr.sin_port = 0;
  if (bind(ls, (struct sockaddr *)&addr, sizeof(addr)) != 0 ||
      listen(ls, 1) != 0) {
    closesocket(ls);
    return;
  }
  int alen = (int)sizeof(addr);
  getsockname(ls, (struct sockaddr *)&addr, &alen);
  SOCKET ws = socket(AF_INET, SOCK_STREAM, IPPROTO_TCP);
  if (ws == INVALID_SOCKET ||
      connect(ws, (struct sockaddr *)&addr, sizeof(addr)) != 0) {
    if (ws != INVALID_SOCKET)
      closesocket(ws);
    closesocket(ls);
    return;
  }
  SOCKET rs = accept(ls, NULL, NULL);
  closesocket(ls);
  if (rs == INVALID_SOCKET) {
    closesocket(ws);
    return;
  }
  llir_sock_set_nonblock((int)rs, 1);
  llir_sock_set_nonblock((int)ws, 1);
  *out_r = (int)rs;
  *out_w = (int)ws;
}
#else
static void *llir_ev_posix_worker(void *p) {
  LlirEvServer *ev = (LlirEvServer *)p;
  for (;;) {
    pthread_mutex_lock(&ev->mu);
    while (ev->work_count == 0 && !ev->stop) {
      pthread_cond_wait(&ev->cv_work, &ev->mu);
    }
    if (ev->work_count == 0 && ev->stop) {
      pthread_mutex_unlock(&ev->mu);
      break;
    }
    LlirEvWorkItem item = ev->work_q[ev->work_head];
    ev->work_head = (ev->work_head + 1) % LLIR_SERVE_QUEUE_CAP;
    ev->work_count--;
    pthread_mutex_unlock(&ev->mu);
    llir_ev_run_worker_item(ev, &item);
  }
  llir_sql_close_worker_read_db();
  llir_scratch_thread_cleanup();
  return NULL;
}
#endif

LLIR_FN int llir_sock_accept_nb(int sock) {
  if (sock < 0)
    return -1;
#if defined(__linux__) && defined(_GNU_SOURCE) && defined(SOCK_NONBLOCK) && defined(SOCK_CLOEXEC)
  int accepted = accept4(sock, NULL, NULL, SOCK_NONBLOCK | SOCK_CLOEXEC);
  return (accepted >= 0) ? accepted : -1;
#else
  int accepted = (int)accept((
#ifdef _WIN32
                                 SOCKET
#else
                                 int
#endif
                                 )sock,
                             NULL, NULL);
  if (accepted < 0)
    return -1;
  llir_sock_set_nonblock(accepted, 1);
  return accepted;
#endif
}

LLIR_FN void llir_ev_accept_all(LlirEvServer *ev, int listen_sock) {
  uint64_t now = llir_monotonic_ms();
  for (;;) {
    int csock = llir_sock_accept_nb(listen_sock);
    if (csock < 0)
      break;
#ifdef TCP_NODELAY
    {
      int nodelay = 1;
      setsockopt(
#ifdef _WIN32
          (SOCKET)csock,
#else
          csock,
#endif
          IPPROTO_TCP, TCP_NODELAY, (const char *)&nodelay, sizeof(nodelay));
    }
#endif
    int cid = -1;
    for (size_t i = 0; i < ev->max_conns; i++) {
      if (ev->conns[i].state == LLIR_CONN_FREE) {
        cid = (int)i;
        break;
      }
    }
    if (cid < 0) {
      llir_sock_close(csock);
      continue;
    }
    LlirEvConn *c = &ev->conns[cid];
    if (cid > ev->max_cid)
      ev->max_cid = cid;
    c->sock = csock;
    c->ssl = NULL;
    c->tls_want_write = 0;
    c->in_len = 0;
    c->eoh_scan_pos = 0;
    c->hdr_bytes = 0;
    c->content_length = 0;
    c->keep_alive = 1;
    c->ka_count = 0;
    if (ev->tls_ctx) {
      void *ssl = llir_ev_ssl_new_fd(ev->tls_ctx, csock);
      if (!ssl) {
        llir_sock_close(csock);
        c->sock = -1;
        continue;
      }
      c->ssl = ssl;
      c->state = LLIR_CONN_TLS_HANDSHAKE;
      c->deadline_ms = now + ev->tls_to_ms;
    } else {
      c->state = LLIR_CONN_READING_HEADERS;
      c->deadline_ms = now + ev->hdr_to_ms;
    }
    atomic_fetch_add(&ev->m_active_conns, 1);
#ifdef __linux__
    struct epoll_event e;
    memset(&e, 0, sizeof(e));
    e.events = EPOLLIN | EPOLLERR | EPOLLHUP;
    e.data.u32 = (uint32_t)cid;
    if (epoll_ctl(ev->epfd, EPOLL_CTL_ADD, csock, &e) != 0) {
      llir_ev_close_conn(ev, cid);
      continue;
    }
    c->epoll_mask = e.events;
#endif
    if (c->state == LLIR_CONN_TLS_HANDSHAKE) {
      llir_ev_handle_tls_handshake(ev, cid);
    } else if (c->state == LLIR_CONN_READING_HEADERS) {
      llir_ev_handle_read(ev, cid);
    }
  }
}

LLIR_FN int llir_ev_sweep_timeouts(LlirEvServer *ev, int draining) {
  if (!draining && ev->max_cid < 0)
    return 0;
  uint64_t now = llir_monotonic_ms();
  if (!draining && ev->last_sweep_ms != 0 &&
      (now - ev->last_sweep_ms) < 50ULL) {
    return ev->max_cid + 1;
  }
  ev->last_sweep_ms = now;
  int active = 0;
  int highest = -1;
  int limit = ev->max_cid;
  if (limit >= LLIR_EV_MAX_CONNS)
    limit = LLIR_EV_MAX_CONNS - 1;
  for (int i = 0; i <= limit; i++) {
    LlirEvConn *c = &ev->conns[i];
    if (c->state == LLIR_CONN_FREE)
      continue;
    if (draining &&
        (c->state == LLIR_CONN_KEEPALIVE ||
         (c->state == LLIR_CONN_READING_HEADERS && c->in_len == 0) ||
         c->state == LLIR_CONN_TLS_HANDSHAKE)) {
      llir_ev_close_conn(ev, i);
      continue;
    }
    if ((c->state == LLIR_CONN_TLS_HANDSHAKE ||
         c->state == LLIR_CONN_READING_HEADERS ||
         c->state == LLIR_CONN_READING_BODY || c->state == LLIR_CONN_WRITING ||
         c->state == LLIR_CONN_KEEPALIVE) &&
        now >= c->deadline_ms) {
      atomic_fetch_add(&ev->m_timeouts, 1);
      llir_ev_close_conn(ev, i);
      continue;
    }
    highest = i;
    active++;
  }
  ev->max_cid = highest;
  return active;
}

#ifdef _WIN32
LLIR_FN void llir_iocp_close_conn(LlirEvServer *ev, int cid) {
  if (!ev || cid < 0 || cid >= LLIR_EV_MAX_CONNS)
    return;
  EnterCriticalSection(&ev->mu);
  LlirEvConn *c = &ev->conns[cid];
  if (c->state == LLIR_CONN_FREE) {
    LeaveCriticalSection(&ev->mu);
    return;
  }
  if (atomic_load_explicit(&c->io_pending, memory_order_acquire) == 1) {
    if (c->sock >= 0)
      CancelIoEx((HANDLE)(SOCKET)c->sock, NULL);
    LeaveCriticalSection(&ev->mu);
    return;
  }
  if (c->sock >= 0) {
    shutdown((SOCKET)c->sock, SD_SEND);
    llir_sock_close(c->sock);
    c->sock = -1;
  }
  if (c->in_buf) {
    free(c->in_buf);
    c->in_buf = NULL;
    llir_ev_ingress_release(ev, c->in_cap);
    c->in_cap = 0;
    c->in_len = 0;
  }
  if (c->out_buf) {
    llir_resp_capture_free(c->out_buf, c->out_cap);
    c->out_buf = NULL;
    c->out_cap = 0;
    c->out_len = 0;
    c->out_sent = 0;
  }
  c->io_op = 0;
  atomic_store_explicit(&c->io_pending, 0, memory_order_relaxed);
  c->state = LLIR_CONN_FREE;
  c->gen++;
  atomic_fetch_sub(&ev->m_active_conns, 1);
  LeaveCriticalSection(&ev->mu);
}

LLIR_FN void llir_iocp_post_recv(LlirEvServer *ev, int cid);
LLIR_FN void llir_iocp_progress_inbuf(LlirEvServer *ev, int cid);

LLIR_FN void llir_iocp_finish_send(LlirEvServer *ev, int cid) {
  LlirEvConn *c = &ev->conns[cid];
  if (c->out_buf) {
    if (c->out_cap) {
      llir_resp_capture_free(c->out_buf, c->out_cap);
    } else {
      free(c->out_buf);
    }
    c->out_buf = NULL;
    c->out_cap = 0;
    c->out_len = 0;
    c->out_sent = 0;
  }
  if (c->keep_alive && c->ka_count < 63 && !g_llir_stop) {
    c->ka_count++;
    c->state = LLIR_CONN_KEEPALIVE;
    c->eoh_scan_pos = 0;
    c->deadline_ms = llir_monotonic_ms() + ev->ka_to_ms;
    if (c->in_len > 0) {
      llir_iocp_progress_inbuf(ev, cid);
    } else {
      llir_iocp_post_recv(ev, cid);
    }
  } else {
    llir_iocp_close_conn(ev, cid);
  }
}

LLIR_FN void llir_iocp_post_send(LlirEvServer *ev, int cid) {
  LlirEvConn *c = &ev->conns[cid];
  for (;;) {
    EnterCriticalSection(&ev->mu);
    if (atomic_load_explicit(&ev->iocp_force_cancel, memory_order_acquire)) {
      LeaveCriticalSection(&ev->mu);
      llir_iocp_close_conn(ev, cid);
      return;
    }
    if (c->out_sent >= c->out_len) {
      LeaveCriticalSection(&ev->mu);
      llir_iocp_finish_send(ev, cid);
      return;
    }
    size_t rem = c->out_len - c->out_sent;
    int chunk_i = (rem > 65536U) ? 65536 : (int)rem;
    int n = send((SOCKET)c->sock, c->out_buf + c->out_sent, chunk_i, 0);
    if (n > 0) {
      c->out_sent += (size_t)n;
      LeaveCriticalSection(&ev->mu);
      continue;
    }
    if (n == 0 || WSAGetLastError() != WSAEWOULDBLOCK) {
      LeaveCriticalSection(&ev->mu);
      llir_iocp_close_conn(ev, cid);
      return;
    }
    ULONG chunk = (rem > 65536U) ? 65536U : (ULONG)rem;
    memset(&c->ov, 0, sizeof(c->ov));
    c->io_op = 2;
    c->wbuf.buf = c->out_buf + c->out_sent;
    c->wbuf.len = chunk;
    atomic_store_explicit(&c->io_pending, 1, memory_order_release);
    DWORD sent = 0;
    int rc = WSASend((SOCKET)c->sock, &c->wbuf, 1, &sent, 0, &c->ov, NULL);
    int failed = rc == SOCKET_ERROR && WSAGetLastError() != WSA_IO_PENDING;
    if (failed) {
      atomic_store_explicit(&c->io_pending, 0, memory_order_relaxed);
    }
    LeaveCriticalSection(&ev->mu);
    if (failed) {
      llir_iocp_close_conn(ev, cid);
    }
    return;
  }
}

LLIR_FN void llir_iocp_send_static(LlirEvServer *ev, int cid, int status,
                                   const char *msg) {
  LlirEvConn *c = &ev->conns[cid];
  char buf[512];
  size_t blen = strlen(msg);
  int n = snprintf(
      buf, sizeof(buf),
      "HTTP/1.1 %d %s\r\nContent-Type: text/plain\r\nContent-Length: %zu\r\n"
      "Connection: close\r\nX-Content-Type-Options: nosniff\r\n\r\n%s",
      status, msg, blen, msg);
  if (n <= 0) {
    llir_iocp_close_conn(ev, cid);
    return;
  }
  char *ob = (char *)malloc((size_t)n);
  if (!ob) {
    llir_iocp_close_conn(ev, cid);
    return;
  }
  memcpy(ob, buf, (size_t)n);
  if (c->out_buf) {
    llir_resp_capture_free(c->out_buf, c->out_cap);
  }
  c->out_buf = ob;
  c->out_len = (size_t)n;
  c->out_sent = 0;
  c->out_cap = 0;
  c->keep_alive = 0;
  c->state = LLIR_CONN_WRITING;
  c->deadline_ms = llir_monotonic_ms() + ev->write_to_ms;
  llir_iocp_post_send(ev, cid);
}

LLIR_FN void llir_iocp_drain_available_input(SOCKET sock) {
  unsigned char discard[2048];
  size_t drained = 0;
  unsigned idle_ms = 0;
  while (drained < 65536U && idle_ms < 25U) {
    int n = recv(sock, (char *)discard, (int)sizeof(discard), 0);
    if (n > 0) {
      drained += (size_t)n;
      idle_ms = 0;
      continue;
    }
    if (n == 0)
      return;
    int err = WSAGetLastError();
    if (err == WSAEINTR)
      continue;
    if (err != WSAEWOULDBLOCK)
      return;
    Sleep(1);
    idle_ms++;
  }
}

LLIR_FN void llir_iocp_post_recv(LlirEvServer *ev, int cid) {
  LlirEvConn *c = &ev->conns[cid];
  size_t max_in = (c->state == LLIR_CONN_READING_BODY)
                      ? (c->hdr_bytes + c->content_length)
                      : ev->max_hdr;
  if (max_in > ev->max_hdr + ev->max_body) {
    llir_iocp_close_conn(ev, cid);
    return;
  }
  if (c->in_cap == 0 || (c->in_cap - c->in_len <= 512 && c->in_len < max_in)) {
    size_t new_cap = c->in_cap ? c->in_cap * 2 : 4096;
    if (new_cap < c->in_len + 4096)
      new_cap = c->in_len + 4096;
    if (new_cap > ev->max_hdr + ev->max_body + 1) {
      new_cap = ev->max_hdr + ev->max_body + 1;
    }
    if (new_cap > c->in_cap) {
      size_t old_cap = c->in_cap;
      if (!llir_ev_ingress_reserve(ev, new_cap)) {
        atomic_fetch_add(&ev->m_503, 1);
        llir_iocp_drain_available_input((SOCKET)c->sock);
        llir_iocp_send_static(ev, cid, 503, "Service Unavailable");
        return;
      }
      char *nb = (char *)realloc(c->in_buf, new_cap);
      if (!nb) {
        llir_ev_ingress_release(ev, new_cap);
        llir_iocp_close_conn(ev, cid);
        return;
      }
      c->in_buf = nb;
      c->in_cap = new_cap;
      llir_ev_ingress_release(ev, old_cap);
    }
  }
  if (c->in_cap <= c->in_len + 1) {
    llir_iocp_send_static(ev, cid, 400, "Bad Request");
    return;
  }
  size_t avail = c->in_cap - c->in_len - 1;
  if (avail > 65536U)
    avail = 65536U;
  EnterCriticalSection(&ev->mu);
  if (g_llir_stop ||
      atomic_load_explicit(&ev->iocp_force_cancel, memory_order_acquire)) {
    LeaveCriticalSection(&ev->mu);
    llir_iocp_close_conn(ev, cid);
    return;
  }
  int rn = recv((SOCKET)c->sock, c->in_buf + c->in_len, (int)avail, 0);
  if (rn > 0) {
    c->in_len += (size_t)rn;
    c->in_buf[c->in_len] = '\0';
    LeaveCriticalSection(&ev->mu);
    llir_iocp_progress_inbuf(ev, cid);
    return;
  }
  if (rn == 0 || WSAGetLastError() != WSAEWOULDBLOCK) {
    LeaveCriticalSection(&ev->mu);
    llir_iocp_close_conn(ev, cid);
    return;
  }
  memset(&c->ov, 0, sizeof(c->ov));
  c->io_op = 1;
  c->wbuf.buf = c->in_buf + c->in_len;
  c->wbuf.len = (ULONG)avail;
  atomic_store_explicit(&c->io_pending, 1, memory_order_release);
  DWORD flags = 0;
  DWORD recvd = 0;
  int rc = WSARecv((SOCKET)c->sock, &c->wbuf, 1, &recvd, &flags, &c->ov, NULL);
  int failed = rc == SOCKET_ERROR && WSAGetLastError() != WSA_IO_PENDING;
  if (failed) {
    atomic_store_explicit(&c->io_pending, 0, memory_order_relaxed);
  }
  LeaveCriticalSection(&ev->mu);
  if (failed) {
    llir_iocp_close_conn(ev, cid);
  }
}

LLIR_FN void llir_iocp_progress_inbuf(LlirEvServer *ev, int cid) {
  LlirEvConn *c = &ev->conns[cid];
  uint64_t now = llir_monotonic_ms();
  if (c->state == LLIR_CONN_KEEPALIVE && c->in_len > 0) {
    c->state = LLIR_CONN_READING_HEADERS;
    c->deadline_ms = now + ev->hdr_to_ms;
  }
  if (c->state == LLIR_CONN_READING_HEADERS) {
    size_t eoh_sep = 0;
    const char *hdr_end = llir_sock_find_eoh_from(c->in_buf, c->in_len,
                                                  c->eoh_scan_pos, &eoh_sep);
    if (!hdr_end) {
      c->eoh_scan_pos = c->in_len;
      if (c->in_len >= ev->max_hdr) {
        llir_sec_log("http", "400 Bad Request: oversized headers");
        llir_iocp_send_static(ev, cid, 400, "Bad Request");
        return;
      }
      llir_iocp_post_recv(ev, cid);
      return;
    }
    size_t hdr_bytes = (size_t)(hdr_end - c->in_buf) + eoh_sep;
    if (hdr_bytes > ev->max_hdr) {
      llir_sec_log("http", "400 Bad Request: oversized headers");
      llir_iocp_send_static(ev, cid, 400, "Bad Request");
      return;
    }
    size_t cl = 0;
    int ka = 1;
    if (!llir_http_validate_headers(c->in_buf, hdr_end, ev->max_body, &cl,
                                    &ka)) {
      llir_iocp_send_static(ev, cid, 400, "Bad Request");
      return;
    }
    c->hdr_bytes = hdr_bytes;
    c->content_length = cl;
    c->keep_alive = ka;
    c->state = LLIR_CONN_READING_BODY;
    c->deadline_ms = now + ev->body_to_ms;
  }
  if (c->state == LLIR_CONN_READING_BODY) {
    size_t want = c->hdr_bytes + c->content_length;
    if (c->in_len >= want) {
      if (ev->fast_handler && llir_ev_try_fast_path(ev, cid, want, now)) {
        llir_iocp_post_send(ev, cid);
        return;
      }
      if (!llir_ev_enqueue_work(ev, cid, want)) {
        llir_iocp_send_static(ev, cid, 503, "Service Unavailable");
      }
      return;
    }
    llir_iocp_post_recv(ev, cid);
  }
}

static DWORD WINAPI llir_iocp_worker_thread(LPVOID p) {
  LlirEvServer *ev = (LlirEvServer *)p;
  for (;;) {
    DWORD bytes = 0;
    ULONG_PTR key = 0;
    LPOVERLAPPED ov = NULL;
    BOOL ok = GetQueuedCompletionStatus(ev->iocp, &bytes, &key, &ov, INFINITE);
    if (key == (ULONG_PTR)0xFFFFFFFFU && ov == NULL) {
      break;
    }
    int cid = (int)key;
    if (cid < 0 || cid >= LLIR_EV_MAX_CONNS)
      continue;
    LlirEvConn *c = &ev->conns[cid];
    if (ov == &c->done_ov) {
      if (atomic_load_explicit(&ev->iocp_force_cancel, memory_order_acquire)) {
        llir_iocp_close_conn(ev, cid);
        continue;
      }
      c->deadline_ms = llir_monotonic_ms() + ev->write_to_ms;
      llir_iocp_post_send(ev, cid);
      continue;
    }
    atomic_store_explicit(&c->io_pending, 0, memory_order_relaxed);
    int io_op = atomic_load_explicit(&c->io_op, memory_order_relaxed);
    if (atomic_load_explicit(&ev->iocp_force_cancel, memory_order_acquire) ||
        (g_llir_stop && io_op == 1)) {
      llir_iocp_close_conn(ev, cid);
      continue;
    }
    if (!ok || bytes == 0) {
      llir_iocp_close_conn(ev, cid);
      continue;
    }
    if (io_op == 1) {
      c->in_len += (size_t)bytes;
      if (c->in_len < c->in_cap)
        c->in_buf[c->in_len] = '\0';
      llir_iocp_progress_inbuf(ev, cid);
    } else if (io_op == 2) {
      c->out_sent += (size_t)bytes;
      if (c->out_sent < c->out_len) {
        llir_iocp_post_send(ev, cid);
        continue;
      }
      llir_iocp_finish_send(ev, cid);
    }
  }
  llir_sql_close_worker_read_db();
  llir_scratch_thread_cleanup();
  return 0;
}

LLIR_FN void llir_iocp_accept_all(LlirEvServer *ev, int listen_sock) {
  uint64_t now = llir_monotonic_ms();
  for (;;) {
    int csock = llir_sock_accept(listen_sock);
    if (csock < 0)
      break;
    llir_sock_set_nonblock(csock, 1);
    {
      int nodelay = 1;
      setsockopt((SOCKET)csock, IPPROTO_TCP, TCP_NODELAY,
                 (const char *)&nodelay, sizeof(nodelay));
    }
    EnterCriticalSection(&ev->mu);
    int cid = -1;
    for (size_t i = 0; i < ev->max_conns; i++) {
      if (ev->conns[i].state == LLIR_CONN_FREE) {
        cid = (int)i;
        break;
      }
    }
    if (cid < 0) {
      LeaveCriticalSection(&ev->mu);
      llir_sock_close(csock);
      continue;
    }
    LlirEvConn *c = &ev->conns[cid];
    if (cid > ev->max_cid)
      ev->max_cid = cid;
    c->sock = csock;
    c->ssl = NULL;
    c->tls_want_write = 0;
    c->in_len = 0;
    c->eoh_scan_pos = 0;
    c->hdr_bytes = 0;
    c->content_length = 0;
    c->keep_alive = 1;
    c->ka_count = 0;
    c->out_buf = NULL;
    c->out_len = 0;
    c->out_sent = 0;
    c->out_cap = 0;
    c->io_op = 0;
    atomic_store_explicit(&c->io_pending, 0, memory_order_relaxed);
    c->state = LLIR_CONN_READING_HEADERS;
    c->deadline_ms = now + ev->hdr_to_ms;
    c->gen++;
    atomic_fetch_add(&ev->m_active_conns, 1);
    LeaveCriticalSection(&ev->mu);

    if (!CreateIoCompletionPort((HANDLE)(SOCKET)csock, ev->iocp, (ULONG_PTR)cid,
                                0)) {
      llir_iocp_close_conn(ev, cid);
      continue;
    }
    llir_iocp_post_recv(ev, cid);
  }
}

LLIR_FN int llir_iocp_sweep_timeouts(LlirEvServer *ev, int draining) {
  uint64_t now = llir_monotonic_ms();
  if (!draining && ev->last_sweep_ms != 0 &&
      (now - ev->last_sweep_ms) < 50ULL) {
    return ev->max_cid + 1;
  }
  ev->last_sweep_ms = now;
  int active = atomic_load(&ev->m_active_conns);
  EnterCriticalSection(&ev->mu);
  int limit = ev->max_cid;
  if (limit >= LLIR_EV_MAX_CONNS)
    limit = LLIR_EV_MAX_CONNS - 1;
  for (int i = 0; i <= limit; i++) {
    LlirEvConn *c = &ev->conns[i];
    if (atomic_load_explicit(&c->io_pending, memory_order_acquire) == 1 &&
        c->sock >= 0) {
      int io_op = atomic_load_explicit(&c->io_op, memory_order_relaxed);
      int force_cancel =
          atomic_load_explicit(&ev->iocp_force_cancel, memory_order_acquire);
      if ((draining && (force_cancel || io_op == 1)) || now >= c->deadline_ms) {
        if (!draining)
          atomic_fetch_add(&ev->m_timeouts, 1);
        CancelIoEx((HANDLE)(SOCKET)c->sock, NULL);
      }
    }
  }
  LeaveCriticalSection(&ev->mu);
  return active;
}

LLIR_FN size_t llir_iocp_pending_io_count(LlirEvServer *ev) {
  size_t pending = 0;
  for (size_t i = 0; i < ev->max_conns; i++) {
    if (atomic_load_explicit(&ev->conns[i].io_pending, memory_order_acquire) ==
        1) {
      pending++;
    }
  }
  return pending;
}

LLIR_FN void llir_win_iocp_serve_run(LlirEvServer *ev, int listen_sock) {
  ev->iocp = CreateIoCompletionPort(INVALID_HANDLE_VALUE, NULL, 0, 0);
  if (!ev->iocp) {
    llir_sock_close(listen_sock);
    return;
  }
  ev->iocp_mode = 1;

  SYSTEM_INFO si;
  GetSystemInfo(&si);
  int n_iocp = (int)si.dwNumberOfProcessors;
  if (n_iocp < 2)
    n_iocp = 2;
  if (n_iocp > 8)
    n_iocp = 8;
  HANDLE iocp_threads[8];
  int iocp_spawned = 0;
  for (int i = 0; i < n_iocp; i++) {
    HANDLE h = CreateThread(NULL, 0, llir_iocp_worker_thread, ev, 0, NULL);
    if (h)
      iocp_threads[iocp_spawned++] = h;
  }
  if (iocp_spawned == 0) {
    ev->iocp_mode = 0;
    CloseHandle(ev->iocp);
    ev->iocp = NULL;
    llir_sock_close(listen_sock);
    return;
  }

  int listener_open = 1;
  uint64_t drain_end = 0;
  for (;;) {
    int draining = g_llir_stop ? 1 : 0;
    if (draining) {
      if (drain_end == 0) {
        if (listener_open) {
          llir_sock_close(listen_sock);
          listener_open = 0;
        }
        drain_end = llir_monotonic_ms() + 2000ULL;
      }
      llir_iocp_sweep_timeouts(ev, 1);
      if (llir_monotonic_ms() >= drain_end) {
        EnterCriticalSection(&ev->mu);
        atomic_store_explicit(&ev->iocp_force_cancel, 1, memory_order_release);
        LeaveCriticalSection(&ev->mu);
        llir_iocp_sweep_timeouts(ev, 1);
        while (llir_iocp_pending_io_count(ev) != 0)
          Sleep(1);
        break;
      }
      if (atomic_load(&ev->m_active_conns) == 0 &&
          llir_iocp_pending_io_count(ev) == 0) {
        break;
      }
      Sleep(10);
      continue;
    }
    llir_iocp_sweep_timeouts(ev, 0);
    struct pollfd lpfd;
    lpfd.fd = (SOCKET)listen_sock;
    lpfd.events = POLLRDNORM;
    lpfd.revents = 0;
    int pr = WSAPoll(&lpfd, 1, 50);
    if (pr > 0 && (lpfd.revents & POLLRDNORM)) {
      llir_iocp_accept_all(ev, listen_sock);
    }
  }

  for (int i = 0; i < iocp_spawned; i++) {
    PostQueuedCompletionStatus(ev->iocp, 0, (ULONG_PTR)0xFFFFFFFFU, NULL);
  }
  if (iocp_spawned > 0) {
    WaitForMultipleObjects((DWORD)iocp_spawned, iocp_threads, TRUE, INFINITE);
    for (int i = 0; i < iocp_spawned; i++)
      CloseHandle(iocp_threads[i]);
  }
  /* Keep the completion port and connection storage alive while blocking
   * workers drain. */
  if (listener_open)
    llir_sock_close(listen_sock);
}
#endif

LLIR_FN void llir_sock_serve_run_ev_ex(int listen_sock, LlirServeWorker worker,
                                       void *tls_ctx) {
  if (listen_sock < 0 || !worker)
    return;
  llir_install_sig_handlers();
  g_llir_stop = 0;

  LlirEvServer *ev = (LlirEvServer *)calloc(1, sizeof(LlirEvServer));
  if (!ev)
    return;
  for (int i = 0; i < LLIR_EV_MAX_CONNS; i++) {
    ev->conns[i].sock = -1;
#ifdef _WIN32
    atomic_init(&ev->conns[i].state, LLIR_CONN_FREE);
    atomic_init(&ev->conns[i].deadline_ms, 0);
    atomic_init(&ev->conns[i].io_op, 0);
    atomic_init(&ev->conns[i].io_pending, 0);
#endif
  }
  ev->worker = worker;
  const char *fpe = getenv("LLIR_EV_FAST_PATH");
  ev->fast_handler =
      (!tls_ctx && !(fpe && fpe[0] == '0')) ? g_llir_tls_fast_handler : NULL;
  const char *me = getenv("LLIR_METRICS");
  ev->metrics_enabled = (me && me[0] == '1') ? 1 : 0;
  const char *ae = getenv("LLIR_ACCESS_LOG");
  ev->access_log_enabled = (ae && ae[0] == '1') ? 1 : 0;
  ev->tls_ctx = tls_ctx;
  ev->max_cid = -1;
  ev->last_sweep_ms = 0;
  ev->wake_r = -1;
  ev->wake_w = -1;
  ev->max_conns =
      llir_ev_limit("LLIR_MAX_CONNS", LLIR_EV_MAX_CONNS, 1, LLIR_EV_MAX_CONNS);
  ev->max_queue = llir_ev_limit("LLIR_QUEUE_CAP", LLIR_SERVE_QUEUE_CAP, 1,
                                LLIR_SERVE_QUEUE_CAP);
  ev->max_hdr = llir_ev_limit("LLIR_MAX_HDR", LLIR_EV_MAX_HDR, 1024U, 65536U);
  ev->max_body =
      llir_ev_limit("LLIR_MAX_BODY", LLIR_EV_MAX_BODY, 1024U, 16777216U);
  ev->max_ingress = llir_ev_limit("LLIR_INGRESS_BUFFER_MAX",
                                  64U * 1024U * 1024U, 4096U, 1073741824U);
  atomic_init(&ev->ingress_bytes, 0);
  ev->tls_to_ms = llir_ev_timeout_ms("LLIR_TLS_HANDSHAKE_TIMEOUT_MS", 5000ULL);
  ev->hdr_to_ms = llir_ev_timeout_ms("LLIR_HEADER_TIMEOUT_MS", 5000ULL);
  ev->body_to_ms = llir_ev_timeout_ms("LLIR_BODY_TIMEOUT_MS", 15000ULL);
  ev->ka_to_ms = llir_ev_timeout_ms("LLIR_KEEPALIVE_TIMEOUT_MS", 10000ULL);
  ev->write_to_ms = llir_ev_timeout_ms("LLIR_WRITE_TIMEOUT_MS", 15000ULL);

  llir_sock_set_nonblock(listen_sock, 1);

#ifdef _WIN32
  InitializeCriticalSection(&ev->mu);
  InitializeConditionVariable(&ev->cv_work);
  atomic_init(&ev->iocp_force_cancel, 0);
  const char *iocp_env = getenv("LLIR_WIN_IOCP");
  int use_iocp = (!tls_ctx && !(iocp_env && iocp_env[0] == '0')) ? 1 : 0;
  if (!use_iocp) {
    llir_ev_make_wake_pair(&ev->wake_r, &ev->wake_w);
  }
  HANDLE threads[LLIR_SERVE_MAX_THREADS];
  int spawned = 0;
  int worker_limit = llir_serve_worker_count();
  for (int i = 0; i < worker_limit; i++) {
    HANDLE h = CreateThread(NULL, 0, llir_ev_win_worker, ev, 0, NULL);
    if (h)
      threads[spawned++] = h;
  }
  if (use_iocp) {
    llir_win_iocp_serve_run(ev, listen_sock);
    EnterCriticalSection(&ev->mu);
    ev->stop = 1;
    WakeAllConditionVariable(&ev->cv_work);
    LeaveCriticalSection(&ev->mu);
    for (int i = 0; i < spawned; i++) {
      WaitForSingleObject(threads[i], INFINITE);
      CloseHandle(threads[i]);
    }
    for (int i = 0; i < LLIR_EV_MAX_CONNS; i++) {
      if (ev->conns[i].state != LLIR_CONN_FREE)
        llir_iocp_close_conn(ev, i);
    }
    if (ev->iocp) {
      CloseHandle(ev->iocp);
      ev->iocp = NULL;
    }
    ev->iocp_mode = 0;
    DeleteCriticalSection(&ev->mu);
    free(ev);
    return;
  }
#else
  pthread_mutex_init(&ev->mu, NULL);
  pthread_cond_init(&ev->cv_work, NULL);
  int wp[2] = {-1, -1};
  if (pipe(wp) == 0) {
    llir_sock_set_nonblock(wp[0], 1);
    llir_sock_set_nonblock(wp[1], 1);
    ev->wake_r = wp[0];
    ev->wake_w = wp[1];
  }
  pthread_t threads[LLIR_SERVE_MAX_THREADS];
  int spawned = 0;
  int worker_limit = llir_serve_worker_count();
  for (int i = 0; i < worker_limit; i++) {
    if (pthread_create(&threads[spawned], NULL, llir_ev_posix_worker, ev) ==
        0) {
      spawned++;
    }
  }
#endif

  int listener_open = 1;
#ifdef __linux__
  ev->epfd = epoll_create1(EPOLL_CLOEXEC);
  if (ev->epfd >= 0) {
    struct epoll_event le = {0};
    le.events = EPOLLIN;
    le.data.u32 = 0xFFFFFFFEU;
    epoll_ctl(ev->epfd, EPOLL_CTL_ADD, listen_sock, &le);
    if (ev->wake_r >= 0) {
      struct epoll_event we = {0};
      we.events = EPOLLIN;
      we.data.u32 = 0xFFFFFFFFU;
      epoll_ctl(ev->epfd, EPOLL_CTL_ADD, ev->wake_r, &we);
    }
  }
  struct epoll_event events[128];
  uint64_t drain_end = 0;
  for (;;) {
    int draining = g_llir_stop ? 1 : 0;
    if (draining) {
      if (drain_end == 0) {
        if (ev->epfd >= 0)
          epoll_ctl(ev->epfd, EPOLL_CTL_DEL, listen_sock, NULL);
        if (listener_open) {
          llir_sock_close(listen_sock);
          listener_open = 0;
        }
        drain_end = llir_monotonic_ms() + 2000ULL;
      }
      if (llir_ev_sweep_timeouts(ev, 1) == 0 ||
          llir_monotonic_ms() >= drain_end)
        break;
    } else {
      llir_ev_sweep_timeouts(ev, 0);
    }
    if (ev->epfd < 0)
      break;
    int nfds = epoll_wait(ev->epfd, events, 128, 100);
    for (int i = 0; i < nfds; i++) {
      uint32_t tag = events[i].data.u32;
      uint32_t evf = events[i].events;
      if (tag == 0xFFFFFFFEU) {
        if (!draining)
          llir_ev_accept_all(ev, listen_sock);
      } else if (tag == 0xFFFFFFFFU) {
        llir_ev_process_done(ev);
      } else if (tag < LLIR_EV_MAX_CONNS) {
        int cid = (int)tag;
        if ((evf & (EPOLLIN | EPOLLOUT)) != 0) {
          llir_ev_handle_ready(ev, cid, (evf & EPOLLIN) != 0,
                               (evf & EPOLLOUT) != 0);
        } else if (evf & (EPOLLERR | EPOLLHUP)) {
          llir_ev_close_conn(ev, cid);
        }
      }
    }
    llir_ev_process_done(ev);
  }
  if (ev->epfd >= 0)
    close(ev->epfd);
#else
  struct pollfd pfds[LLIR_EV_MAX_CONNS + 2];
  int pfd_cids[LLIR_EV_MAX_CONNS + 2];
  uint64_t drain_end = 0;
  for (;;) {
    int draining = g_llir_stop ? 1 : 0;
    if (draining) {
      if (drain_end == 0) {
        if (listener_open) {
          llir_sock_close(listen_sock);
          listener_open = 0;
        }
        drain_end = llir_monotonic_ms() + 2000ULL;
      }
      if (llir_ev_sweep_timeouts(ev, 1) == 0 ||
          llir_monotonic_ms() >= drain_end)
        break;
    } else {
      llir_ev_sweep_timeouts(ev, 0);
    }
    int nfds = 0;
    if (!draining) {
#ifdef _WIN32
      pfds[nfds].fd = (SOCKET)listen_sock;
      pfds[nfds].events = POLLRDNORM;
#else
      pfds[nfds].fd = listen_sock;
      pfds[nfds].events = POLLIN;
#endif
      pfds[nfds].revents = 0;
      pfd_cids[nfds++] = -2;
    }
    if (ev->wake_r >= 0) {
#ifdef _WIN32
      pfds[nfds].fd = (SOCKET)ev->wake_r;
      pfds[nfds].events = POLLRDNORM;
#else
      pfds[nfds].fd = ev->wake_r;
      pfds[nfds].events = POLLIN;
#endif
      pfds[nfds].revents = 0;
      pfd_cids[nfds++] = -3;
    }
    int scan_limit = ev->max_cid;
    if (scan_limit >= LLIR_EV_MAX_CONNS)
      scan_limit = LLIR_EV_MAX_CONNS - 1;
    for (int i = 0; i <= scan_limit; i++) {
      LlirEvConn *c = &ev->conns[i];
      if (c->state == LLIR_CONN_FREE || c->sock < 0)
        continue;
      short evs = 0;
      if ((c->state == LLIR_CONN_WRITING && (!c->ssl || c->tls_want_write)) ||
          (c->state == LLIR_CONN_TLS_HANDSHAKE && c->tls_want_write)) {
        evs =
#ifdef _WIN32
            POLLWRNORM;
#else
            POLLOUT;
#endif
      } else if ((c->state == LLIR_CONN_WRITING && c->ssl) ||
                 c->state == LLIR_CONN_TLS_HANDSHAKE ||
                 c->state == LLIR_CONN_READING_HEADERS ||
                 c->state == LLIR_CONN_READING_BODY ||
                 c->state == LLIR_CONN_KEEPALIVE) {
        evs =
#ifdef _WIN32
            POLLRDNORM;
#else
            POLLIN;
#endif
      } else {
        continue;
      }
#ifdef _WIN32
      pfds[nfds].fd = (SOCKET)c->sock;
#else
      pfds[nfds].fd = c->sock;
#endif
      pfds[nfds].events = evs;
      pfds[nfds].revents = 0;
      pfd_cids[nfds++] = i;
    }
    int pr =
#ifdef _WIN32
        WSAPoll(pfds, (ULONG)nfds, 100);
#else
        poll(pfds, (nfds_t)nfds, 100);
#endif
    if (pr > 0) {
      for (int i = 0; i < nfds; i++) {
        short rev = pfds[i].revents;
        if (!rev)
          continue;
        int cid = pfd_cids[i];
        if (cid == -2) {
          llir_ev_accept_all(ev, listen_sock);
        } else if (cid == -3) {
          llir_ev_process_done(ev);
        } else if (cid >= 0) {
          if (rev & (POLLERR | POLLHUP | POLLNVAL)) {
            if (rev & (
#ifdef _WIN32
                          POLLRDNORM
#else
                          POLLIN
#endif
                          )) {
              llir_ev_handle_ready(ev, cid, 1, 0);
            } else {
              llir_ev_close_conn(ev, cid);
            }
          } else {
            llir_ev_handle_ready(ev, cid,
                                 (rev & (
#ifdef _WIN32
                                            POLLRDNORM
#else
                                            POLLIN
#endif
                                            )) != 0,
                                 (rev & (
#ifdef _WIN32
                                            POLLWRNORM
#else
                                            POLLOUT
#endif
                                            )) != 0);
          }
        }
      }
    }
    llir_ev_process_done(ev);
  }
#endif

#ifdef _WIN32
  EnterCriticalSection(&ev->mu);
  ev->stop = 1;
  WakeAllConditionVariable(&ev->cv_work);
  LeaveCriticalSection(&ev->mu);
  if (spawned > 0) {
    DWORD wait_rc = WaitForMultipleObjects((DWORD)spawned, threads, TRUE, 3000);
    if (wait_rc != WAIT_OBJECT_0) {
      /* Keep ev and its synchronization state alive until every worker exits.
       */
      for (int i = 0; i < spawned; i++) {
        DWORD thread_rc;
        do {
          thread_rc = WaitForSingleObject(threads[i], 1000);
        } while (thread_rc != WAIT_OBJECT_0);
      }
    }
    for (int i = 0; i < spawned; i++)
      CloseHandle(threads[i]);
  }
  DeleteCriticalSection(&ev->mu);
  if (ev->wake_r >= 0)
    llir_sock_close(ev->wake_r);
  if (ev->wake_w >= 0)
    llir_sock_close(ev->wake_w);
#else
  pthread_mutex_lock(&ev->mu);
  ev->stop = 1;
  pthread_cond_broadcast(&ev->cv_work);
  pthread_mutex_unlock(&ev->mu);
  for (int i = 0; i < spawned; i++)
    pthread_join(threads[i], NULL);
  pthread_mutex_destroy(&ev->mu);
  pthread_cond_destroy(&ev->cv_work);
  if (ev->wake_r >= 0)
    close(ev->wake_r);
  if (ev->wake_w >= 0)
    close(ev->wake_w);
#endif
  for (int i = 0; i < LLIR_EV_MAX_CONNS; i++)
    llir_ev_close_conn(ev, i);
  while (ev->work_count > 0) {
    free(ev->work_q[ev->work_head].raw_req);
    llir_ev_ingress_release(ev, ev->work_q[ev->work_head].raw_req_cap);
    ev->work_head = (ev->work_head + 1) % LLIR_SERVE_QUEUE_CAP;
    ev->work_count--;
  }
  while (ev->done_count > 0) {
    llir_resp_capture_free(ev->done_q[ev->done_head].out_buf,
                           ev->done_q[ev->done_head].out_cap);
    ev->done_head = (ev->done_head + 1) % LLIR_EV_DONE_CAP;
    ev->done_count--;
  }
  free(ev);
  if (listener_open)
    llir_sock_close(listen_sock);
}

LLIR_FN void llir_sock_serve_run_ev(int listen_sock, LlirServeWorker worker) {
  llir_sock_serve_run_ev_ex(listen_sock, worker, NULL);
}

LLIR_FN void llir_sock_serve_run_tls(int listen_sock, LlirServeWorker worker,
                                     void *tls_ctx) {
  const char *leg = getenv("LLIR_LEGACY_SERVE");
  if (leg && leg[0] == '1') {
    llir_sock_serve_run_legacy(listen_sock, worker);
    return;
  }
  llir_sock_serve_run_ev_ex(listen_sock, worker, tls_ctx);
}

LLIR_FN void llir_sock_serve_run(int listen_sock, LlirServeWorker worker) {
  const char *leg = getenv("LLIR_LEGACY_SERVE");
  if (leg && leg[0] == '1') {
    llir_sock_serve_run_legacy(listen_sock, worker);
    return;
  }
  llir_sock_serve_run_ev(listen_sock, worker);
}
#endif /* LLIR_OS_RUNTIME */
