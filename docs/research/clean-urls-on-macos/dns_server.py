#!/usr/bin/env python3
"""Throwaway DNS server for the clean-URL research (issue #33). Not part of Dailies.

Answers, over UDP on 127.0.0.1:<port>, every name under `localhost.`:
  A     -> 127.0.0.1
  AAAA  -> ::1 with --aaaa, otherwise NOERROR with no records (NODATA)
  other -> NOERROR with no records
Names outside `localhost.` get REFUSED. Each query is logged to stderr, so a test can see
whether macOS sent it here at all.

    dns_server.py [--port 15353] [--aaaa] [--ttl 0]
"""
import argparse
import socket
import struct
import sys

TYPE_A, TYPE_AAAA = 1, 28
RCODE_REFUSED = 5


def parse_question(packet: bytes) -> tuple[str, int, int, int]:
    """Returns (name, qtype, qclass, end offset) of the first question."""
    labels, offset = [], 12
    while (length := packet[offset]) != 0:
        if length & 0xC0:
            raise ValueError("compressed name in question")
        labels.append(packet[offset + 1 : offset + 1 + length].decode("ascii", "replace"))
        offset += 1 + length
    qtype, qclass = struct.unpack("!HH", packet[offset + 1 : offset + 5])
    return ".".join(labels).lower(), qtype, qclass, offset + 5


def answer(packet: bytes, aaaa: bool, ttl: int) -> tuple[bytes, str]:
    query_id, flags = struct.unpack("!HH", packet[:4])
    name, qtype, qclass, end = parse_question(packet)
    question = packet[12:end]
    rd = flags & 0x0100
    records = []
    rcode = 0
    if name == "localhost" or name.endswith(".localhost"):
        if qtype == TYPE_A:
            records.append((TYPE_A, socket.inet_pton(socket.AF_INET, "127.0.0.1")))
        elif qtype == TYPE_AAAA and aaaa:
            records.append((TYPE_AAAA, socket.inet_pton(socket.AF_INET6, "::1")))
    else:
        rcode = RCODE_REFUSED
    # QR, AA, RD copied, RA.
    header = struct.pack("!HHHHHH", query_id, 0x8400 | rd | 0x0080 | rcode, 1, len(records), 0, 0)
    body = b"".join(
        struct.pack("!HHHIH", 0xC00C, rtype, qclass, ttl, len(rdata)) + rdata
        for rtype, rdata in records
    )
    kind = {TYPE_A: "A", TYPE_AAAA: "AAAA"}.get(qtype, str(qtype))
    return header + question + body, f"{kind} {name} -> rcode {rcode}, {len(records)} record(s)"


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--port", type=int, default=15353)
    parser.add_argument("--aaaa", action="store_true", help="answer AAAA with ::1")
    parser.add_argument("--ttl", type=int, default=0)
    args = parser.parse_args()

    sock = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
    sock.bind(("127.0.0.1", args.port))
    print(f"dns: listening on 127.0.0.1:{args.port} (aaaa={args.aaaa})", file=sys.stderr, flush=True)
    while True:
        packet, client = sock.recvfrom(4096)
        try:
            reply, line = answer(packet, args.aaaa, args.ttl)
        except (ValueError, IndexError, struct.error) as err:
            print(f"dns: bad query from {client}: {err}", file=sys.stderr, flush=True)
            continue
        print(f"dns: {line}", file=sys.stderr, flush=True)
        sock.sendto(reply, client)


if __name__ == "__main__":
    main()
