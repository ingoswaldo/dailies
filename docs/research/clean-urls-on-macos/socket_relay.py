#!/usr/bin/env python3
"""Throwaway relay for the clean-URL research (issue #33). Not part of Dailies.

Run by launchd from a plist whose `Sockets` key names a socket "Listener". launchd binds
that socket (as root, even for a LaunchAgent) and hands it over through
launch_activate_socket(3). The relay accepts on it and pipes each connection to
127.0.0.1:<target port>, the way Dailies' LaunchAgent would front its proxy on port 443.

    socket_relay.py <target-port>
"""
import ctypes
import socket
import sys
import threading


def launchd_sockets(name: str) -> list[socket.socket]:
    libc = ctypes.CDLL("/usr/lib/libSystem.B.dylib")
    fds = ctypes.POINTER(ctypes.c_int)()
    count = ctypes.c_size_t()
    err = libc.launch_activate_socket(name.encode(), ctypes.byref(fds), ctypes.byref(count))
    if err:
        raise OSError(err, f"launch_activate_socket({name!r}) failed")
    return [socket.socket(fileno=fds[i]) for i in range(count.value)]


def pipe(src: socket.socket, dst: socket.socket) -> None:
    try:
        while data := src.recv(65536):
            dst.sendall(data)
    except OSError:
        pass
    finally:
        for s in (src, dst):
            try:
                s.shutdown(socket.SHUT_RDWR)
            except OSError:
                pass


def serve(listener: socket.socket, target: int) -> None:
    while True:
        client, _ = listener.accept()
        try:
            upstream = socket.create_connection(("127.0.0.1", target))
        except OSError:
            client.close()
            continue
        threading.Thread(target=pipe, args=(client, upstream), daemon=True).start()
        threading.Thread(target=pipe, args=(upstream, client), daemon=True).start()


def main() -> None:
    target = int(sys.argv[1])
    listeners = launchd_sockets("Listener")
    for listener in listeners:
        print(f"relay {listener.getsockname()} -> 127.0.0.1:{target}", flush=True)
    threads = [threading.Thread(target=serve, args=(listener, target)) for listener in listeners]
    for t in threads:
        t.start()
    for t in threads:
        t.join()


if __name__ == "__main__":
    main()
