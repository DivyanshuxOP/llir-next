#!/usr/bin/env python3
"""Rehearse CA and server certificate rotation on a private loopback Nginx."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import signal
import socket
import ssl
import subprocess
import tempfile
import time


def run(*args):
    result = subprocess.run(args, stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=30)
    if result.returncode:
        raise RuntimeError(f"{Path(args[0]).name} command failed (exit {result.returncode})")
    return result.stdout


def certificates(root, generation):
    directory = root / generation
    directory.mkdir(mode=0o700)
    ca, ca_key = directory / "ca.pem", directory / "ca.key"
    cert, key = directory / "server.pem", directory / "server.key"
    run("openssl", "req", "-x509", "-newkey", "rsa:2048", "-nodes",
        "-keyout", str(ca_key), "-out", str(ca), "-days", "2",
        "-subj", f"/CN=LLIR rehearsal CA {generation}",
        "-addext", "basicConstraints=critical,CA:TRUE")
    csr = directory / "server.csr"
    run("openssl", "req", "-new", "-newkey", "rsa:2048", "-nodes",
        "-keyout", str(key), "-out", str(csr), "-subj", "/CN=rotation.test")
    ext = directory / "extensions.cnf"
    ext.write_text("subjectAltName=DNS:rotation.test\nextendedKeyUsage=serverAuth\n"
                   "basicConstraints=critical,CA:FALSE\n", encoding="ascii")
    run("openssl", "x509", "-req", "-in", str(csr), "-CA", str(ca),
        "-CAkey", str(ca_key), "-CAcreateserial", "-out", str(cert),
        "-days", "2", "-extfile", str(ext))
    return directory


def request(port, ca, hostname="rotation.test"):
    context = ssl.create_default_context(cafile=str(ca))
    with socket.create_connection(("127.0.0.1", port), timeout=2) as raw:
        with context.wrap_socket(raw, server_hostname=hostname) as tls:
            fingerprint = hashlib.sha256(tls.getpeercert(binary_form=True)).hexdigest()
            tls.sendall(b"GET / HTTP/1.1\r\nHost: rotation.test\r\nConnection: close\r\n\r\n")
            response = bytearray()
            while len(response) < 8192:
                block = tls.recv(4096)
                if not block:
                    break
                response.extend(block)
            if not response.startswith(b"HTTP/1.1 200") or not response.endswith(b"rotation-ok"):
                raise RuntimeError("unexpected local HTTPS response")
            return fingerprint


def fingerprint(cert):
    der = ssl.PEM_cert_to_DER_cert(cert.read_text(encoding="ascii"))
    return hashlib.sha256(der).hexdigest()


def wait_for(port, ca, expected, process):
    deadline = time.monotonic() + 12
    while time.monotonic() < deadline:
        if process.poll() is not None:
            raise RuntimeError("private Nginx exited")
        try:
            if request(port, ca) == expected:
                return
        except (OSError, ssl.SSLError):
            pass
        time.sleep(0.1)
    raise RuntimeError("private Nginx did not serve expected certificate")


def expect_rejected(port, ca, hostname):
    try:
        request(port, ca, hostname)
    except ssl.SSLCertVerificationError as exc:
        return exc.verify_code
    raise RuntimeError("certificate verification unexpectedly succeeded")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--nginx", default="nginx", help="Private Nginx executable")
    args = parser.parse_args()
    if os.name != "posix":
        parser.error("run on Linux or WSL")
    with tempfile.TemporaryDirectory(prefix="llir-rotation-") as tmp:
        root = Path(tmp)
        old = certificates(root, "old")
        new = certificates(root, "new")
        current = root / "current"
        current.symlink_to(old, target_is_directory=True)
        with socket.socket() as sock:
            sock.bind(("127.0.0.1", 0))
            port = sock.getsockname()[1]
        config = root / "nginx.conf"
        config.write_text(f"""
daemon off;
master_process on;
worker_processes 1;
pid {root}/nginx.pid;
error_log {root}/error.log warn;
events {{ worker_connections 64; }}
http {{
    access_log off;
    client_body_temp_path {root}/client;
    proxy_temp_path {root}/proxy;
    fastcgi_temp_path {root}/fastcgi;
    uwsgi_temp_path {root}/uwsgi;
    scgi_temp_path {root}/scgi;
    server {{
        listen 127.0.0.1:{port} ssl;
        server_name rotation.test;
        ssl_certificate {current}/server.pem;
        ssl_certificate_key {current}/server.key;
        ssl_session_cache off;
        location / {{ return 200 'rotation-ok'; }}
    }}
}}
""", encoding="ascii")
        command = [args.nginx, "-p", str(root) + "/", "-c", str(config)]
        run(*command, "-t")
        process = subprocess.Popen(command, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        try:
            old_fp, new_fp = fingerprint(old / "server.pem"), fingerprint(new / "server.pem")
            if old_fp == new_fp:
                raise RuntimeError("certificate generations are identical")
            wait_for(port, old / "ca.pem", old_fp, process)
            old_hostname_error = expect_rejected(port, old / "ca.pem", "wrong.test")
            replacement = root / "next"
            replacement.symlink_to(new, target_is_directory=True)
            replacement.replace(current)
            process.send_signal(signal.SIGHUP)
            wait_for(port, new / "ca.pem", new_fp, process)
            old_trust_error = expect_rejected(port, old / "ca.pem", "rotation.test")
            new_hostname_error = expect_rejected(port, new / "ca.pem", "wrong.test")
            if old_hostname_error != 62 or new_hostname_error != 62 or old_trust_error == 62:
                raise RuntimeError("unexpected certificate verification failure reason")
            report = {"mode": "local-net06-rotation", "loopback_only": True,
                      "initial_trust_and_hostname": "pass", "rotation_and_new_trust": "pass",
                      "old_ca_rejected": True, "wrong_hostname_rejected_before_and_after": True,
                      "old_and_new_fingerprints_distinct": True,
                      "verification_codes": {"old_ca": old_trust_error, "hostname": new_hostname_error}}
        finally:
            if process.poll() is None:
                process.terminate()
                try:
                    process.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    process.kill()
                    process.wait()
        print(json.dumps(report, indent=2))


if __name__ == "__main__":
    main()
